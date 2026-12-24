use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::geom::V2;

use super::super::pcb_escape::problem::apart;
use super::far::Far;
use super::gate::{Gate, Spot};
use super::grid::{WAYS, Window, aside};
use super::seen::{Record, Scratch, Seen, UNSEEN};
use super::world::World;

const TRAIL: usize = 300;
/// Prices in thousandths of a grid step.
pub(super) const STRAIGHT: u64 = 1_000;
pub(super) const SLANT: u64 = 1_414;
/// What a straight step costs more where no other planned copper runs beside it, so that pairs gather in lanes.
const LONE: u64 = 250;
/// What a bend and the change to another layer cost, as a length of track in nanometres.
const BEND: i32 = 1_000_000;
const DIVE: i32 = 3_000_000;
pub(super) const BARRED: u64 = u64::MAX / 4;

/// The middle of a pair from one gate to another. A change of layer stands between two spots of one cell.
#[derive(Clone, Debug)]
pub(super) struct Route {
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) spots: Vec<Spot>,
}

/// How dear a place is that other pairs want too.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Price {
    Shared(u64),
    Wall,
}

impl Price {
    pub(super) fn of(self, others: u64) -> Option<u64> {
        match self {
            Price::Shared(price) => Some(others * price),
            Price::Wall => (others == 0).then_some(0),
        }
    }
}

/// A place that a pair keeps out of, because its own copper came too close to itself there.
pub(super) struct Shunned {
    pub(super) layer: Option<usize>,
    pub(super) at: V2,
    pub(super) radius: f64,
}

impl Shunned {
    pub(super) fn holds(&self, layer: usize, at: V2) -> bool {
        self.layer.is_none_or(|on| on == layer) && apart(self.at, at) < self.radius
    }
}

pub(super) fn dive_price(world: &World) -> u64 {
    units(world, f64::from(DIVE))
}

fn units(world: &World, length: f64) -> u64 {
    (length * STRAIGHT as f64 / f64::from(world.grid.step)) as u64
}

fn entry(total: u64, cost: u32, slot: usize, arrived: bool) -> Reverse<(u64, u64)> {
    Reverse((total, u64::from(!cost) << 32 | (slot as u64) << 1 | u64::from(arrived)))
}

fn capped(cost: u64) -> u32 {
    cost.min(u64::from(u32::MAX - 1)) as u32
}

/// The board with what each place costs now.
#[derive(Clone, Copy)]
pub(super) struct Field<'a> {
    pub(super) world: &'a World,
    pub(super) past: &'a [Vec<u16>],
    pub(super) price: Price,
}

impl Field<'_> {
    pub(super) fn is_open(&self, layer: usize, cell: usize) -> bool {
        self.world.is_open(layer, cell) && self.toll(layer, cell).is_some()
    }

    fn toll(&self, layer: usize, cell: usize) -> Option<u64> {
        Some(self.price.of(self.world.crowd(layer, cell).into())? + u64::from(self.past[layer][cell]))
    }

    pub(super) fn least_toll(&self, layer: usize, low: (i32, i32), wide: i32) -> Option<u64> {
        let cells = (low.1..low.1 + wide).flat_map(|y| (low.0..low.0 + wide).filter_map(move |x| self.world.grid.cell(x, y)));
        cells.filter(|&cell| self.world.is_open(layer, cell)).filter_map(|cell| self.toll(layer, cell)).min()
    }
}

pub(super) struct Seeker<'a> {
    field: Field<'a>,
    world: &'a World,
    nets: [i32; 2],
    seen: Record<'a>,
    vias: HashMap<(u32, u8), bool>,
    avoid: &'a [Shunned],
}

impl<'a> Seeker<'a> {
    pub(super) fn new(field: Field<'a>, nets: [i32; 2], (window, avoid): (Window, &'a [Shunned]), scratch: &'a mut Scratch) -> Seeker<'a> {
        Seeker { field, world: field.world, nets, seen: Record::new(field.world.grid, window, field.world.layers(), scratch), vias: HashMap::new(), avoid }
    }

    fn units(&self, length: f64) -> u64 {
        units(self.world, length)
    }

    fn run(&self, layer: usize) -> i32 {
        let style = &self.world.style;
        let widening = (style.via_pitch() - style.pitch(layer)) / 2;
        self.steps(widening.max(style.via_ring() + style.widths[layer] / 2)) + 1
    }

    fn steps(&self, length: i32) -> i32 {
        (length + self.world.grid.step - 1) / self.world.grid.step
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
            last = self.world.grid.ahead(cell, way, step).filter(|&next| self.world.is_open(layer, next) && !self.avoid.iter().any(|shunned| shunned.holds(layer, self.world.grid.at(next))))?;
            toll += self.field.toll(layer, last)?;
        }
        Some((last, toll))
    }

    fn step_price(way: usize) -> u64 {
        if way.is_multiple_of(2) { STRAIGHT } else { SLANT }
    }

    /// What a step costs more where no planned copper runs beside it.
    fn alone(&self, layer: usize, cell: usize, way: usize) -> u64 {
        let beside = |way: usize| self.world.grid.ahead(cell, way, 1).is_some_and(|cell| self.world.crowd(layer, cell) > 0);
        if beside((way + 2) % 8) || beside((way + 6) % 8) { 0 } else { LONE }
    }

    /// Where the way to a slot has been, without its last straight stretch.
    fn trail(&self, slot: usize) -> Vec<(usize, V2)> {
        let last = self.seen.at(slot);
        let spots = self.seen.back(slot).take(TRAIL).map(|slot| self.seen.at(slot)).skip_while(|at| (at.layer, at.way) == (last.layer, last.way));
        spots.map(|at| (at.layer.into(), self.world.grid.at(at.cell as usize))).collect()
    }

    fn meets(&self, trail: &[(usize, V2)], layer: Option<usize>, cell: usize, far: i32) -> bool {
        let at = self.world.grid.at(cell);
        let square = |value: i32| i64::from(value) * i64::from(value);
        trail.iter().any(|&(on, before)| layer.is_none_or(|layer| layer == on) && square(before.x - at.x) + square(before.y - at.y) < square(far))
    }

    /// The spots after a pair of vias straight ahead: on each other layer, onward or back.
    fn dives(&mut self, slot: usize, cost: u64, open: &mut Vec<(Spot, u64)>) {
        let spot = self.seen.at(slot);
        let (layer, way) = (usize::from(spot.layer), usize::from(spot.way));
        let run = self.run(layer);
        let Some((at, before)) = self.straight(layer, spot.cell as usize, way, run) else { return };
        if !self.holds_vias(at, way) {
            return;
        }
        let far = f64::from(self.world.style.via_pitch()) / 2.0;
        let shared: u64 = [far, -far].into_iter().map(|far| u64::from(self.world.via_crowd(aside(self.world.grid.at(at), way, far)))).sum();
        let Some(shared) = self.field.price.of(shared * 4) else { return };
        let base = dive_price(self.world) + before + shared + run as u64 * Seeker::step_price(way);
        for next in (0..self.world.layers()).filter(|&next| next != layer) {
            for (onward, left) in [(way, spot.left), ((way + 4) % 8, !spot.left)] {
                let steps = self.run(next);
                if let Some((end, after)) = self.straight(next, at, onward, steps) {
                    open.push((Spot { cell: end as u32, layer: next as u8, way: onward as u8, left }, base + after + steps as u64 * Seeker::step_price(onward)));
                }
            }
        }
        open.retain(|&(next, price)| capped(cost + price) < self.seen.cost(next));
        if !open.is_empty() && self.seen.get(slot).dived {
            let trail = self.trail(slot);
            let style = &self.world.style;
            let ring = style.via_ring() + style.via_pitch() / 2 + style.half(layer);
            if self.meets(&trail, None, at, ring) {
                open.clear();
            }
            open.retain(|(end, _)| !self.meets(&trail, Some(end.layer.into()), end.cell as usize, 2 * style.half(end.layer.into()) + style.clearance));
        }
    }

    pub(super) fn find(&mut self, from: &[Gate], to: &[Gate], tolls: &[Vec<u64>; 2], far: &Far, effort: &mut usize) -> Option<Route> {
        let mut targets: HashMap<Spot, usize> = HashMap::new();
        for (index, gate) in to.iter().enumerate().filter(|&(index, _)| tolls[1][index] < BARRED) {
            let held = targets.entry(gate.spot).or_insert(index);
            if self.units(gate.cost) + tolls[1][index] < self.units(to[*held].cost) + tolls[1][*held] {
                *held = index;
            }
        }
        let field = self.field;
        let goal = |spot: Spot| far.least(&field, spot);
        let mut open = BinaryHeap::new();
        let mut starts: HashMap<usize, usize> = HashMap::new();
        for (index, gate) in from.iter().enumerate() {
            let (Some(ahead), Some(slot)) = (goal(gate.spot).filter(|_| tolls[0][index] < BARRED), self.seen.slot(gate.spot)) else { continue };
            let cost = capped(self.units(gate.cost) + tolls[0][index]);
            if cost < self.seen.get(slot).cost {
                self.seen.set(slot, Seen { cost, from: UNSEEN, dive: false, dived: false });
                starts.insert(slot, index);
                open.push(entry(u64::from(cost) + ahead, cost, slot, false));
            }
        }
        let mut dives = Vec::new();
        let bend = self.units(f64::from(BEND));
        while let Some(Reverse((_, rest))) = open.pop() {
            let (cost, slot, arrived) = (!((rest >> 32) as u32), (rest as u32 >> 1) as usize, rest & 1 == 1);
            let spot = self.seen.at(slot);
            if arrived {
                return Some(self.walk(slot, &starts, targets[&spot]));
            }
            if cost > self.seen.get(slot).cost {
                continue;
            }
            let cost = u64::from(cost);
            *effort = effort.checked_sub(1)?;
            if let Some(&gate) = targets.get(&spot) {
                let total = cost + self.units(to[gate].cost) + tolls[1][gate];
                open.push(entry(total, capped(total), slot, true));
            }
            let layer = usize::from(spot.layer);
            for turn in [0, 1, WAYS.len() - 1] {
                let way = (usize::from(spot.way) + turn) % WAYS.len();
                let steps = if turn == 0 { 1 } else { self.steps(self.world.style.pitch(layer)) };
                let Some((cell, toll)) = self.straight(layer, spot.cell as usize, way, steps) else { continue };
                let price = steps as u64 * Seeker::step_price(way) + if turn == 0 { self.alone(layer, cell, way) } else { bend } + toll;
                self.reach(Spot { cell: cell as u32, way: way as u8, ..spot }, slot, cost + price, false, &mut open, &goal);
            }
            dives.clear();
            self.dives(slot, cost, &mut dives);
            for &(next, price) in &dives {
                self.reach(next, slot, cost + price, true, &mut open, &goal);
            }
        }
        None
    }

    fn reach(&mut self, spot: Spot, from: usize, cost: u64, dive: bool, open: &mut BinaryHeap<Reverse<(u64, u64)>>, goal: &impl Fn(Spot) -> Option<u64>) {
        let Some(ahead) = goal(spot) else { return };
        let Some(slot) = self.seen.slot(spot) else { return };
        let capped = capped(cost);
        if capped < self.seen.get(slot).cost {
            let dived = dive || self.seen.get(from).dived;
            self.seen.set(slot, Seen { cost: capped, from: from as u32, dive, dived });
            open.push(entry(cost + ahead, capped, slot, false));
        }
    }

    fn walk(&self, end: usize, starts: &HashMap<usize, usize>, to: usize) -> Route {
        let mut spots = vec![self.seen.at(end)];
        let mut start = end;
        for (slot, before) in self.seen.back(end).zip(self.seen.back(end).skip(1)) {
            let old = self.seen.at(before);
            if self.seen.get(slot).dive {
                let at = self.world.grid.ahead(old.cell as usize, old.way.into(), self.run(old.layer.into())).expect("the search went there") as u32;
                spots.push(Spot { cell: at, ..self.seen.at(slot) });
                spots.push(Spot { cell: at, ..old });
            }
            spots.push(old);
            start = before;
        }
        spots.reverse();
        Route { from: starts[&start], to, spots }
    }
}
