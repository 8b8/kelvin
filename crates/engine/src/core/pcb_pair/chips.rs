use std::collections::{BTreeMap, BTreeSet};

use crate::geom::V2;
use crate::pcb::board::Board;
use crate::pcb::board_connected_item::ItemRef;
use crate::pcb::layer::PcbLayerId;
use crate::pcb::track::BoardTrack;

use super::super::CommandError;
use super::super::job::Job;
use super::super::pcb_escape::chip::dense;
use super::super::pcb_escape::plan::{Exit, Planner};
use super::super::pcb_escape::problem::apart;
use super::super::pcb_route::RouterInputs;

const TOGETHER: f64 = 1_200_000.0;

#[derive(Default)]
pub(super) struct Exits {
    pub(super) at: BTreeMap<(u32, u32), (V2, PcbLayerId)>,
    pub(super) copper: BTreeMap<i32, Vec<BoardTrack>>,
}

impl Exits {
    pub(super) fn plan(board: &Board, inputs: &RouterInputs, couples: &[[i32; 2]], job: &Job) -> Result<Exits, CommandError> {
        let nets: BTreeSet<i32> = couples.iter().flatten().copied().collect();
        let mut chips = dense(board);
        chips.retain(|&chip| board.footprints[chip].pads.iter().any(|pad| nets.contains(&pad.net)));
        let mut exits = Exits::default();
        let c = std::time::Instant::now();
        let mut planner = Planner::new(board, inputs, &chips, job);
        eprintln!("DBG planner {:?}", c.elapsed());
        for chip in chips {
            let c = std::time::Instant::now(); let plan = planner.plan_array(chip)?; eprintln!("DBG chip {} {:?} {:?}", board.footprints[chip].reference(), c.elapsed(), plan.as_ref().map(|p| (p.pins.len(), p.rules)));
            let Some(plan) = plan else { continue };
            let out: BTreeMap<i32, (ItemRef, &Exit)> = plan.pins.iter().filter(|pin| nets.contains(&pin.net)).filter_map(|pin| Some((pin.net, (pin.pad, pin.end.as_ref().ok()?)))).collect();
            for [p, n] in couples {
                let (Some(p), Some(n)) = (out.get(p), out.get(n)) else { continue };
                if p.1.layer == n.1.layer && apart(p.1.at, n.1.at) <= TOGETHER {
                    [p, n].into_iter().for_each(|&(pad, exit)| exits.take(board, pad, exit));
                }
            }
        }
        Ok(exits)
    }

    fn take(&mut self, board: &Board, pad: ItemRef, exit: &Exit) {
        if let ItemRef::Pad { footprint, pad } = pad {
            self.at.insert((footprint, pad), (exit.at, exit.layer));
            let net = board.footprints[footprint as usize].pads[pad as usize].net;
            self.copper.entry(net).or_default().extend(exit.copper.iter().cloned());
        }
    }
}
