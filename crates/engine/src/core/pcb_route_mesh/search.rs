use super::heap::RadixHeap;
use super::lattice::{DX, DY, Lattice};
use super::walls::{OPEN, Walls};

pub(super) const STEP: u32 = 100;
const DIAGONAL: u32 = 141;
const SOFT_TURN: u32 = 60;
const HARD_TURN: u32 = 400;
const NECK: u32 = 200;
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
    pub(super) sources: &'a [u32],
    pub(super) goals: &'a [u32],
    pub(super) toward: Option<Bounds>,
    pub(super) window: Bounds,
    pub(super) lands: &'a dyn Fn(u32) -> bool,
    pub(super) via_clear: &'a dyn Fn(i32, i32) -> bool,
}

const GOAL: u8 = 1;

#[derive(Clone, Copy, Default)]
struct Cell {
    cost: u32,
    epoch: u16,
    from: u8,
    mark: u8,
}

#[derive(Clone, Copy)]
struct Frame {
    low: (i32, i32),
    high: (i32, i32),
    across: u32,
    up: u32,
}

impl Frame {
    fn of(window: Bounds) -> Frame {
        let bits = |span: i32| (span as u32 + 1).next_power_of_two().trailing_zeros();
        let across = bits(window.high.0 - window.low.0);
        Frame { low: window.low, high: window.high, across, up: across + bits(window.high.1 - window.low.1) }
    }

    fn holds(self, x: i32, y: i32) -> bool {
        x >= self.low.0 && y >= self.low.1 && x <= self.high.0 && y <= self.high.1
    }

    fn at(self, layer: usize, x: i32, y: i32) -> usize {
        layer << self.up | ((y - self.low.1) as usize) << self.across | (x - self.low.0) as usize
    }

    fn split(self, at: usize) -> (usize, i32, i32) {
        let x = at & ((1 << self.across) - 1);
        let y = (at >> self.across) & ((1 << (self.up - self.across)) - 1);
        (at >> self.up, x as i32 + self.low.0, y as i32 + self.low.1)
    }
}

pub(super) struct Scratch {
    cells: Vec<Cell>,
    epoch: u16,
    heap: RadixHeap,
    pub(super) expanded: usize,
}

impl Scratch {
    pub(super) fn new() -> Scratch {
        Scratch { cells: Vec::new(), epoch: 0, heap: RadixHeap::new(), expanded: 0 }
    }

    fn renew(&mut self, size: usize) {
        self.heap.clear();
        if self.epoch == u16::MAX || self.cells.len() < size {
            self.cells = vec![Cell::default(); size.max(self.cells.len())];
            self.epoch = 0;
        }
        self.epoch += 1;
    }

    fn cell(&mut self, at: usize) -> &mut Cell {
        let epoch = self.epoch;
        let cell = &mut self.cells[at];
        if cell.epoch != epoch {
            *cell = Cell { cost: u32::MAX, epoch, from: START, mark: 0 };
        }
        cell
    }

    fn improve(&mut self, at: usize, cost: u32, from: u8, left: u32) {
        let cell = self.cell(at);
        if cost < cell.cost {
            (cell.cost, cell.from) = (cost, from);
            self.heap.push(cost.saturating_add(left), at as u32);
        }
    }

    pub(super) fn find(&mut self, terrain: &Terrain<'_>, errand: &Errand<'_>) -> Option<Vec<u32>> {
        let lattice = terrain.lattice;
        let frame = Frame::of(errand.window);
        self.renew(lattice.layers.len() << frame.up);
        let left = |x: i32, y: i32| {
            errand.toward.map_or(0, |bounds| {
                let (dx, dy) = bounds.gap(x, y);
                STEP * dx.max(dy) + (DIAGONAL - STEP) * dx.min(dy)
            })
        };
        for (layer, x, y) in errand.goals.iter().map(|&goal| lattice.split(goal)).filter(|&(_, x, y)| frame.holds(x, y)) {
            self.cell(frame.at(layer, x, y)).mark = GOAL;
        }
        for (layer, x, y) in errand.sources.iter().map(|&source| lattice.split(source)).filter(|&(_, x, y)| frame.holds(x, y)) {
            self.improve(frame.at(layer, x, y), 0, START, left(x, y));
        }
        while let Some((key, at)) = self.heap.pop() {
            let at = at as usize;
            let (layer, x, y) = frame.split(at);
            let Cell { cost, from, mark, .. } = self.cells[at];
            if key > cost.saturating_add(left(x, y)) {
                continue;
            }
            let node = lattice.node(layer, x, y);
            if mark == GOAL || (errand.lands)(node) {
                return Some(self.trace(lattice, frame, at));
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
                    if !frame.holds(tx, ty) {
                        continue;
                    }
                    let Some(ground) = terrain.ground(lattice.node(layer, tx, ty)) else { continue };
                    let base = if direction % 2 == 0 { STEP } else { DIAGONAL };
                    let step = base * terrain.layer_cost[layer] / STEP + ground + turn;
                    self.improve(frame.at(layer, tx, ty), cost.saturating_add(step), direction, left(tx, ty));
                }
            }
            if from < 8 || from == START {
                self.dive(terrain, errand, frame, (layer, x, y), cost, left(x, y));
            }
        }
        None
    }

    fn dive(&mut self, terrain: &Terrain<'_>, errand: &Errand<'_>, frame: Frame, (layer, x, y): (usize, i32, i32), cost: u32, left: u32) {
        let lattice = terrain.lattice;
        let spot = y as usize * lattice.nx + x as usize;
        if !terrain.passes(terrain.walls.via[spot]) || !(errand.via_clear)(x, y) {
            return;
        }
        let cost = cost.saturating_add(terrain.via_cost + terrain.pressure(terrain.crowd[0], lattice.nodes() + spot));
        for other in (0..lattice.layers.len()).filter(|&other| other != layer) {
            let node = lattice.node(other, x, y);
            let at = frame.at(other, x, y);
            let goal = self.cell(at).mark == GOAL || (errand.lands)(node);
            if goal || (terrain.allowed >> other & 1 == 1 && terrain.ground(node).is_some()) {
                self.improve(at, cost, 8 + layer as u8, left);
            }
        }
    }

    fn trace(&self, lattice: &Lattice, frame: Frame, end: usize) -> Vec<u32> {
        let mut path = Vec::new();
        let mut at = end;
        loop {
            let (layer, x, y) = frame.split(at);
            path.push(lattice.node(layer, x, y));
            at = match self.cells[at].from {
                START => break,
                from @ 0..8 => frame.at(layer, x - DX[from as usize], y - DY[from as usize]),
                from => frame.at(usize::from(from - 8), x, y),
            };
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

    fn wide(&self, at: usize) -> Option<u32> {
        self.passes(self.walls.track[at]).then(|| self.pressure(self.crowd[0], at))
    }

    fn thin(&self, at: usize) -> Option<u32> {
        self.passes(self.walls.neck[at]).then(|| NECK + self.pressure(self.crowd[1], at))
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
