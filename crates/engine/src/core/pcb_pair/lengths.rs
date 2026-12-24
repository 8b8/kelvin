use std::collections::{BTreeMap, HashSet};

use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::track::BoardTrack;

use super::super::pcb_route::RouterInputs;
use super::super::pcb_route_spec::{Spec, Window};
use super::super::pcb_route_tune::{Measured, measured};
use super::gate::Link;

const WITHIN: i64 = 250_000;

struct Asked {
    link: usize,
    net: i32,
    window: Window,
    found: Measured,
}

impl Asked {
    fn missing(&self, spec: &Spec, longest: &BTreeMap<&str, i64>) -> Option<f64> {
        let Asked { window, found, .. } = self;
        let matched = spec.net(self.net)?.skew.as_ref().is_some_and(|skew| skew.window == *window);
        let (low, spread) = match (window.min, window.max) {
            (_, Some(max)) if matched => (longest[window.rule.as_str()] - max, max),
            (Some(min), max) => (min, max.map_or(2 * WITHIN, |max| max - min)),
            _ => return None,
        };
        if found.length > low + spread && window.max.is_some() {
            return Some((low + spread - found.length) as f64);
        }
        (found.length < low).then(|| (low + (spread / 2).min(WITHIN) - found.length) as f64)
    }
}

/// What the rules measure on one link.
#[derive(Clone, Copy, Default)]
pub(super) struct Need {
    /// How much longer the link must become, or shorter where it is less than nothing.
    pub(super) missing: f64,
    /// How much longer the first net is than the second, where a rule measures both.
    pub(super) skew: Option<f64>,
    /// Whether a rule is broken as it is.
    pub(super) broken: bool,
}

/// What the length rules ask of each link on a board with the planned copper.
pub(super) fn needs(bare: &Board, drawn: &[Vec<BoardTrack>], inputs: &RouterInputs, spec: &Spec, links: &[Link]) -> Vec<Need> {
    let mut board = bare.clone();
    board.tracks.extend(drawn.iter().flatten().cloned());
    let mut asked = Vec::new();
    for (index, (link, copper)) in links.iter().zip(drawn).enumerate() {
        let own: HashSet<Kiid> = copper.iter().map(BoardTrack::uuid).collect();
        for (net, window) in link.nets.iter().flat_map(|&net| windows(spec, net).into_iter().map(move |window| (net, window))) {
            let found = measured(&board, inputs, net, &window).filter(|found| !own.is_disjoint(&found.items));
            asked.extend(found.map(|found| Asked { link: index, net, window, found }));
        }
    }
    let mut longest: BTreeMap<&str, i64> = BTreeMap::new();
    for asked in &asked {
        let held = longest.entry(&asked.window.rule).or_default();
        *held = (*held).max(asked.found.length);
    }
    let mut by_rule: BTreeMap<(usize, &str), Vec<(&Asked, f64)>> = BTreeMap::new();
    for asked in &asked {
        by_rule.entry((asked.link, &asked.window.rule)).or_default().push((asked, asked.missing(spec, &longest).unwrap_or_default()));
    }
    let mut needs = vec![Need::default(); links.len()];
    for ((link, _), sides) in by_rule {
        let need = &mut needs[link];
        let least = sides.iter().map(|&(_, missing)| missing).fold(f64::MAX, f64::min);
        if least < 0.0 || need.missing >= 0.0 {
            need.missing = if least < 0.0 { least } else { need.missing.max(least) };
        }
        need.broken |= sides.iter().any(|&(_, missing)| missing != 0.0);
        if let [(p, _), (n, _)] = sides[..] {
            need.skew = Some((p.found.length - n.found.length) as f64);
        }
    }
    needs
}

fn windows(spec: &Spec, net: i32) -> Vec<Window> {
    let Some(net) = spec.net(net) else { return Vec::new() };
    let matched = net.skew.iter().filter(|skew| !skew.within_pair).map(|skew| skew.window.clone());
    net.length.iter().cloned().chain(matched).collect()
}
