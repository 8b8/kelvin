use std::collections::BTreeMap;

use rustc_hash::FxHashMap;

use crate::geom::V2;
use crate::pcb::board::Board;
use crate::pcb::board_connected_item::{Item, ItemRef};
use crate::pcb::connectivity::ConnectivityData;
use crate::pcb::layer::PcbLayerId;
use crate::pcb::pad::Pad;

use super::super::pcb_route_auto::{PAD_ERROR, layers_of};
use super::ground::Cover;
use super::halo::{Piece, Span};
use super::lattice::Lattice;
use super::search::Bounds;
use super::stubs::Stub;
use super::walls::{OPEN, SHUT, Walls};

const PAD_REACH: i32 = 6;

#[derive(Clone)]
pub(super) struct Terminal {
    pub(super) item: ItemRef,
    pub(super) nodes: Vec<u32>,
    pub(super) group: usize,
}

#[derive(Clone)]
pub(super) struct Path {
    pub(super) stubs: Vec<usize>,
    pub(super) nodes: Vec<u32>,
    pub(super) thin: Vec<bool>,
    pub(super) small: Vec<bool>,
}

pub(super) struct Run {
    pub(super) layer: usize,
    pub(super) a: (i32, i32),
    pub(super) b: (i32, i32),
    pub(super) thin: bool,
}

#[derive(Clone)]
pub(super) struct Net {
    pub(super) code: i32,
    pub(super) style: usize,
    pub(super) poured: bool,
    pub(super) allowed: u32,
    pub(super) terminals: Vec<Terminal>,
    pub(super) groups: usize,
    pub(super) zones: BTreeMap<u32, usize>,
    pub(super) cover: Option<Cover>,
    pub(super) detached: Vec<(PcbLayerId, V2)>,
    pub(super) stubs: Vec<Stub>,
    pub(super) paths: Vec<Path>,
    pub(super) halo: Vec<Vec<Span>>,
}

pub(super) struct Forest {
    parent: Vec<usize>,
}

impl Forest {
    pub(super) fn new(count: usize) -> Forest {
        Forest { parent: (0..count).collect() }
    }

    pub(super) fn root(&mut self, mut at: usize) -> usize {
        while self.parent[at] != at {
            self.parent[at] = self.parent[self.parent[at]];
            at = self.parent[at];
        }
        at
    }

    pub(super) fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.parent[a.max(b)] = a.min(b);
    }
}

pub(super) struct Part {
    pub(super) root: usize,
    pub(super) nodes: Vec<u32>,
    pub(super) stubs: Vec<usize>,
    pub(super) bounds: Bounds,
    pub(super) grounded: bool,
}

impl Net {
    pub(super) fn unset(code: i32, style: usize, allowed: u32, poured: bool, stubs: Vec<Stub>) -> Net {
        Net { code, style, allowed, poured, terminals: Vec::new(), groups: 0, zones: BTreeMap::new(), cover: None, detached: Vec::new(), stubs, paths: Vec::new(), halo: Vec::new() }
    }

    pub(super) fn bounds(&self, lattice: &Lattice) -> Option<Bounds> {
        let all = self.terminals.iter().flat_map(|terminal| &terminal.nodes).map(|&node| {
            let (_, x, y) = lattice.split(node);
            Bounds::at(x, y)
        });
        all.reduce(Bounds::with)
    }

    pub(super) fn pieces(&self, lattice: &Lattice) -> Vec<Piece> {
        self.paths.iter().flat_map(|path| path.pieces(lattice).into_iter().chain(path.stubs.iter().flat_map(|&stub| self.stubs[stub].pieces(lattice)))).collect()
    }

    fn joined(&self, lattice: &Lattice, paths: &[Path], without: Option<usize>) -> Forest {
        let mut forest = Forest::new(self.groups + paths.len());
        let mut owner: FxHashMap<u32, usize> = FxHashMap::default();
        for terminal in &self.terminals {
            for &node in &terminal.nodes {
                let first = *owner.entry(node).or_insert(terminal.group);
                forest.join(first, terminal.group);
            }
        }
        for (index, path) in paths.iter().enumerate().filter(|&(index, _)| Some(index) != without) {
            let own = self.groups + index;
            for terminal in path.stubs.iter().flat_map(|&stub| self.terminals.iter().filter(move |terminal| terminal.item == self.stubs[stub].item)) {
                forest.join(terminal.group, own);
            }
            let mut last = None;
            path.reached(lattice, |node| {
                let first = *owner.entry(node).or_insert(own);
                forest.join(first, own);
                let island = self.cover.as_ref().and_then(|cover| cover.group(lattice, node));
                if let Some(group) = island.filter(|_| island != last) {
                    forest.join(group, own);
                }
                last = island;
            });
        }
        forest
    }

    pub(super) fn links(&self, lattice: &Lattice, without: Option<usize>) -> Vec<usize> {
        let mut forest = self.joined(lattice, &self.paths, without);
        (0..self.groups).map(|group| forest.root(group)).collect()
    }

    pub(super) fn parts(&self, lattice: &Lattice, paths: &[Path]) -> (Vec<Part>, Vec<usize>) {
        let mut forest = self.joined(lattice, paths, None);
        let mut parts: BTreeMap<usize, Part> = BTreeMap::new();
        for terminal in &self.terminals {
            let root = forest.root(terminal.group);
            for &node in &terminal.nodes {
                let (_, x, y) = lattice.split(node);
                let part = parts.entry(root).or_insert_with(|| Part { root, nodes: Vec::new(), stubs: Vec::new(), bounds: Bounds::at(x, y), grounded: false });
                part.bounds = part.bounds.with(Bounds::at(x, y));
                part.nodes.push(node);
            }
            for (index, stub) in self.stubs.iter().enumerate().filter(|(_, stub)| stub.item == terminal.item) {
                let (_, x, y) = lattice.split(stub.node);
                if let Some(part) = parts.get_mut(&root) {
                    part.bounds = part.bounds.with(Bounds::at(x, y));
                    part.stubs.push(index);
                }
            }
        }
        for (index, path) in paths.iter().enumerate() {
            let Some(part) = parts.get_mut(&forest.root(self.groups + index)) else { continue };
            path.reached(lattice, |node| {
                let (_, x, y) = lattice.split(node);
                part.bounds = part.bounds.with(Bounds::at(x, y));
                part.nodes.push(node);
            });
        }
        let roots: Vec<usize> = (0..self.groups).map(|group| forest.root(group)).collect();
        for &group in self.zones.values() {
            if let Some(part) = parts.get_mut(&roots[group]) {
                part.grounded = true;
            }
        }
        (parts.into_values().collect(), roots)
    }
}

impl Path {
    pub(super) fn bounds(&self, lattice: &Lattice) -> Bounds {
        let spot = |node: u32| {
            let (_, x, y) = lattice.split(node);
            Bounds::at(x, y)
        };
        self.nodes.iter().fold(spot(self.nodes[0]), |all, &node| all.with(spot(node)))
    }

    pub(super) fn vias<'p>(&'p self, lattice: &'p Lattice) -> impl Iterator<Item = (i32, i32)> + 'p {
        self.nodes.windows(2).filter(|pair| pair[0].abs_diff(pair[1]) as usize % lattice.flat == 0).map(|pair| {
            let (_, x, y) = lattice.split(pair[0]);
            (x, y)
        })
    }

    pub(super) fn holes<'p>(&'p self, lattice: &'p Lattice) -> impl Iterator<Item = ((i32, i32), bool)> + 'p {
        self.vias(lattice).zip(self.small.iter().copied())
    }

    fn reached(&self, lattice: &Lattice, mut visit: impl FnMut(u32)) {
        self.nodes.iter().copied().for_each(&mut visit);
        for (x, y) in self.vias(lattice) {
            (0..lattice.layers.len()).for_each(|layer| visit(lattice.node(layer, x, y)));
        }
    }

    pub(super) fn runs(&self, lattice: &Lattice) -> Vec<Run> {
        let mut runs: Vec<Run> = Vec::new();
        let mut heading = None;
        for (pair, thin) in self.nodes.windows(2).zip(self.thin.windows(2)) {
            let ((layer, ax, ay), (other, bx, by)) = (lattice.split(pair[0]), lattice.split(pair[1]));
            if layer != other {
                heading = None;
                continue;
            }
            let step = (bx - ax, by - ay, thin[0] || thin[1]);
            match runs.last_mut().filter(|_| heading == Some(step)) {
                Some(run) => run.b = (bx, by),
                None => runs.push(Run { layer, a: (ax, ay), b: (bx, by), thin: step.2 }),
            }
            heading = Some(step);
        }
        runs
    }

    pub(super) fn pieces(&self, lattice: &Lattice) -> Vec<Piece> {
        let spot = |(x, y): (i32, i32)| (f64::from(x), f64::from(y));
        let mut pieces: Vec<Piece> = self.runs(lattice).into_iter().map(|Run { layer, a, b, thin }| Piece::Track { layer, a: spot(a), b: spot(b), thin }).collect();
        pieces.extend(self.holes(lattice).map(|(at, thin)| Piece::Via { at: spot(at), thin }));
        pieces
    }
}

fn pad_node(lattice: &Lattice, walls: &Walls, pad: &Pad, on: PcbLayerId, layer: usize) -> Option<u32> {
    let net = u16::try_from(pad.net).unwrap_or(SHUT);
    let (cx, cy) = lattice.nearest(pad.pos);
    let mut best: Option<(bool, i64, u32)> = None;
    for dy in -PAD_REACH..=PAD_REACH {
        for dx in -PAD_REACH..=PAD_REACH {
            let (x, y) = (cx + dx, cy + dy);
            if !lattice.holds(x, y) {
                continue;
            }
            let node = lattice.node(layer, x, y);
            let wall = walls.narrowest()[node as usize];
            let at = lattice.place(x, y);
            let key = (wall != OPEN && wall != net, i64::from(at.x - pad.pos.x).pow(2) + i64::from(at.y - pad.pos.y).pow(2), node);
            if best.is_none_or(|best| key < best) && pad.hit_test_on_layer(at, 0, on, PAD_ERROR) {
                best = Some(key);
            }
        }
    }
    best.map(|(_, _, node)| node).or_else(|| lattice.holds(cx, cy).then(|| lattice.node(layer, cx, cy)))
}

fn track_nodes(lattice: &Lattice, layer: usize, from: V2, to: V2) -> Vec<u32> {
    let steps = ((to - from).euclidean_norm() / lattice.pitch).max(1);
    let mut nodes: Vec<u32> = (0..=steps)
        .map(|step| {
            let along = |a: i32, b: i32| (i64::from(a) + i64::from(b - a) * i64::from(step) / i64::from(steps)) as i32;
            let (x, y) = lattice.nearest(V2::new(along(from.x, to.x), along(from.y, to.y)));
            lattice.node(layer, x, y)
        })
        .collect();
    nodes.dedup();
    nodes
}

fn nodes_of(board: &Board, lattice: &Lattice, walls: &Walls, item: ItemRef) -> Vec<u32> {
    let on: Vec<(PcbLayerId, usize)> = layers_of(board, item).into_iter().filter_map(|layer| Some((layer, lattice.layer_index(layer)?))).collect();
    match board.item(item) {
        Item::Pad(pad) => on.into_iter().filter_map(|(layer, index)| pad_node(lattice, walls, pad, layer, index)).collect(),
        Item::Via(via) => {
            let (x, y) = lattice.nearest(via.pos);
            on.into_iter().map(|(_, index)| lattice.node(index, x, y)).collect()
        }
        Item::Track(track) => on.into_iter().flat_map(|(_, index)| track_nodes(lattice, index, track.start, track.end)).collect(),
        _ => Vec::new(),
    }
}

pub(super) struct Ties {
    pub(super) terminals: Vec<Terminal>,
    pub(super) groups: usize,
    pub(super) zones: BTreeMap<u32, usize>,
    pub(super) cover: Option<Cover>,
}

pub(super) fn ties(board: &Board, data: &ConnectivityData, lattice: &Lattice, walls: &Walls, net: &Net, base_tracks: usize) -> Ties {
    let items = &data.algo.list.items;
    let mut terminals = Vec::new();
    let mut zones: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    let mut islands = Vec::new();
    let mut lone = Vec::new();
    let mut groups = 0;
    for cluster in data.algo.ratsnest_clusters.iter().filter(|cluster| cluster.origin_net() == net.code) {
        let valid = || cluster.items().iter().map(|&id| &items[id]).filter(|item| item.valid());
        let pads = valid().filter(|item| matches!(item.parent, ItemRef::Pad { .. })).count();
        for item in valid() {
            match (&item.zone, item.parent) {
                (Some(fill), ItemRef::Zone(zone)) if cluster.size() == 1 || net.detached.iter().any(|&(layer, at)| item.board_layer() == layer && fill.contains_point(at)) => lone.push((zone, item.board_layer(), fill.clone())),
                (Some(fill), ItemRef::Zone(zone)) => {
                    let slot = zones.entry(zone).or_insert((pads, groups));
                    if pads > slot.0 {
                        *slot = (pads, groups);
                    }
                    if let Some(layer) = lattice.layer_index(item.board_layer()) {
                        islands.push((groups, layer, fill.clone()));
                    }
                }
                (None, ItemRef::Track(index)) if index as usize >= base_tracks => {}
                (None, parent) => {
                    let nodes = nodes_of(board, lattice, walls, parent);
                    if !nodes.is_empty() {
                        terminals.push(Terminal { item: parent, nodes, group: groups });
                    }
                }
                _ => {}
            }
        }
        groups += 1;
    }
    for (zone, layer, fill) in lone {
        let Some(layer) = lattice.layer_index(layer) else { continue };
        let own = Cover::of(lattice, std::iter::once((groups, layer, fill.as_ref())));
        let open = |&node: &u32| [OPEN, u16::try_from(net.code).unwrap_or(SHUT)].contains(&walls.narrowest()[node as usize]);
        let nodes: Vec<u32> = own.iter().flat_map(|own| own.nodes(lattice, |_| true)).filter(open).collect();
        terminals.push(Terminal { item: ItemRef::Zone(zone), nodes, group: groups });
        islands.push((groups, layer, fill));
        groups += 1;
    }
    let cover = Cover::of(lattice, islands.iter().map(|(group, layer, fill)| (*group, *layer, fill.as_ref())));
    Ties { terminals, groups, zones: zones.into_iter().map(|(zone, (_, group))| (zone, group)).collect(), cover }
}

