use std::collections::BTreeMap;

use rustc_hash::FxHashMap;
use serde_json::Value;

use super::{Board, BoardChange, BoardTrack, Connection, Limit, RIP_REACH, V2, neck_point};
use crate::core::pcb_route_field::Footprint;
use crate::geom::box2::Box2I;
use crate::kiid::Kiid;
use crate::pcb::item_bbox::track_bbox;

const NEAR_END: i32 = 1_000_000;

#[derive(Clone, Copy)]
struct Seen {
    area: Box2I,
    net: i32,
}

impl Seen {
    fn of(board: &Board, item: &BoardTrack) -> Seen {
        Seen { area: track_bbox(board, item), net: item.net() }
    }

    fn same(&self, other: &Seen) -> bool {
        self.net == other.net && self.area.origin() == other.area.origin() && self.area.end() == other.area.end()
    }
}

struct Failure {
    limit: Option<Limit>,
    world: FxHashMap<Kiid, Option<Seen>>,
    footprint: Footprint,
    reason: String,
    neck: Option<Value>,
}

#[derive(Default)]
pub(super) struct Failures(BTreeMap<usize, Failure>);

fn world(board: &Board, kept: &[BoardChange]) -> Option<FxHashMap<Kiid, Option<Seen>>> {
    let mut found = FxHashMap::default();
    for change in kept {
        match change {
            BoardChange::Add { item, .. } | BoardChange::Modify(item) => drop(found.insert(item.uuid(), Some(Seen::of(board, item)))),
            BoardChange::Remove(uuid) => drop(found.insert(*uuid, None)),
            BoardChange::MoveFootprint { .. } => return None,
        }
    }
    Some(found)
}

impl Failures {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn note(&mut self, board: &Board, index: usize, limit: Option<&Limit>, kept: &[BoardChange], footprint: Footprint, reason: &str, neck: Option<&Value>) {
        match world(board, kept) {
            Some(world) => drop(self.0.insert(index, Failure { limit: limit.cloned(), world, footprint, reason: reason.to_string(), neck: neck.cloned() })),
            None => self.forget(index),
        }
    }

    pub(super) fn forget(&mut self, index: usize) {
        self.0.remove(&index);
    }

    pub(super) fn still(&self, board: &Board, index: usize, connection: &Connection, limit: Option<&Limit>, kept: &[BoardChange]) -> Option<(String, Option<Value>)> {
        let failure = self.0.get(&index).filter(|failure| failure.limit.as_ref() == limit)?;
        let now = world(board, kept)?;
        let neck = failure.neck.as_ref().and_then(neck_point);
        let near = |seen: &Seen| {
            seen.net == connection.net
                || [connection.from, connection.to].into_iter().any(|end| seen.area.inflated_by(NEAR_END).contains(end))
                || neck.is_some_and(|at: V2| seen.area.inflated_by(2 * RIP_REACH as i32).contains(at))
        };
        let base = |uuid: &Kiid| board.tracks.iter().find(|track| track.uuid() == *uuid).map(|track| Seen::of(board, track));
        let freed = |seen: Seen| near(&seen) || failure.footprint.touches(&seen.area);
        let crowded = |seen: Option<Seen>| seen.is_some_and(|seen| near(&seen));
        let changed = failure.world.keys().chain(now.keys().filter(|uuid| !failure.world.contains_key(uuid))).any(|uuid| {
            match (failure.world.get(uuid).copied(), now.get(uuid).copied()) {
                (Some(Some(was)), Some(Some(is))) => !was.same(&is) && (freed(was) || crowded(Some(is))),
                (Some(Some(was)), Some(None)) => freed(was),
                (Some(Some(was)), None) => freed(was) || crowded(base(uuid)),
                (Some(None), Some(Some(is))) => crowded(base(uuid)) || crowded(Some(is)),
                (Some(None), None) => crowded(base(uuid)),
                (None, Some(None)) => base(uuid).is_some_and(freed),
                (None, Some(Some(is))) => crowded(Some(is)),
                (Some(None), Some(None)) | (None, None) => false,
            }
        });
        (!changed).then(|| (failure.reason.clone(), failure.neck.clone()))
    }
}
