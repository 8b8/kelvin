use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use super::far::Far;
use super::gate::{Gate, Spot};
use super::grid::{WAYS, aside};
use super::world::World;

const SPOTS: usize = 16;
const UNSEEN: u32 = u32::MAX;
/// Prices in thousandths of a grid step.
pub(super) const STRAIGHT: u64 = 1_000;
pub(super) const SLANT: u64 = 1_414;
const BEND: u64 = 1_500;
/// What the change to another layer costs, as a length of track in nanometres.
const DIVE: i32 = 3_000_000;
/// Nodes to read before a search gives up.
const EFFORT: usize = 3_000_000;

#[derive(Clone, Copy)]
struct Seen {
    cost: u64,
    from: u32,
    at: Spot,
    /// This step was a change of layer.
    dive: bool,
}

/// The middle of a pair from one gate to another. A change of layer stands between two spots of one cell.
pub(super) struct Route {
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) spots: Vec<Spot>,
}

/// How dear a place is that other pairs want too.
#[derive(Clone, Copy)]
pub(super) struct Price {
    pub(super) shared: u64,
}

#[derive(Default)]
pub(super) struct Scratch {
    slots: Vec<u32>,
    seen: Vec<Seen>,
}

pub(super) fn dive_price(world: &World) -> u64 {
    units(world, f64::from(DIVE))
}

fn units(world: &World, length: f64) -> u64 {
    (length * STRAIGHT as f64 / f64::from(world.grid.step)) as u64
}

fn entry(total: u64, cost: u64, slot: usize, arrived: bool) -> Reverse<(u64, u64)> {
    Reverse((total, u64::from(!(cost as u32)) << 32 | (slot as u64) << 1 | u64::from(arrived)))
}

impl Scratch { pub(super) fn count(&self) -> usize { self.seen.iter().filter(|s| s.cost != u64::MAX).count() } }

pub(super) struct Seeker<'a> {
    world: &'a World,
    past: &'a [Vec<u16>],
    price: Price,
    nets: [i32; 2],
    slots: &'a mut Vec<u32>,
    seen: &'a mut Vec<Seen>,
    vias: HashMap<(u32, u8), bool>,
}

impl<'a> Seeker<'a> {
    pub(super) fn new(world: &'a World, past: &'a [Vec<u16>], price: Price, nets: [i32; 2], scratch: &'a mut Scratch) -> Seeker<'a> {
        let Scratch { slots, seen } = scratch;
        slots.resize(world.grid.cells() * world.layers(), UNSEEN);
        for block in seen.chunks(SPOTS) {
            slots[usize::from(block[0].at.layer) * world.grid.cells() + block[0].at.cell as usize] = UNSEEN;
        }
        seen.clear();
        Seeker { world, past, price, nets, slots, seen, vias: HashMap::new() }
    }

    fn slot(&mut self, spot: Spot) -> usize {
        let node = usize::from(spot.layer) * self.world.grid.cells() + spot.cell as usize;
        if self.slots[node] == UNSEEN {
            self.slots[node] = (self.seen.len() / SPOTS) as u32;
            self.seen.extend([Seen { cost: u64::MAX, from: UNSEEN, at: spot, dive: false }; SPOTS]);
        }
        self.slots[node] as usize * SPOTS + usize::from(spot.way) * 2 + usize::from(spot.left)
    }

    fn toll(&self, layer: usize, cell: usize) -> u64 {
        u64::from(self.world.crowd(layer, cell)) * self.price.shared + u64::from(self.past[layer][cell])
    }

    fn units(&self, length: f64) -> u64 {
        units(self.world, length)
    }

    /// The straight run on each side of a pair of vias, in steps of the grid.
    fn run(&self, layer: usize) -> i32 {
        let widening = (self.world.style.via_pitch() - self.world.style.pitch(layer)) / 2;
        (widening + self.world.grid.step - 1) / self.world.grid.step + 1
    }

    fn holds_vias(&mut self, cell: usize, way: usize) -> bool {
        let (world, nets) = (self.world, self.nets);
        *self.vias.entry((cell as u32, (way % 4) as u8)).or_insert_with(|| {
            let far = f64::from(world.style.via_pitch()) / 2.0;
            [far, -far].into_iter().all(|far| nets.iter().all(|&net| world.holds_via(aside(world.grid.at(cell), way % 4, far), net)))
        })
    }

    fn straight(&self, layer: usize, cell: usize, way: usize, steps: i32) -> Option<(usize, u64)> {
        let mut toll = 0;
        let mut last = cell;
        for step in 1..=steps {
            last = self.world.grid.ahead(cell, way, step).filter(|&next| self.world.is_open(layer, next))?;
            toll += self.toll(layer, last);
        }
        Some((last, toll))
    }

    fn step_price(way: usize) -> u64 {
        if way.is_multiple_of(2) { STRAIGHT } else { SLANT }
    }

    /// The spots after a pair of vias straight ahead: on each other layer, onward or back.
    fn dives(&mut self, spot: Spot, open: &mut Vec<(Spot, u64)>) {
        let (layer, way) = (usize::from(spot.layer), usize::from(spot.way));
        let run = self.run(layer);
        let Some((at, before)) = self.straight(layer, spot.cell as usize, way, run) else { return };
        if !self.holds_vias(at, way) {
            return;
        }
        let far = f64::from(self.world.style.via_pitch()) / 2.0;
        let shared: u64 = [far, -far].into_iter().map(|far| u64::from(self.world.via_crowd(aside(self.world.grid.at(at), way, far)))).sum();
        let base = dive_price(self.world) + before + shared * 4 * self.price.shared + run as u64 * Seeker::step_price(way);
        for next in (0..self.world.layers()).filter(|&next| next != layer) {
            for (onward, left) in [(way, spot.left), ((way + 4) % 8, !spot.left)] {
                let steps = self.run(next);
                if let Some((end, after)) = self.straight(next, at, onward, steps) {
                    open.push((Spot { cell: end as u32, layer: next as u8, way: onward as u8, left }, base + after + steps as u64 * Seeker::step_price(onward)));
                }
            }
        }
    }

    pub(super) fn find(&mut self, from: &[Gate], to: &[Gate], tolls: &[Vec<u64>; 2], far: &Far) -> Option<Route> {
        let grid = self.world.grid;
        let mut targets: HashMap<Spot, usize> = HashMap::new();
        for (index, gate) in to.iter().enumerate() {
            let held = targets.entry(gate.spot).or_insert(index);
            if self.units(gate.cost) + tolls[1][index] < self.units(to[*held].cost) + tolls[1][*held] {
                *held = index;
            }
        }
        let world = self.world;
        let goal = |spot: Spot| far.least(world, spot.layer.into(), spot.cell as usize);
        let mut open = BinaryHeap::new();
        let mut starts: HashMap<usize, usize> = HashMap::new();
        for (index, gate) in from.iter().enumerate() {
            let slot = self.slot(gate.spot);
            let cost = self.units(gate.cost) + tolls[0][index];
            if cost < self.seen[slot].cost {
                self.seen[slot] = Seen { cost, from: UNSEEN, at: gate.spot, dive: false };
                starts.insert(slot, index);
                if let Some(ahead) = goal(gate.spot) {
                    open.push(entry(cost + ahead, cost, slot, false));
                }
            }
        }
        let mut dives = Vec::new();
        let mut left = EFFORT;
        while let Some(Reverse((_, rest))) = open.pop() {
            let (cost, slot, arrived) = (u64::from(!((rest >> 32) as u32)), (rest as u32 >> 1) as usize, rest & 1 == 1);
            let Seen { cost: known, at: spot, .. } = self.seen[slot];
            if arrived {
                return Some(self.walk(slot, &starts, targets[&spot]));
            }
            if cost > known {
                continue;
            }
            left = left.checked_sub(1)?;
            if let Some(&gate) = targets.get(&spot) {
                let total = cost + self.units(to[gate].cost) + tolls[1][gate];
                open.push(entry(total, total, slot, true));
            }
            let layer = usize::from(spot.layer);
            for turn in [0, 1, WAYS.len() - 1] {
                let way = (usize::from(spot.way) + turn) % WAYS.len();
                let Some(cell) = grid.ahead(spot.cell as usize, way, 1).filter(|&cell| self.world.is_open(layer, cell)) else { continue };
                let price = Seeker::step_price(way) + if turn == 0 { 0 } else { BEND } + self.toll(layer, cell);
                self.reach(Spot { cell: cell as u32, way: way as u8, ..spot }, slot, cost + price, false, &mut open, &goal);
            }
            dives.clear();
            self.dives(spot, &mut dives);
            for &(next, price) in &dives {
                self.reach(next, slot, cost + price, true, &mut open, &goal);
            }
        }
        None
    }

    fn reach(&mut self, spot: Spot, from: usize, cost: u64, dive: bool, open: &mut BinaryHeap<Reverse<(u64, u64)>>, goal: &impl Fn(Spot) -> Option<u64>) {
        let slot = self.slot(spot);
        let Some(ahead) = goal(spot) else { return };
        if cost < self.seen[slot].cost {
            self.seen[slot] = Seen { cost, from: from as u32, at: spot, dive };
            open.push(entry(cost + ahead, cost, slot, false));
        }
    }

    fn walk(&self, end: usize, starts: &HashMap<usize, usize>, to: usize) -> Route {
        let mut spots = vec![self.seen[end].at];
        let mut slot = end;
        while self.seen[slot].from != UNSEEN {
            let before = self.seen[slot].from as usize;
            if self.seen[slot].dive {
                let old = self.seen[before].at;
                let at = self.world.grid.ahead(old.cell as usize, old.way.into(), self.run(old.layer.into())).expect("the search went there") as u32;
                spots.push(Spot { cell: at, ..self.seen[slot].at });
                spots.push(Spot { cell: at, ..old });
            }
            slot = before;
            spots.push(self.seen[slot].at);
        }
        spots.reverse();
        Route { from: starts[&slot], to, spots }
    }
}
