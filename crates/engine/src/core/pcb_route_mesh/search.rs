use rustc_hash::FxHashMap;

use super::heap::RadixHeap;
use super::lattice::{DX, DY, Lattice, TILE_NODES};
use super::stubs::Stub;
use super::walls::{OPEN, Walls};

pub(super) const STEP: u32 = 100;
const DIAGONAL: u32 = 141;
const SOFT_TURN: u32 = 60;
const HARD_TURN: u32 = 400;
const NECK: u32 = 200;
const SMALL: u32 = 800;
const START: u8 = 255;
const MANY: u32 = 4;

#[derive(Clone, Copy, Debug)]
pub(super) struct Bounds {
    pub(super) low: (i32, i32),
    pub(super) high: (i32, i32),
}

impl Bounds {
    pub(super) fn at(x: i32, y: i32) -> Bounds {
        Bounds { low: (x, y), high: (x, y) }
    }

    pub(super) fn with(self, other: Bounds) -> Bounds {
        Bounds { low: (self.low.0.min(other.low.0), self.low.1.min(other.low.1)), high: (self.high.0.max(other.high.0), self.high.1.max(other.high.1)) }
    }

    pub(super) fn grown(self, by: i32) -> Bounds {
        Bounds { low: (self.low.0 - by, self.low.1 - by), high: (self.high.0 + by, self.high.1 + by) }
    }

    pub(super) fn span(self) -> i32 {
        (self.high.0 - self.low.0).max(self.high.1 - self.low.1)
    }

    fn gap(self, x: i32, y: i32) -> (u32, u32) {
        ((self.low.0 - x).max(x - self.high.0).max(0) as u32, (self.low.1 - y).max(y - self.high.1).max(0) as u32)
    }

    fn holds(self, x: i32, y: i32) -> bool {
        x >= self.low.0 && y >= self.low.1 && x <= self.high.0 && y <= self.high.1
    }

    pub(super) fn meets(self, other: Bounds) -> bool {
        self.low.0 <= other.high.0 && other.low.0 <= self.high.0 && self.low.1 <= other.high.1 && other.low.1 <= self.high.1
    }

    pub(super) fn within(self, lattice: &Lattice) -> Bounds {
        Bounds { low: (self.low.0.max(0), self.low.1.max(0)), high: (self.high.0.min(lattice.nx as i32 - 1), self.high.1.min(lattice.ny as i32 - 1)) }
    }

    pub(super) fn apart(self, other: Bounds) -> i32 {
        (self.low.0 - other.high.0).max(other.low.0 - self.high.0).max(0) + (self.low.1 - other.high.1).max(other.low.1 - self.high.1).max(0)
    }
}

pub(super) struct Terrain<'a> {
    pub(super) lattice: &'a Lattice,
    pub(super) walls: &'a Walls,
    pub(super) crowd: [&'a [u8]; 2],
    pub(super) history: &'a [u16],
    pub(super) layer_cost: &'a [u32],
    pub(super) allowed: u32,
    pub(super) net: u16,
    pub(super) present: u32,
    pub(super) via_cost: u32,
}

pub(super) struct Errand<'a> {
    pub(super) sources: &'a [(u32, u32)],
    pub(super) goals: &'a [u32],
    pub(super) doors: &'a FxHashMap<u32, u32>,
    pub(super) toward: Option<Bounds>,
    pub(super) window: Bounds,
    pub(super) lands: &'a dyn Fn(u32) -> bool,
    pub(super) via_clear: &'a dyn Fn(i32, i32) -> bool,
}

const GOAL: u8 = 1;
const DOOR: u8 = 2;
const THROUGH: u32 = 1 << 31;

#[derive(Clone, Copy)]
struct Cell {
    cost: u32,
    from: u8,
    mark: u8,
}

const FRESH: Cell = Cell { cost: u32::MAX, from: START, mark: 0 };

pub(super) struct Scratch {
    pages: Vec<(u32, u32)>,
    cells: Vec<Cell>,
    used: u32,
    epoch: u32,
    heap: RadixHeap,
    pub(super) expanded: usize,
}

impl Scratch {
    pub(super) fn new(lattice: &Lattice) -> Scratch {
        Scratch { pages: vec![(0, 0); lattice.nodes() / TILE_NODES], cells: Vec::new(), used: 0, epoch: 0, heap: RadixHeap::new(), expanded: 0 }
    }

    fn renew(&mut self) {
        self.heap.clear();
        self.used = 0;
        self.epoch += 1;
    }

    fn cell(&mut self, node: u32) -> &mut Cell {
        let (tile, at) = (node as usize / TILE_NODES, node as usize % TILE_NODES);
        let page = &mut self.pages[tile];
        if page.0 != self.epoch {
            *page = (self.epoch, self.used);
            let start = self.used as usize * TILE_NODES;
            self.used += 1;
            if self.cells.len() < start + TILE_NODES {
                self.cells.resize(start + TILE_NODES, FRESH);
            }
            self.cells[start..start + TILE_NODES].fill(FRESH);
        }
        &mut self.cells[page.1 as usize * TILE_NODES + at]
    }

    fn improve(&mut self, node: u32, cost: u32, from: u8, left: u32) {
        let cell = self.cell(node);
        if cost < cell.cost {
            (cell.cost, cell.from) = (cost, from);
            self.heap.push(cost.saturating_add(left), node);
        }
    }

    pub(super) fn find(&mut self, terrain: &Terrain<'_>, errand: &Errand<'_>) -> Option<Vec<u32>> {
        let lattice = terrain.lattice;
        let window = errand.window;
        self.renew();
        let left = |x: i32, y: i32| {
            errand.toward.map_or(0, |bounds| {
                let (dx, dy) = bounds.gap(x, y);
                STEP * dx.max(dy) + (DIAGONAL - STEP) * dx.min(dy)
            })
        };
        let inside = |node: u32| {
            let (_, x, y) = lattice.split(node);
            window.holds(x, y).then(|| (node, left(x, y)))
        };
        for (goal, _) in errand.goals.iter().copied().filter_map(inside) {
            self.cell(goal).mark |= GOAL;
        }
        for (door, _) in errand.doors.keys().copied().filter_map(inside) {
            self.cell(door).mark |= DOOR;
        }
        for &(source, cost) in errand.sources {
            if let Some((source, left)) = inside(source) {
                self.improve(source, cost, START, left);
            }
        }
        while let Some((key, node)) = self.heap.pop() {
            if node & THROUGH != 0 {
                return Some(self.trace(lattice, node ^ THROUGH));
            }
            let (layer, x, y) = lattice.split(node);
            let Cell { cost, from, mark } = *self.cell(node);
            if key > cost.saturating_add(left(x, y)) {
                continue;
            }
            if mark & GOAL != 0 || (errand.lands)(node) {
                return Some(self.trace(lattice, node));
            }
            if mark & DOOR != 0 {
                self.heap.push(cost.saturating_add(errand.doors[&node]), node | THROUGH);
            }
            self.expanded += 1;
            if terrain.allowed >> layer & 1 == 1 {
                for direction in 0..8u8 {
                    let turn = if from < 8 {
                        let bend = (direction + 8 - from) % 8;
                        match bend.min(8 - bend) {
                            0 => 0,
                            1 => SOFT_TURN,
                            2 => HARD_TURN,
                            _ => continue,
                        }
                    } else {
                        0
                    };
                    let (tx, ty) = (x + DX[direction as usize], y + DY[direction as usize]);
                    if !window.holds(tx, ty) {
                        continue;
                    }
                    let next = lattice.node(layer, tx, ty);
                    let Some(ground) = terrain.ground(next) else { continue };
                    let base = if direction % 2 == 0 { STEP } else { DIAGONAL };
                    let step = base * terrain.layer_cost[layer] / STEP + ground + turn;
                    self.improve(next, cost.saturating_add(step), direction, left(tx, ty));
                }
            }
            if from < 8 || from == START {
                self.dive(terrain, errand, (layer, x, y), cost, left(x, y));
            }
        }
        None
    }

    fn dive(&mut self, terrain: &Terrain<'_>, errand: &Errand<'_>, (layer, x, y): (usize, i32, i32), cost: u32, left: u32) {
        let lattice = terrain.lattice;
        let spot = lattice.spot(x, y);
        let Some((hole, _)) = terrain.hole(spot).filter(|_| (errand.via_clear)(x, y)) else { return };
        let cost = cost.saturating_add(terrain.via_cost + hole);
        for other in (0..lattice.layers.len()).filter(|&other| other != layer) {
            let node = lattice.node(other, x, y);
            let goal = self.cell(node).mark != 0 || (errand.lands)(node);
            if goal || (terrain.allowed >> other & 1 == 1 && terrain.ground(node).is_some()) {
                self.improve(node, cost, 8 + layer as u8, left);
            }
        }
    }

    fn trace(&mut self, lattice: &Lattice, end: u32) -> Vec<u32> {
        let mut path = vec![end];
        loop {
            let node = path[path.len() - 1];
            let (layer, x, y) = lattice.split(node);
            path.push(match self.cell(node).from {
                START => break,
                from @ 0..8 => lattice.node(layer, x - DX[from as usize], y - DY[from as usize]),
                from => lattice.node(usize::from(from - 8), x, y),
            });
        }
        path.reverse();
        path
    }
}

impl Terrain<'_> {
    fn passes(&self, wall: u16) -> bool {
        wall == OPEN || wall == self.net
    }

    fn pressure(&self, crowd: &[u8], at: usize) -> u32 {
        self.present * u32::from(crowd[at]).min(MANY) + u32::from(self.history[at])
    }

    pub(super) fn through(&self, stub: &Stub) -> u32 {
        let crowd = self.crowd[usize::from(stub.thin)];
        stub.beside.iter().map(|&[a, b]| self.pressure(crowd, a as usize).min(self.pressure(crowd, b as usize))).fold(stub.cost, u32::saturating_add)
    }

    pub(super) fn hole(&self, spot: usize) -> Option<(u32, bool)> {
        let at = self.lattice.nodes() + spot;
        let wide = self.passes(self.walls.via[spot]).then(|| (self.pressure(self.crowd[0], at), false));
        let small = self.walls.small.as_ref().filter(|small| self.passes(small[spot])).map(|_| (SMALL + self.pressure(self.crowd[1], at), true));
        wide.into_iter().chain(small).min()
    }

    fn wide(&self, at: usize) -> Option<u32> {
        self.passes(self.walls.track[at]).then(|| self.pressure(self.crowd[0], at))
    }

    fn thin(&self, at: usize) -> Option<u32> {
        self.walls.neck.as_ref().filter(|neck| self.passes(neck[at])).map(|_| NECK + self.pressure(self.crowd[1], at))
    }

    fn ground(&self, node: u32) -> Option<u32> {
        let at = node as usize;
        match self.wide(at) {
            Some(wide) if wide <= NECK => Some(wide),
            Some(wide) => Some(self.thin(at).map_or(wide, |thin| thin.min(wide))),
            None => self.thin(at),
        }
    }

    pub(super) fn narrows(&self, node: u32) -> bool {
        let at = node as usize;
        match (self.wide(at), self.thin(at)) {
            (Some(wide), Some(thin)) => thin < wide,
            (wide, _) => wide.is_none(),
        }
    }
}
