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

/// How much longer each link must become for the length rules of its nets on a board with the planned copper, or shorter where it is less than nothing.
pub(super) fn missing(bare: &Board, drawn: &[Vec<BoardTrack>], inputs: &RouterInputs, spec: &Spec, links: &[Link]) -> Vec<f64> {
    let mut board = bare.clone();
    board.tracks.extend(drawn.iter().flatten().cloned());
    let mut asked = Vec::new();
    for (link, copper) in links.iter().enumerate().map(|(index, link)| (index, (link, &drawn[index]))) {
        let own: HashSet<Kiid> = copper.1.iter().map(BoardTrack::uuid).collect();
        for (net, window) in copper.0.nets.iter().flat_map(|&net| windows(spec, net).into_iter().map(move |window| (net, window))) {
            let found = measured(&board, inputs, net, &window).filter(|found| !own.is_disjoint(&found.items));
            asked.extend(found.map(|found| Asked { link, net, window, found }));
        }
    }
    let mut longest: BTreeMap<&str, i64> = BTreeMap::new();
    for asked in &asked {
        let held = longest.entry(&asked.window.rule).or_default();
        *held = (*held).max(asked.found.length);
    }
    let mut short: BTreeMap<(usize, &str), f64> = BTreeMap::new();
    for asked in &asked {
        let missing = asked.missing(spec, &longest).unwrap_or_default();
        short.entry((asked.link, &asked.window.rule)).and_modify(|short| *short = short.min(missing)).or_insert(missing);
    }
    let mut missing = vec![0.0; links.len()];
    for ((link, _), short) in short {
        if short < 0.0 || missing[link] >= 0.0 {
            missing[link] = if short < 0.0 { short } else { missing[link].max(short) };
        }
    }
    missing
}

fn windows(spec: &Spec, net: i32) -> Vec<Window> {
    let Some(net) = spec.net(net) else { return Vec::new() };
    let matched = net.skew.iter().filter(|skew| !skew.within_pair).map(|skew| skew.window.clone());
    net.length.iter().cloned().chain(matched).collect()
}
