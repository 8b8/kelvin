use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::sync::Arc;

use serde_json::json;

use super::{Entry, FieldStats, Layers, Plan, PnsMode, Worlds, try_connection};
use crate::core::pcb_route_connect::{CROSSING, STOPPED, field_route};
use crate::core::pcb_route_field::{HISTORY_CELL, Soft};
use crate::core::pcb_route_limits::{built_on, written};
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::layer::PcbLayerId;
use crate::pcb::track::BoardTrack;
use crate::router::pns_kicad_iface::BoardChange;

const MOVES: usize = 12;
const RIPS_EACH: u32 = 3;
const AT_ONCE: usize = 4;

#[derive(Default)]
pub(super) struct Negotiation {
    ripped: BTreeMap<usize, u32>,
    history: BTreeMap<(i32, i32, i32), u32>,
    pub(super) won: usize,
    pub(super) lost: usize,
}

fn all(log: &[Entry]) -> Vec<BoardChange> {
    log.iter().flat_map(|entry| entry.changes.iter().cloned()).collect()
}

fn cell(layer: PcbLayerId, x: i32, y: i32) -> (i32, i32, i32) {
    (layer.0, x.div_euclid(HISTORY_CELL), y.div_euclid(HISTORY_CELL))
}

impl Negotiation {
    fn soft(&self, log: &[Entry], protect: usize) -> Soft {
        let items: HashSet<Kiid> = log
            .iter()
            .filter(|entry| matches!(entry.of.as_slice(), [index] if *index != protect && self.ripped.get(index).copied().unwrap_or(0) < RIPS_EACH))
            .flat_map(|entry| entry.changes.iter().filter_map(written).map(BoardTrack::uuid))
            .collect();
        Soft { items, history: self.history.clone() }
    }

    fn crossing(&self, worlds: &mut Worlds, board: &Board, plan: &Plan, layers: &Layers, index: usize, log: &[Entry], stats: &mut FieldStats) -> Result<Option<Vec<usize>>, String> {
        stats.soft = Some(Arc::new(self.soft(log, index)));
        stats.crossed = None;
        let found = field_route(worlds, board, &plan.connections[index], layers, plan, stats);
        stats.soft = None;
        let crossed = stats.crossed.take();
        worlds.clean()?;
        match found {
            Err(why) if why == STOPPED => Err(why),
            Err(why) if why == CROSSING => {
                let crossed: BTreeSet<Kiid> = crossed.unwrap_or_default().into_iter().collect();
                let slots: Vec<usize> = log.iter().enumerate().filter(|(_, entry)| entry.changes.iter().filter_map(written).any(|item| crossed.contains(&item.uuid()))).map(|(slot, _)| slot).collect();
                Ok((!slots.is_empty() && slots.len() <= AT_ONCE && !built_on(log, &slots)).then_some(slots))
            }
            _ => Ok(None),
        }
    }

    fn remember(&mut self, entry: &Entry) {
        for item in entry.changes.iter().filter_map(written) {
            if let BoardTrack::Track(track) = item {
                for at in [track.start, track.end] {
                    *self.history.entry(cell(track.layer, at.x, at.y)).or_default() += 1;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn resolve(&mut self, worlds: &mut Worlds, board: &Board, plan: &Plan, layers: &[Layers], index: usize, log: &mut Vec<Entry>, stats: &mut FieldStats) -> Result<bool, String> {
        let before = log.clone();
        let mut trial = log.clone();
        let mut waiting = VecDeque::from([index]);
        let mut first = true;
        for _ in 0..MOVES {
            let Some(next) = waiting.pop_front() else { break };
            if worlds.job.cancelled() {
                break;
            }
            if !first {
                match try_connection(worlds, board, &plan.connections[next], &layers[next], plan, PnsMode::Walkaround, stats) {
                    Ok(changes) => {
                        trial.push(Entry { of: vec![next], changes, narrowed: stats.narrowing.take() });
                        continue;
                    }
                    Err(why) if why == STOPPED => break,
                    Err(_) => {}
                }
            }
            first = false;
            let Some(slots) = self.crossing(worlds, board, plan, &layers[next], next, &trial, stats)? else {
                waiting.push_front(next);
                break;
            };
            for &slot in slots.iter().rev() {
                let entry = trial.remove(slot);
                self.remember(&entry);
                let ripped = entry.of[0];
                *self.ripped.entry(ripped).or_default() += 1;
                waiting.push_back(ripped);
            }
            worlds.reset(all(&trial))?;
            match try_connection(worlds, board, &plan.connections[next], &layers[next], plan, PnsMode::Walkaround, stats) {
                Ok(changes) => trial.push(Entry { of: vec![next], changes, narrowed: stats.narrowing.take() }),
                Err(_) => {
                    waiting.push_front(next);
                    break;
                }
            }
        }
        let name = |index: usize| plan.net_names[plan.connections[index].net as usize].clone();
        if waiting.is_empty() {
            stats.rips.push(json!({ "for": name(index), "negotiated": true, "kept": true, "entries": trial.len() }));
            self.won += 1;
            *log = trial;
            return Ok(true);
        }
        stats.rips.push(json!({ "for": name(index), "negotiated": true, "kept": false, "stuck": waiting.iter().map(|&index| name(index)).collect::<Vec<_>>() }));
        self.lost += 1;
        worlds.reset(all(&before))?;
        Ok(false)
    }
}
