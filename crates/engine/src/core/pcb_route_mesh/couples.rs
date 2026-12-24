use std::collections::{BTreeMap, BTreeSet};

use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::board_connected_item::ItemRef;
use crate::pcb::connectivity::ConnectivityData;
use crate::pcb::track::BoardTrack;
use crate::router::pns_kicad_iface::BoardChange;

use super::super::CommandError;
use super::super::job::Job;
use super::super::pcb_pair;
use super::super::pcb_route::RouterInputs;
use super::super::pcb_route_auto::{Connection, Entry};
use super::super::pcb_route_limits::CopperIds;

const SHARE: u32 = 4;

pub(super) struct Couple {
    pub(super) nets: [i32; 2],
    copper: Vec<BoardTrack>,
}

pub(super) fn couples(base: &Board, inputs: &RouterInputs, nets: &BTreeSet<i32>, job: &Job) -> Result<Vec<Couple>, CommandError> {
    let mut ids = CopperIds::new(base, []);
    let joined = match pcb_pair::plan(base, inputs, Some(nets), (job, SHARE)) {
        Err(_) if job.cancelled() => return Ok(Vec::new()),
        joined => joined?,
    };
    Ok(joined.into_iter().filter_map(|joined| {
        let mut copper = joined.laid.ok()?.copper;
        copper.iter_mut().for_each(|item| ids.assign(item));
        Some(Couple { nets: joined.nets, copper })
    }).collect())
}

pub(super) fn with_couples(base: &Board, couples: &[Couple]) -> Board {
    let mut board = base.clone();
    board.tracks.extend(couples.iter().flat_map(|couple| couple.copper.iter().cloned()));
    board
}

pub(super) fn without(couples: &mut Vec<Couple>, bad: &BTreeSet<usize>) {
    let mut index = 0;
    couples.retain(|_| {
        index += 1;
        !bad.contains(&(index - 1))
    });
}

pub(super) fn owners(couples: &[Couple]) -> BTreeMap<Kiid, usize> {
    couples.iter().enumerate().flat_map(|(index, couple)| couple.copper.iter().map(move |item| (item.uuid(), index))).collect()
}

pub(super) fn entries(couples: &[Couple], board: &Board, connections: &[Connection]) -> Vec<Entry> {
    let data = ConnectivityData::build(&mut board.clone());
    let items = &data.algo.list.items;
    let mut cluster_of: BTreeMap<ItemRef, usize> = BTreeMap::new();
    for (index, cluster) in data.algo.ratsnest_clusters.iter().enumerate() {
        cluster_of.extend(cluster.items().iter().map(|&id| &items[id]).filter(|item| item.valid() && item.zone.is_none()).map(|item| (item.parent, index)));
    }
    let joined = |connection: &Connection| cluster_of.get(&connection.source).is_some_and(|source| cluster_of.get(&connection.target) == Some(source));
    let mut taken = BTreeSet::new();
    couples.iter().map(|couple| {
        let of: Vec<usize> = (0..connections.len()).filter(|&index| {
            let connection = &connections[index];
            couple.nets.contains(&connection.net) && joined(connection) && taken.insert(index)
        }).collect();
        Entry { of, changes: couple.copper.iter().cloned().map(|item| BoardChange::Add { item, group: None }).collect(), narrowed: None }
    }).collect()
}
