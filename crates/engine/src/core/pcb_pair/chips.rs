use std::collections::{BTreeMap, BTreeSet};

use crate::geom::V2;
use crate::pcb::board::Board;
use crate::pcb::board_connected_item::ItemRef;
use crate::pcb::track::BoardTrack;

use super::super::CommandError;
use super::super::job::Job;
use super::super::pcb_escape::chip::dense;
use super::super::pcb_escape::plan::{Exit, Planner};
use super::super::pcb_escape::problem::apart;
use super::super::pcb_route::RouterInputs;

/// How far a track may go on the surface before the via at which its pair starts.
const FARTHEST: f64 = 1_500_000.0;

#[derive(Default)]
pub(super) struct Exits {
    pub(super) at: BTreeMap<(u32, u32), (V2, f64)>,
    pub(super) copper: BTreeMap<i32, Vec<BoardTrack>>,
}

impl Exits {
    pub(super) fn plan(board: &Board, inputs: &RouterInputs, couples: &[[i32; 2]], job: &Job) -> Result<Exits, CommandError> {
        let nets: BTreeSet<i32> = couples.iter().flatten().copied().collect();
        let mut chips = dense(board);
        chips.retain(|&chip| board.footprints[chip].pads.iter().any(|pad| nets.contains(&pad.net)));
        let mut exits = Exits::default();
        let mut planner = Planner::new(board, inputs, &chips, job);
        for chip in chips {
            let Some(plan) = planner.plan_array(chip)? else { continue };
            let out: BTreeMap<i32, (ItemRef, &Exit)> = plan.pins.iter().filter(|pin| nets.contains(&pin.net)).filter_map(|pin| Some((pin.net, (pin.pad, pin.end.as_ref().ok()?)))).collect();
            for [p, n] in couples {
                let (Some(p), Some(n)) = (out.get(p), out.get(n)) else { continue };
                let vias = [p, n].map(|&(_, exit)| first_via(exit));
                if let ([Some(_), Some(_)], true) = (vias.map(|via| via.filter(|&(_, _, lead)| lead < FARTHEST)), p.1.layer == n.1.layer) {
                    [p, n].into_iter().for_each(|&(pad, exit)| exits.take(board, pad, exit));
                }
            }
        }
        Ok(exits)
    }

    fn take(&mut self, board: &Board, pad: ItemRef, exit: &Exit) {
        let ItemRef::Pad { footprint, pad } = pad else { return };
        let Some((index, via, lead)) = first_via(exit) else { return };
        self.at.insert((footprint, pad), (via, lead));
        let net = board.footprints[footprint as usize].pads[pad as usize].net;
        self.copper.entry(net).or_default().extend(exit.copper[..=index].iter().cloned());
    }
}

/// The place of the first via of an exit in its copper, on the board, and the length of the track before it.
fn first_via(exit: &Exit) -> Option<(usize, V2, f64)> {
    let mut lead = 0.0;
    exit.copper.iter().enumerate().find_map(|(index, item)| match item {
        BoardTrack::Via(via) => Some((index, via.pos, lead)),
        BoardTrack::Track(track) => {
            lead += apart(track.start, track.end);
            None
        }
    })
}
