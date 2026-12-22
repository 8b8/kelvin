use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use crate::geom::V2;
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::board_connected_item::ItemRef;
use crate::pcb::connectivity::ConnectivityData;
use crate::pcb::drc::code::DrcCode;
use crate::pcb::track::BoardTrack;
use crate::router::pns_kicad_iface::BoardChange;

use super::job::Job;
use super::pcb_route::RouterInputs;
use super::pcb_route_auto::{Connection, Entry, Plan};
use super::pcb_route_limits::{replaced, written};
use super::pcb_route_verify::{board_with, new_items, violations};

const NOT_JOINED: &str = "the laid copper does not join its two ends";

pub(super) struct Joins {
    data: ConnectivityData,
    cluster: Vec<usize>,
}

impl Joins {
    pub(super) fn new(board: &Board) -> Self {
        let data = ConnectivityData::build(&mut board.clone());
        let mut cluster = vec![0; data.algo.list.items.len()];
        for (index, group) in data.algo.ratsnest_clusters.iter().enumerate() {
            for &id in group.items() {
                cluster[id] = index + 1;
            }
        }
        Self { data, cluster }
    }

    pub(super) fn joined(&self, a: ItemRef, b: ItemRef) -> bool {
        let targets = self.data.algo.item_entry(b);
        self.data.algo.item_entry(a).iter().any(|&source| {
            let group = self.cluster[source];
            group != 0 && targets.iter().any(|&target| self.cluster[target] == group)
        })
    }

    pub(super) fn lost_pad(&self, next: &Self) -> Option<ItemRef> {
        let algo = &self.data.algo;
        for group in &algo.ratsnest_clusters {
            let mut pads = group.items().iter().map(|&id| algo.list.items[id].parent).filter(|item| matches!(item, ItemRef::Pad { .. }));
            if let Some(first) = pads.next() && pads.any(|pad| !next.joined(first, pad)) {
                return Some(first);
            }
        }
        None
    }

    pub(super) fn unconnected_nets(&self) -> impl Iterator<Item = i32> {
        self.data.unconnected_edges().into_iter().map(|edge| edge.net)
    }
}

#[derive(Default, Serialize)]
pub(super) struct ReadBack {
    pub(super) unjoined: usize,
    pub(super) dangling_removed: usize,
}

pub(super) fn settle(plan: &Plan, base_board: &Board, inputs: &RouterInputs, log: &mut Vec<Entry>, failed: &mut BTreeMap<usize, String>, job: &Job) -> ReadBack {
    let mut report = ReadBack::default();
    loop {
        let found = dangling(plan, base_board, inputs, log, job);
        let removed = prune(log, &found);
        report.dangling_removed += removed;
        if removed == 0 {
            break;
        }
    }
    for index in unjoined(plan, base_board, log) {
        report.unjoined += 1;
        drop_connection(log, index);
        failed.insert(index, NOT_JOINED.to_string());
    }
    report
}

fn dangling(plan: &Plan, base_board: &Board, inputs: &RouterInputs, log: &[Entry], job: &Job) -> HashSet<Kiid> {
    let new = new_items(log);
    if new.is_empty() {
        return HashSet::new();
    }
    let zones: Vec<u32> = log.iter().flat_map(|entry| entry.of.iter()).filter_map(|&index| match plan.connections[index].target {
        ItemRef::Zone(zone) => Some(zone), _ => None,
    }).chain(super::pcb_route_auto::rejoin::zones_of(base_board, log)).collect();
    violations(&plan.file, inputs.project_file(), inputs.rules(), board_with(base_board, log), Some(&[DrcCode::DanglingTrack, DrcCode::DanglingVia]), &zones, job)
        .into_iter()
        .flat_map(|violation| violation.items)
        .filter(|id| new.contains(id))
        .collect()
}

fn prune(log: &mut [Entry], dangling: &HashSet<Kiid>) -> usize {
    let needed: HashSet<Kiid> = log.iter().flat_map(|entry| &entry.changes).filter_map(replaced).collect();
    let mut removed = 0;
    for entry in log.iter_mut() {
        entry.changes.retain(|change| match change {
            BoardChange::Add { item, .. } if dangling.contains(&item.uuid()) && !needed.contains(&item.uuid()) => {
                removed += 1;
                false
            }
            _ => true,
        });
    }
    removed
}

fn unjoined(plan: &Plan, base_board: &Board, log: &[Entry]) -> Vec<usize> {
    if log.is_empty() {
        return Vec::new();
    }
    let board = board_with(base_board, log);
    let connectivity = Joins::new(&board);
    log.iter()
        .flat_map(|entry| entry.of.iter().copied())
        .filter(|&index| !joined(base_board, &board, &connectivity, &plan.connections[index]))
        .collect()
}

fn joined(base_board: &Board, board: &Board, connectivity: &Joins, connection: &Connection) -> bool {
    let (Some(source), Some(target)) = (end_in(base_board, board, connection.source, connection.from, connection.net), end_in(base_board, board, connection.target, connection.to, connection.net)) else { return false };
    connectivity.joined(source, target)
}

fn end_in(base_board: &Board, board: &Board, item: ItemRef, at: V2, net: i32) -> Option<ItemRef> {
    let ItemRef::Track(index) = item else { return Some(item) };
    let uuid = base_board.tracks[index as usize].uuid();
    let same = board.tracks.iter().position(|track| track.uuid() == uuid);
    let touching = || {
        board.tracks.iter().position(|track| {
            track.net() == net
                && match track {
                    BoardTrack::Track(track) => crate::geom::seg::Seg::new(track.start, track.end).squared_distance(at) <= i64::from(track.width / 2).pow(2),
                    BoardTrack::Via(via) => via.pos == at,
                }
        })
    };
    same.or_else(touching).map(|index| ItemRef::Track(index as u32))
}

fn drop_connection(log: &mut Vec<Entry>, index: usize) {
    let Some(slot) = log.iter().position(|entry| entry.of.contains(&index)) else { return };
    log[slot].of.retain(|&other| other != index);
    if !log[slot].of.is_empty() {
        return;
    }
    let entry = log.remove(slot);
    let added: HashSet<Kiid> = entry.changes.iter().filter_map(written).map(BoardTrack::uuid).collect();
    for later in log.iter_mut().skip(slot) {
        later.changes.retain(|change| replaced(change).is_none_or(|id| !added.contains(&id)));
    }
}
