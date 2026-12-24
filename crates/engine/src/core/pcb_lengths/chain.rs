use std::collections::{BTreeMap, BTreeSet};

use crate::pcb::board::Board;
use crate::pcb::footprint::Footprint;

use super::super::pcb_route_spec::Spec;

const SERIES: [&str; 5] = ["R", "RN", "RA", "RP", "FB"];
const MOST_PADS: usize = 10;
const STUB_PADS: usize = 2;

/// The nets that series resistors join into one signal.
pub(super) struct Chains {
    joined: BTreeMap<i32, Vec<i32>>,
}

fn across(footprint: &Footprint) -> Vec<[i32; 2]> {
    let kind = footprint.reference().trim_end_matches(|letter: char| letter.is_ascii_digit());
    let mut pads: Vec<(u32, i32)> = footprint.pads.iter().filter_map(|pad| Some((pad.number.parse().ok()?, pad.net))).collect();
    pads.sort_unstable();
    pads.dedup();
    let numbered = pads.iter().enumerate().all(|(index, &(number, _))| number as usize == index + 1);
    if !SERIES.contains(&kind) || !numbered || pads.len() % 2 != 0 {
        return Vec::new();
    }
    (0..pads.len() / 2).map(|index| [pads[index].1, pads[pads.len() - 1 - index].1]).collect()
}

impl Chains {
    pub(super) fn of(board: &Board, spec: &Spec) -> Chains {
        let mut pads: BTreeMap<i32, usize> = BTreeMap::new();
        board.footprints.iter().flat_map(|footprint| &footprint.pads).for_each(|pad| *pads.entry(pad.net).or_default() += 1);
        let poured: BTreeSet<i32> = board.zones.iter().map(|zone| zone.net).collect();
        let signal = |net: i32| net > 0 && !poured.contains(&net) && pads.get(&net).is_some_and(|&count| (STUB_PADS..=MOST_PADS).contains(&count));
        let mut joined: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
        for [a, b] in board.footprints.iter().flat_map(|footprint| across(footprint)) {
            let terminated = spec.net(a).is_some_and(|net| net.partner == Some(b));
            if a != b && !terminated && signal(a) && signal(b) && pads[&a].min(pads[&b]) == STUB_PADS {
                joined.entry(a).or_default().push(b);
                joined.entry(b).or_default().push(a);
            }
        }
        Chains { joined }
    }

    /// All nets of the signal of a net, the net itself first.
    pub(super) fn from(&self, net: i32) -> Vec<i32> {
        let mut found = vec![net];
        let mut at = 0;
        while let Some(&next) = found.get(at) {
            for &other in self.joined.get(&next).into_iter().flatten() {
                if !found.contains(&other) {
                    found.push(other);
                }
            }
            at += 1;
        }
        found
    }
}
