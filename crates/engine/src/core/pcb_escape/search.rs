use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::geom::V2;

use super::field::Field;
use super::lattice::FREE;
use super::problem::{Problem, SURFACE, Want};
use super::ring::{Leg, Ring, octile};

const PASSES: usize = 8;
const NOWHERE: u32 = u32::MAX;
const UNIT: i64 = 100;

/// Prices in `UNIT` nanometres of track.
#[derive(Clone, Copy)]
struct Prices {
    dive: i64,
    bend: i64,
    cross: i64,
    parted: i64,
}

pub(crate) type Path = Vec<u32>;

#[derive(Clone, Copy)]
struct Seen {
    turn: u32,
    cost: i64,
    from: u32,
}

/// An exit is priced in two steps: the way beyond the edge, and only for the best ones the order among the others.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Stage {
    Path,
    Exit,
    Out,
}

/// Paths that share no node. Each change keeps that true.
pub(crate) struct Search<'a> {
    problem: &'a Problem,
    field: &'a Field,
    ring: Ring,
    prices: Prices,
    starts: &'a [Vec<usize>],
    used: Vec<bool>,
    beside: Vec<u32>,
    seen: Vec<Seen>,
    turn: u32,
    exits: Vec<Option<usize>>,
    legs: Vec<Vec<(usize, Leg)>>,
    pub(crate) paths: Vec<Option<Path>>,
}

impl<'a> Search<'a> {
    pub(crate) fn new(problem: &'a Problem, field: &'a Field, starts: &'a [Vec<usize>], paths: Vec<Option<Path>>) -> Search<'a> {
        let step = i64::from(problem.rules.step()) / UNIT;
        let pitch = i64::from(problem.pitch) / UNIT;
        let count = field.len();
        let mut search = Search {
            problem,
            field,
            ring: Ring::new(problem.pads().grown(problem.margin)),
            prices: Prices { dive: 2 * pitch, bend: step, cross: 6 * pitch, parted: 4 },
            starts,
            used: vec![false; count],
            beside: vec![0; count],
            seen: vec![Seen { turn: 0, cost: 0, from: NOWHERE }; count],
            turn: 0,
            exits: vec![None; problem.pins.len()],
            legs: vec![Vec::new(); problem.layers],
            paths: vec![None; problem.pins.len()],
        };
        for (pin, path) in paths.into_iter().enumerate() {
            if let Some(path) = path {
                search.lay(pin, path);
            }
        }
        search
    }

    fn toward(&self, pin: usize) -> V2 {
        match self.problem.pins[pin].want {
            Want::Leave { toward } => toward,
            _ => unreachable!("only a pin that leaves has a path"),
        }
    }

    fn lay(&mut self, pin: usize, path: Path) {
        let exit = path[path.len() - 1] as usize;
        for &node in &path {
            self.used[node as usize] = true;
        }
        let leg = self.ring.leg(self.field.at(exit), self.toward(pin));
        self.legs[self.field.layer_of(exit)].push((pin, leg));
        self.exits[pin] = Some(exit);
        self.paths[pin] = Some(path);
    }

    fn lift(&mut self, pin: usize) {
        if let Some(exit) = self.exits[pin].take() {
            self.legs[self.field.layer_of(exit)].retain(|&(other, _)| other != pin);
        }
        for node in self.paths[pin].take().into_iter().flatten() {
            self.used[node as usize] = false;
        }
    }

    fn mark_beside(&mut self, mate: usize) -> bool {
        let Some(path) = &self.paths[mate] else { return false };
        for &node in path {
            for (next, _) in self.field.neighbours(node as usize) {
                self.beside[next] = self.turn;
            }
        }
        true
    }

    /// The price of the place among the other exits: the ways it crosses, and the distance to the mate of a pair.
    fn order_price(&self, pin: usize, node: usize) -> i64 {
        let layer = self.field.layer_of(node);
        let exit = self.field.at(node);
        let leg = self.ring.leg(exit, self.toward(pin));
        let crossed = self.legs[layer].iter().filter(|&&(other, held)| other != pin && self.ring.crosses(leg, held)).count() as i64;
        let mate = self.problem.pins[pin].mate.and_then(|mate| self.exits[mate]);
        let parted = mate.map_or(0, |mate| if self.field.layer_of(mate) == layer { octile(self.field.at(mate), exit) * self.prices.parted / UNIT } else { 4 * self.prices.cross });
        self.prices.cross * crossed + parted
    }

    fn beyond(&self, pin: usize, node: usize) -> i64 {
        self.ring.outside(self.field.at(node), self.toward(pin)) / UNIT
    }

    fn dive_price(&self, start: usize) -> i64 {
        if self.field.layer_of(start) == SURFACE { 0 } else { self.prices.dive }
    }

    fn bend_price(&self, before: u32, here: V2, there: V2) -> i64 {
        if before == NOWHERE {
            return 0;
        }
        let before = self.field.at(before as usize);
        if (before.x == here.x) == (here.x == there.x) { 0 } else { self.prices.bend }
    }

    /// The best path that shares no node and costs less than `ceiling`.
    fn find(&mut self, pin: usize, ceiling: i64) -> Option<Path> {
        let toward = self.toward(pin);
        let net = self.problem.pins[pin].net;
        let (field, starts) = (self.field, self.starts);
        self.turn += 1;
        let coupled = self.problem.pins[pin].mate.is_some_and(|mate| self.mark_beside(mate));
        let goal = |at: V2| octile(at, toward) / UNIT;
        let mut open = BinaryHeap::new();
        for &node in &starts[pin] {
            let cost = self.dive_price(node);
            self.seen[node] = Seen { turn: self.turn, cost, from: NOWHERE };
            open.push((Reverse(cost + goal(field.at(node))), cost, Reverse(node as u32), Stage::Path));
        }
        while let Some((Reverse(total), cost, Reverse(node), stage)) = open.pop() {
            if total >= ceiling {
                return None;
            }
            let at = node as usize;
            match stage {
                Stage::Out => return Some(self.walk(at)),
                Stage::Exit => {
                    open.push((Reverse(total + self.order_price(pin, at)), cost, Reverse(node), Stage::Out));
                    continue;
                }
                Stage::Path => (),
            }
            let seen = self.seen[at];
            if cost > seen.cost {
                continue;
            }
            let own = field.owner(at) == net;
            if !own && field.is_exit(at) {
                open.push((Reverse(cost + self.beyond(pin, at)), cost, Reverse(node), Stage::Exit));
                continue;
            }
            let here = field.at(at);
            for (next, way) in field.neighbours(at) {
                let owner = field.owner(next);
                let legal = (owner == FREE || own && owner == net) && (way == FREE || own && way == net);
                if !legal || self.used[next] {
                    continue;
                }
                let there = field.at(next);
                let length = (i64::from(there.x - here.x).abs() + i64::from(there.y - here.y).abs()) / UNIT;
                let alone = if coupled && self.beside[next] != self.turn { length / 2 } else { 0 };
                let reached = cost + length + alone + self.bend_price(seen.from, here, there);
                let known = &mut self.seen[next];
                if known.turn != self.turn || reached < known.cost {
                    *known = Seen { turn: self.turn, cost: reached, from: node };
                    open.push((Reverse(reached + goal(there)), reached, Reverse(next as u32), Stage::Path));
                }
            }
        }
        None
    }

    fn walk(&self, end: usize) -> Path {
        let mut path = vec![end as u32];
        let mut from = self.seen[end].from;
        while from != NOWHERE {
            path.push(from);
            from = self.seen[from as usize].from;
        }
        path.reverse();
        path
    }

    fn route(&mut self, pin: usize, ceiling: i64) -> bool {
        let found = self.find(pin, ceiling);
        let routed = found.is_some();
        if let Some(path) = found {
            self.lay(pin, path);
        }
        routed
    }

    /// Gives each pin without a path the best one that is left, the outer pins first.
    pub(crate) fn greedy(&mut self) {
        let middle = self.problem.middle();
        let mut waiting: Vec<usize> = (0..self.paths.len()).filter(|&pin| self.paths[pin].is_none() && !self.starts[pin].is_empty()).collect();
        waiting.sort_by_key(|&pin| (Reverse(octile(self.problem.pins[pin].at, middle)), pin));
        for pin in waiting {
            self.route(pin, i64::MAX);
        }
    }

    fn price_of(&self, pin: usize) -> i64 {
        let (Some(path), Some(exit)) = (&self.paths[pin], self.exits[pin]) else { return 0 };
        let points: Vec<V2> = path.iter().map(|&node| self.field.at(node as usize)).collect();
        let length: i64 = points.windows(2).map(|pair| i64::from(pair[1].x - pair[0].x).abs() + i64::from(pair[1].y - pair[0].y).abs()).sum();
        let bends: i64 = path.windows(2).zip(&points[2.min(points.len())..]).zip(&points[1..]).map(|((pair, &there), &here)| self.bend_price(pair[0], here, there)).sum();
        self.dive_price(path[0] as usize) + length / UNIT + bends + self.beyond(pin, exit) + self.order_price(pin, exit)
    }

    /// Lifts the pins and lays them again in this order. Keeps the result only when the sum of their prices falls.
    fn trade(&mut self, pins: &[usize]) -> bool {
        let sum = |search: &Search| -> i64 { pins.iter().map(|&pin| search.price_of(pin)).sum() };
        let before = sum(self);
        let held: Vec<Option<Path>> = pins.iter().map(|&pin| self.paths[pin].clone()).collect();
        for &pin in pins {
            self.lift(pin);
        }
        if pins.iter().all(|&pin| self.route(pin, before)) && sum(self) < before {
            return true;
        }
        for &pin in pins {
            self.lift(pin);
        }
        for (&pin, path) in pins.iter().zip(held) {
            self.lay(pin, path.expect("a traded pin has a path"));
        }
        false
    }

    /// Gives each pin in turn the best path that the others leave free. No pin loses its path.
    pub(crate) fn improve(&mut self) {
        for _ in 0..PASSES {
            let mut better = false;
            for pin in 0..self.paths.len() {
                better |= self.paths[pin].is_some() && self.trade(&[pin]);
            }
            if !better {
                break;
            }
        }
    }

    /// Lays each two pins again whose ways cross outside.
    pub(crate) fn uncross(&mut self) -> bool {
        let mut better = false;
        for layer in 0..self.legs.len() {
            for (a, b) in self.crossing(layer) {
                let still = self.leg_of(a, layer).zip(self.leg_of(b, layer)).is_some_and(|(a, b)| self.ring.crosses(a, b));
                better |= still && (self.trade(&[a, b]) || self.trade(&[b, a]));
            }
        }
        better
    }

    fn leg_of(&self, pin: usize, layer: usize) -> Option<Leg> {
        self.legs[layer].iter().find(|&&(other, _)| other == pin).map(|&(_, leg)| leg)
    }

    fn crossing(&self, layer: usize) -> Vec<(usize, usize)> {
        let legs = &self.legs[layer];
        let pairs = legs.iter().enumerate().flat_map(|(index, a)| legs[index + 1..].iter().map(move |b| (a, b)));
        pairs.filter(|(a, b)| self.ring.crosses(a.1, b.1)).map(|(a, b)| (a.0, b.0)).collect()
    }

    pub(crate) fn crossings(&self) -> usize {
        (0..self.legs.len()).map(|layer| self.crossing(layer).len()).sum()
    }
}
