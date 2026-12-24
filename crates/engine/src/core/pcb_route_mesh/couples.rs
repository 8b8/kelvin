use std::collections::{BTreeMap, BTreeSet};

use crate::geom::V2;
use crate::geom::seg::Seg;
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::board_connected_item::ItemRef;
use crate::pcb::connectivity::ConnectivityData;
use crate::pcb::layer::PcbLayerId;
use crate::pcb::track::{BoardTrack, Track};
use crate::router::pns_kicad_iface::BoardChange;

use super::super::CommandError;
use super::super::job::Job;
use super::super::pcb_pair;
use super::super::pcb_route::RouterInputs;
use super::super::pcb_route_auto::{Connection, Entry, PAD_ERROR};
use super::super::pcb_route_limits::CopperIds;
use super::Request;
use super::negotiate::Mesh;

const SHARE: u32 = 4;
const IN_THE_WAY: i32 = 3_000_000;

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

pub(super) struct Tip {
    pub(super) item: ItemRef,
    pub(super) layer: PcbLayerId,
    pub(super) at: V2,
    pub(super) back: V2,
}

pub(super) fn tips(base: &Board, coupled: usize) -> BTreeMap<i32, Vec<Tip>> {
    let first = base.tracks.len() - coupled;
    let mut ends: BTreeMap<(i32, i32, i32), Vec<(usize, &Track)>> = BTreeMap::new();
    let mut joined = BTreeSet::new();
    for (index, item) in base.tracks.iter().enumerate().skip(first) {
        match item {
            BoardTrack::Track(track) => {
                for at in [track.start, track.end] {
                    ends.entry((track.net, at.x, at.y)).or_default().push((index, track));
                }
            }
            BoardTrack::Via(via) => {
                joined.insert((via.net, via.pos.x, via.pos.y));
            }
        }
    }
    let mut tips: BTreeMap<i32, Vec<Tip>> = BTreeMap::new();
    for ((net, x, y), ends) in ends {
        let at = V2::new(x, y);
        let mut pads = base.footprints.iter().flat_map(|footprint| &footprint.pads).filter(|pad| pad.net == net);
        if let [(index, track)] = ends[..] && !joined.contains(&(net, x, y)) && !pads.any(|pad| pad.hit_test_on_layer(at, 0, track.layer, PAD_ERROR)) {
            let back = if track.start == at { track.end } else { track.start };
            tips.entry(net).or_default().push(Tip { item: ItemRef::Track(index as u32), layer: track.layer, at, back });
        }
    }
    tips
}

pub(super) fn with_couples(base: &Board, couples: &[&Couple]) -> Board {
    let mut board = base.clone();
    board.tracks.extend(couples.iter().flat_map(|couple| couple.copper.iter().cloned()));
    board
}

pub(super) fn again(request: &Request<'_>, finished: &Board, couples: &[&Couple], nets: &BTreeSet<i32>) -> Result<Vec<Couple>, CommandError> {
    let fixed = request.base.tracks.len() + couples.iter().map(|couple| couple.copper.len()).sum::<usize>();
    let mut board = finished.clone();
    let mut index = 0;
    board.tracks.retain(|item| {
        index += 1;
        index <= fixed || !nets.contains(&item.net())
    });
    self::couples(&board, request.inputs, nets, request.job)
}

pub(super) fn blockers(couples: &[&Couple], mesh: &Mesh<'_>) -> BTreeSet<usize> {
    let mut blockers = BTreeSet::new();
    for (net, stuck) in mesh.stuck() {
        let own: Vec<usize> = (0..couples.len()).filter(|&couple| couples[couple].nets.contains(&net)).collect();
        if own.is_empty() {
            let near = couples.iter().enumerate().filter_map(|(index, couple)| Some((couple.distance_to(&stuck)?, index)));
            blockers.extend(near.min().filter(|&(away, _)| away < IN_THE_WAY).map(|(_, index)| index));
        }
        blockers.extend(own);
    }
    blockers
}

impl Couple {
    pub(super) fn drop_stray(&mut self, stray: &BTreeSet<Kiid>) {
        self.copper.retain(|item| !stray.contains(&item.uuid()));
    }

    fn distance_to(&self, spots: &[V2]) -> Option<i32> {
        let reach = |item: &BoardTrack, at: V2| match item {
            BoardTrack::Track(track) => Seg::new(track.start, track.end).distance(at),
            BoardTrack::Via(via) => (via.pos - at).euclidean_norm(),
        };
        self.copper.iter().flat_map(|item| spots.iter().map(move |&at| reach(item, at))).min()
    }
}

pub(super) struct Owner {
    pub(super) couple: usize,
    pub(super) is_return: bool,
}

pub(super) fn owners(couples: &[&Couple]) -> BTreeMap<Kiid, Owner> {
    let owned = |(index, couple): (usize, &&Couple)| couple.copper.iter().map(|item| (item.uuid(), Owner { couple: index, is_return: !couple.nets.contains(&item.net()) })).collect::<Vec<_>>();
    couples.iter().enumerate().flat_map(owned).collect()
}

pub(super) fn entries(couples: &[&Couple], board: &Board, connections: &[Connection]) -> Vec<Entry> {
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
