use std::collections::{BTreeMap, BTreeSet};

use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::connectivity::ConnectivityData;
use crate::pcb::drc::code::DrcCode;
use crate::pcb::pad::Pad;
use crate::pcb::track::BoardTrack;

use super::super::CommandError;
use super::super::job::Job;
use super::super::pcb_route::RouterInputs;
use super::super::pcb_route_auto::planes::refill;
use super::super::pcb_route_verify::violations;
use super::outline::point_to_segment;

const PUT_BACK_TRIES: usize = 24;
const PUT_BACK_TRIES_LARGE: usize = 8;
const LARGE: usize = 1_000;

type PadId = (u32, u32);

type Groups = BTreeMap<PadId, usize>;

struct Trial<'a> {
    board: &'a Board,
    inputs: &'a RouterInputs,
    planned: &'a [(usize, &'a BoardTrack)],
    before: Groups,
    job: &'a Job,
}

fn poured(mut board: Board, inputs: &RouterInputs, job: &Job) -> Result<Board, CommandError> {
    refill(&mut board, inputs, job, false).map_err(CommandError::Refused)?;
    Ok(board)
}

fn groups(mut filled: Board) -> Groups {
    ConnectivityData::build_before_ratsnest(&mut filled).0.pad_clusters(&mut filled)
}

fn bridges(filled: Board, inputs: &RouterInputs, job: &Job) -> BTreeSet<Vec<Kiid>> {
    let zones: Vec<u32> = (0..filled.zones.len() as u32).collect();
    let found = violations(inputs.board_file(), inputs.project_file(), inputs.rules(), filled, Some(&[DrcCode::SoldermaskBridge]), &zones, job);
    let bridges = found.into_iter().map(|mut violation| {
        violation.items.sort_unstable();
        violation.items
    });
    bridges.collect()
}

fn torn(before: &Groups, after: &Groups) -> Vec<Vec<PadId>> {
    let mut parts: BTreeMap<usize, BTreeMap<usize, Vec<PadId>>> = BTreeMap::new();
    for (pad, &group) in before {
        parts.entry(group).or_default().entry(after[pad]).or_default().push(*pad);
    }
    let mut found = Vec::new();
    for parts in parts.into_values() {
        let mut parts: Vec<Vec<PadId>> = parts.into_values().collect();
        parts.sort_by_key(Vec::len);
        parts.pop();
        found.extend(parts);
    }
    found
}

fn away(item: &BoardTrack, pad: &Pad) -> (bool, i64) {
    match item {
        BoardTrack::Track(track) => (!pad.is_on_layer(track.layer), point_to_segment(pad.pos, track.start, track.end) as i64),
        BoardTrack::Via(via) => (false, point_to_segment(pad.pos, via.pos, via.pos) as i64),
    }
}

impl Trial<'_> {
    fn laid(&self, dropped: &BTreeSet<usize>) -> Result<Board, CommandError> {
        let mut board = self.board.clone();
        board.tracks.extend(self.planned.iter().filter(|(owner, _)| !dropped.contains(owner)).map(|(_, item)| (*item).clone()));
        poured(board, self.inputs, self.job)
    }

    fn torn(&self, dropped: &BTreeSet<usize>) -> Result<Vec<Vec<PadId>>, CommandError> {
        Ok(torn(&self.before, &groups(self.laid(dropped)?)))
    }

    fn nearest(&self, dropped: &BTreeSet<usize>, part: &[PadId], count: usize) -> Vec<usize> {
        let pads: Vec<&Pad> = part.iter().map(|&(footprint, pad)| &self.board.footprints[footprint as usize].pads[pad as usize]).collect();
        let mut ranks: BTreeMap<usize, (bool, bool, i64)> = BTreeMap::new();
        for &(owner, item) in self.planned.iter().filter(|(owner, _)| !dropped.contains(owner)) {
            let Some((other_layer, far)) = pads.iter().map(|pad| away(item, pad)).min() else { continue };
            let rank = (item.net() == pads[0].net, other_layer, far);
            ranks.entry(owner).and_modify(|best| *best = rank.min(*best)).or_insert(rank);
        }
        let mut owners: Vec<usize> = ranks.keys().copied().collect();
        owners.sort_by_key(|owner| (ranks[owner], *owner));
        owners.truncate(count);
        owners
    }

    fn put_back(&self, dropped: &mut BTreeSet<usize>, bridging: &BTreeSet<usize>) -> Result<(), CommandError> {
        let all: Vec<usize> = dropped.difference(bridging).copied().collect();
        let mut parts: Vec<Vec<usize>> = all.chunks(all.len().div_ceil(2)).map(<[usize]>::to_vec).collect();
        let owners: BTreeSet<usize> = self.planned.iter().map(|(owner, _)| *owner).collect();
        for _ in 0..if owners.len() > LARGE { PUT_BACK_TRIES_LARGE } else { PUT_BACK_TRIES } {
            if parts.is_empty() {
                break;
            }
            let part = parts.remove(0);
            let without: BTreeSet<usize> = dropped.iter().filter(|owner| !part.contains(owner)).copied().collect();
            if self.torn(&without)?.is_empty() {
                *dropped = without;
            } else if part.len() > 1 {
                parts.extend(part.chunks(part.len().div_ceil(2)).map(<[usize]>::to_vec));
            }
        }
        Ok(())
    }
}

pub(in crate::core) fn harmful(board: &Board, inputs: &RouterInputs, planned: &[(usize, &BoardTrack)], job: &Job) -> Result<BTreeSet<usize>, CommandError> {
    if planned.is_empty() {
        return Ok(BTreeSet::new());
    }
    let start = poured(board.clone(), inputs, job)?;
    let trial = Trial { board, inputs, planned, before: groups(start.clone()), job };
    let owner: BTreeMap<Kiid, usize> = planned.iter().map(|&(owner, item)| (item.uuid(), owner)).collect();
    let known = bridges(start, inputs, job);
    let found = bridges(trial.laid(&BTreeSet::new())?, inputs, job);
    if job.cancelled() {
        return Err(CommandError::Refused("stopped while the solder mask was checked: nothing changed".to_string()));
    }
    let bridging: BTreeSet<usize> = found.difference(&known).filter_map(|items| items.iter().find_map(|id| owner.get(id)).copied()).collect();
    let mut dropped = bridging.clone();
    let mut count = 1;
    loop {
        let torn = trial.torn(&dropped)?;
        if torn.is_empty() {
            break;
        }
        let nearest: Vec<usize> = torn.iter().flat_map(|part| trial.nearest(&dropped, part, count)).collect();
        dropped.extend(nearest);
        count *= 2;
    }
    if dropped.len() > bridging.len() + 1 {
        trial.put_back(&mut dropped, &bridging)?;
    }
    Ok(dropped)
}
