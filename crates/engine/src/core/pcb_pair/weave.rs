use std::cmp::Reverse;

use rayon::prelude::*;

use crate::geom::V2;

use super::super::job::Job;
use super::super::pcb_escape::cells::Cells;
use super::super::pcb_escape::outline::Bounds;
use super::super::pcb_escape::problem::apart;
use super::even::even;
use super::far::{FINE, Far};
use super::gate::{Gate, Link, arrivals, direct, gates};
use super::grid::Window;
use super::seek::{BARRED, Field, Price, Route, Seeker, Shunned};
use super::seen::Scratch;
use super::stretch::stretch;
use super::trace::{Duo, Strand, trace};
use super::world::{Piece, World};

const ROUNDS: usize = 40;
const FIRST_PRICE: u64 = 1_500;
const HIGHEST_PRICE: u64 = 100_000;
const PAST: u16 = 400;
const GATE_TOLL: u64 = 6;
const SHORT: f64 = 2_500_000.0;
const CELL: i32 = 1_000_000;
const PATIENCE: usize = 6;
const REPAIRS: usize = 12;
/// Nodes to read before all searches for one link give up.
const EFFORT: usize = 1_500_000;
const PUSHES: [u64; 3] = [30_000, 10_000, 3_000];
const SHORTCUTS: [u64; 3] = [100, 400, 1_500];
const MOST_MOVED: usize = 6;
/// The share of the asked length at which nobody has to move aside.
const ENOUGH: f64 = 0.95;
/// How much straight track one part of skew needs for its bumps.
const PER_SKEW: f64 = 5.0;
const DETOURS: [f64; 3] = [1_500_000.0, 3_000_000.0, 6_000_000.0];
const BATCH: usize = 16;
const MARGIN: f64 = 8_000_000.0;

struct Gates {
    from: Vec<Gate>,
    to: Vec<Gate>,
    window: Window,
}

struct Laid {
    duo: Duo,
    pieces: Vec<Piece>,
}

pub(super) struct Weaver<'a> {
    worlds: &'a mut [World],
    links: &'a [Link],
    style_of: Vec<usize>,
    past: Vec<Vec<Vec<u16>>>,
    laid: Vec<Option<Laid>>,
    fixed: Vec<bool>,
    /// How much longer the rules count the first net of each link than its copper is.
    counted: Vec<f64>,
    gates: Vec<Gates>,
    index: Cells,
    scratch: Vec<Scratch>,
}

fn read_gates(world: &World, link: &Link) -> Gates {
    let to = arrivals(gates(world, link.nets, &link.ends[1]));
    let area = Bounds::of(link.ends.iter().flat_map(|end| end.at)).expect("four points").grown((MARGIN + link.length / 4.0) as i32);
    Gates { from: gates(world, link.nets, &link.ends[0]), window: Window::over(&world.grid, area, FINE), to }
}

impl<'a> Weaver<'a> {
    pub(super) fn new(worlds: &'a mut [World], links: &'a [Link], style_of: Vec<usize>) -> Weaver<'a> {
        let past = worlds.iter().map(|world| vec![vec![0; world.grid.cells()]; world.layers()]).collect();
        let gates = links.par_iter().zip(&style_of).map(|(link, &style)| read_gates(&worlds[style], link)).collect();
        Weaver { worlds, laid: links.iter().map(|_| None).collect(), fixed: vec![false; links.len()], counted: vec![0.0; links.len()], gates, links, style_of, past, index: Cells::new(CELL), scratch: (0..BATCH).map(|_| Scratch::default()).collect() }
    }

    fn take(&mut self, link: usize) -> Option<Laid> {
        let laid = self.laid[link].take()?;
        for piece in &laid.pieces {
            self.worlds.iter_mut().for_each(|world| world.crowd_with(piece, false));
            self.index.take(piece.outline().bounds().grown(piece.gap), link as u32);
        }
        Some(laid)
    }

    fn lay(&mut self, link: usize, duo: Duo) {
        let world = &self.worlds[self.style_of[link]];
        let pieces: Vec<Piece> = (0..2).flat_map(|side| duo.strands[side].pieces(world, self.links[link].nets[side])).collect();
        for piece in &pieces {
            self.worlds.iter_mut().for_each(|world| world.crowd_with(piece, true));
            self.index.put(piece.outline().bounds().grown(piece.gap), link as u32);
        }
        self.laid[link] = Some(Laid { duo, pieces });
    }

    fn tolls(&self, link: usize, gates: &[Gate], price: Price) -> Vec<u64> {
        let world = &self.worlds[self.style_of[link]];
        let clashes = |piece: &Piece| self.index.near(piece.outline().bounds()).any(|other| self.laid[other as usize].as_ref().is_some_and(|other| other.pieces.iter().any(|other| clash(piece, other))));
        let toll = |gate: &Gate| {
            let layer = usize::from(gate.spot.layer);
            let legs = gate.legs.iter().zip(self.links[link].nets);
            let pieces = legs.flat_map(|(leg, net)| leg.windows(2).map(move |pair| Piece { layer: Some(layer), net, a: pair[0], b: pair[1], radius: world.style.widths[layer] / 2, gap: world.style.clearance }));
            price.of(pieces.filter(clashes).count() as u64 * GATE_TOLL).unwrap_or(BARRED)
        };
        gates.iter().map(toll).collect()
    }

    fn short(&self, link: usize) -> Option<Duo> {
        let Link { nets, ends, length } = &self.links[link];
        let (layer, lines) = (*length < SHORT).then(|| direct(&self.worlds[self.style_of[link]], *nets, ends)).flatten()?;
        Some(Duo { strands: lines.map(|line| Strand { lines: vec![(layer, line)] }), coupled: 0.0, loose: [false; 2], uneven: [0.0; 2], route: None })
    }

    fn route(&self, link: usize, (price, loose): (Price, bool), around: Option<Shunned>, scratch: &mut Scratch) -> Option<Duo> {
        if let Some(duo) = self.short(link) {
            return Some(duo);
        }
        let style = self.style_of[link];
        let (world, nets) = (&self.worlds[style], self.links[link].nets);
        let Gates { from, to, window } = &self.gates[link];
        let mut tolls = [self.tolls(link, from, price), self.tolls(link, to, price)];
        if !loose {
            for (tolls, gates) in tolls.iter_mut().zip([from, to]) {
                tolls.iter_mut().zip(gates).filter(|(_, gate)| gate.is_loose()).for_each(|(toll, _)| *toll = BARRED);
            }
        }
        let field = Field { world, past: &self.past[style], price };
        let far = Far::to(&field, *window, from, to, &tolls);
        let mut avoid: Vec<Shunned> = around.into_iter().collect();
        let mut effort = if loose { EFFORT } else { EFFORT / 6 };
        for repair in 0..REPAIRS {
            let mut seeker = Seeker::new(field, nets, (*window, &avoid), scratch);
            let route = seeker.find(from, to, &tolls, &far, &mut effort)?;
            let ends = (&from[route.from], &to[route.to]);
            let duo = trace(world, route.clone(), ends.0, ends.1);
            let Some((layer, at)) = fault(world, &duo, nets) else { return Some(duo) };
            match nearest(world, &route, at) {
                0 => tolls[0][route.from] = BARRED,
                last if last + 1 == route.spots.len() => tolls[1][route.to] = BARRED,
                _ => avoid.push(Shunned { layer, at, radius: f64::from(world.style.pitch(0)) * (repair + 1) as f64 }),
            }
        }
        None
    }

    fn rivals(&self, link: usize) -> Vec<usize> {
        let Some(laid) = &self.laid[link] else { return Vec::new() };
        let mut found = Vec::new();
        for piece in &laid.pieces {
            for other in self.index.near(piece.outline().bounds()).map(|other| other as usize).filter(|&other| other != link) {
                if !found.contains(&other) && self.laid[other].as_ref().is_some_and(|other| other.pieces.iter().any(|other| clash(piece, other))) {
                    found.push(other);
                }
            }
        }
        found
    }

    fn remember(&mut self, link: usize) {
        let Some(laid) = &self.laid[link] else { return };
        let style = self.style_of[link];
        let world = &self.worlds[style];
        for piece in &laid.pieces {
            let Some(layer) = piece.layer else { continue };
            for cell in world.grid.inside(piece.outline().bounds()).filter(|&cell| world.crowd(layer, cell) > 1) {
                let past = &mut self.past[style][layer][cell];
                *past = past.saturating_add(PAST);
            }
        }
    }

    fn redo(&mut self, batch: &[usize], price: Price) {
        for &link in batch {
            self.take(link);
        }
        let mut scratch = std::mem::take(&mut self.scratch);
        let found: Vec<Option<Duo>> = batch.par_iter().zip(&mut scratch).map(|(&link, scratch)| self.route(link, (price, true), None, scratch)).collect();
        self.scratch = scratch;
        for (&link, duo) in batch.iter().zip(found) {
            if let Some(duo) = duo {
                self.lay(link, duo);
            }
        }
    }

    fn batch(&self, waiting: &mut Vec<usize>) -> Vec<usize> {
        let mut batch = Vec::new();
        let mut rivals = Vec::new();
        waiting.retain(|&link| {
            let taken = batch.len() < BATCH && !rivals.contains(&link);
            if taken {
                rivals.extend(self.rivals(link));
                batch.push(link);
            }
            !taken
        });
        batch
    }

    fn clashing(&self) -> Vec<usize> {
        (0..self.links.len()).filter(|&link| !self.rivals(link).is_empty()).collect()
    }

    pub(super) fn weave(&mut self, job: &Job) {
        let mut waiting: Vec<usize> = (0..self.links.len()).collect();
        let mut price = FIRST_PRICE;
        let (mut least, mut since) = (usize::MAX, 0);
        for round in 0..ROUNDS {
            waiting.sort_by_key(|&link| (self.links[link].length as i64, link));
            while !waiting.is_empty() && !job.cancelled() {
                let mut batch = self.batch(&mut waiting);
                batch.retain(|&link| round == 0 || !self.rivals(link).is_empty());
                self.redo(&batch, Price::Shared(price));
            }
            waiting = self.clashing();
            since = if waiting.len() < least { 0 } else { since + 1 };
            least = least.min(waiting.len());
            if waiting.is_empty() || since == PATIENCE {
                break;
            }
            waiting.iter().for_each(|&link| self.remember(link));
            price = (price * 3 / 2).min(HIGHEST_PRICE);
        }
        self.settle();
        self.gather();
    }

    fn settle(&mut self) {
        while let Some((_, worst)) = (0..self.links.len()).map(|link| (self.rivals(link).len(), Reverse(link))).max().filter(|&(count, _)| count > 0) {
            self.take(worst.0);
        }
        for link in (0..self.links.len()).filter(|&link| self.laid[link].is_none()).collect::<Vec<_>>() {
            self.redo(&[link], Price::Wall);
            if self.laid[link].is_none() || !self.rivals(link).is_empty() {
                self.take(link);
                self.push_in(link);
            }
        }
    }

    /// Brings the pairs that stop short of their pads up to them, where the finished board has room.
    fn gather(&mut self) {
        let short: Vec<usize> = (0..self.links.len()).filter(|&link| self.laid[link].as_ref().is_some_and(|laid| laid.duo.loose != [false; 2])).collect();
        for link in short {
            let Some(before) = self.take(link) else { continue };
            let mut scratch = std::mem::take(&mut self.scratch[0]);
            let found = self.route(link, (Price::Wall, false), None, &mut scratch);
            self.scratch[0] = scratch;
            let better = found.is_some();
            self.lay(link, found.unwrap_or_else(|| before.duo.clone()));
            if better && !self.rivals(link).is_empty() {
                self.take(link);
                self.lay(link, before.duo);
            }
        }
    }

    /// Lays a link across others when each of them then finds another way.
    fn push_in(&mut self, link: usize) {
        for price in PUSHES {
            self.redo(&[link], Price::Shared(price));
            if self.laid[link].is_none() || self.make_way(link) {
                return;
            }
            self.take(link);
        }
    }

    /// Finds another way for each pair that a laid link crosses. All stay where they are when one of them finds none.
    fn make_way(&mut self, link: usize) -> bool {
        let moved = self.rivals(link);
        if moved.len() > MOST_MOVED || moved.iter().any(|&other| self.fixed[other]) {
            return false;
        }
        let before: Vec<Laid> = moved.iter().filter_map(|&other| self.take(other)).collect();
        for &other in &moved {
            self.redo(&[other], Price::Wall);
        }
        let made = moved.iter().chain([&link]).all(|&other| self.laid[other].is_some() && self.rivals(other).is_empty());
        if !made {
            moved.iter().for_each(|&other| drop(self.take(other)));
            moved.iter().zip(before).for_each(|(&other, laid)| self.lay(other, laid.duo));
        }
        made
    }

    /// Makes a pair longer by up to `missing` nanometres with bumps that both tracks take side by side, and moves others aside for them.
    pub(super) fn stretch(&mut self, link: usize, missing: f64) {
        let Some(before) = self.take(link) else { return };
        let was = before.duo.strands[0].length();
        let mut best = before.duo;
        for around in self.detours(&best) {
            let Some(base) = (if around.is_some() { self.elsewhere(link, around) } else { Some(best.clone()) }) else { continue };
            let asked = missing - (base.strands[0].length() - was);
            for price in [Price::Wall, Price::Shared(0)] {
                let Some(duo) = self.longer(link, &base, asked, price).filter(|duo| duo.strands[0].length() > best.strands[0].length()) else { continue };
                self.lay(link, duo.clone());
                if self.make_way(link) {
                    best = duo;
                }
                self.take(link);
                if best.strands[0].length() - was >= missing * ENOUGH {
                    self.lay(link, best);
                    self.fixed[link] = true;
                    return;
                }
            }
        }
        self.lay(link, best);
        self.fixed[link] = true;
    }

    /// Lets every pair move aside again.
    pub(super) fn free(&mut self) {
        self.fixed.fill(false);
    }

    /// Looks for a shorter way through others that then find another one.
    pub(super) fn shorten(&mut self, link: usize) {
        let Some(before) = self.take(link) else { return };
        for price in SHORTCUTS {
            self.redo(&[link], Price::Shared(price));
            let shorter = self.laid[link].as_ref().is_some_and(|laid| laid.duo.strands[0].length() < before.duo.strands[0].length());
            if shorter && self.make_way(link) {
                return;
            }
            self.take(link);
        }
        self.lay(link, before.duo);
    }

    /// Places that a pair can keep out of to come through other parts of the board.
    fn detours(&self, duo: &Duo) -> Vec<Option<Shunned>> {
        let middle = duo.strands[0].lines.iter().max_by_key(|(_, line)| line.windows(2).map(|pair| apart(pair[0], pair[1])).sum::<f64>() as i64).map(|(layer, line)| (*layer, line[line.len() / 2]));
        let around = middle.into_iter().flat_map(|(layer, at)| DETOURS.map(|radius| [Some(layer), None].map(|layer| Some(Shunned { layer, at, radius }))));
        [None].into_iter().chain(around.flatten()).collect()
    }

    fn elsewhere(&mut self, link: usize, around: Option<Shunned>) -> Option<Duo> {
        let mut scratch = std::mem::take(&mut self.scratch[0]);
        let found = self.route(link, (Price::Wall, true), around, &mut scratch);
        self.scratch[0] = scratch;
        found
    }

    fn longer(&self, link: usize, duo: &Duo, missing: f64, price: Price) -> Option<Duo> {
        let style = self.style_of[link];
        let world = &self.worlds[style];
        let field = Field { world, past: &self.past[style], price };
        let Gates { from, to, .. } = &self.gates[link];
        let route = duo.route.as_ref()?;
        let leads = self.leads(link);
        let skew = (duo.strands[0].length() + leads[0] - duo.strands[1].length() - leads[1]).abs();
        let mut avoid = Vec::new();
        (0..REPAIRS).find_map(|_| {
            let duo = stretch(&field, &route.spots, (missing, skew * PER_SKEW), &avoid).map(|spots| trace(world, Route { spots, ..*route }, &from[route.from], &to[route.to]))?;
            let Some((layer, at)) = fault(world, &duo, self.links[link].nets) else { return Some(duo) };
            avoid.push(Shunned { layer, at, radius: 2.0 * f64::from(world.style.pitch(0)) });
            None
        })
    }

    /// The length of the copper that leads from the pads of each net to the pair.
    pub(super) fn leads(&self, link: usize) -> [f64; 2] {
        let [p, n]: [f64; 2] = [0, 1].map(|side| self.links[link].ends.iter().map(|end| end.lead[side]).sum());
        [p + self.counted[link], n]
    }

    /// Takes the skew of a link as a rule measures it.
    pub(super) fn count(&mut self, link: usize, skew: f64) {
        let Some(Laid { duo, .. }) = &self.laid[link] else { return };
        let [p, n] = self.leads(link);
        self.counted[link] += skew - (duo.strands[0].length() + p - duo.strands[1].length() - n);
    }

    /// Makes both tracks of each pair equally long.
    pub(super) fn even(&mut self) {
        for link in 0..self.links.len() {
            let Some(Laid { mut duo, .. }) = self.take(link) else { continue };
            let world = &self.worlds[self.style_of[link]];
            let taken = |piece: &Piece| self.index.near(piece.outline().bounds()).any(|other| self.laid[other as usize].as_ref().is_some_and(|other| other.pieces.iter().any(|other| clash(piece, other))));
            even(world, &mut duo, (self.links[link].nets, self.leads(link)), |piece| world.clear(piece) && !taken(piece));
            self.lay(link, duo);
        }
    }

    pub(super) fn duo(&self, link: usize) -> Option<&Duo> {
        self.laid[link].as_ref().map(|laid| &laid.duo)
    }
}

fn fault(world: &World, duo: &Duo, nets: [i32; 2]) -> Option<(Option<usize>, V2)> {
    let [p, n] = [0, 1].map(|side| duo.strands[side].pieces(world, nets[side]));
    let middle = |a: V2, b: V2| V2::new(a.x + (b.x - a.x) / 2, a.y + (b.y - a.y) / 2);
    let walled = p.iter().chain(&n).find(|piece| !world.clear(piece)).map(|piece| (piece.layer, middle(piece.a, piece.b)));
    let knots = p.iter().flat_map(|piece| n.iter().filter(move |other| tangled(world, piece, other)).map(move |other| (piece.layer.or(other.layer), meeting(piece, other))));
    walled.or_else(|| knots.last())
}

/// The point of the shorter piece that is closest to the longer one.
fn meeting(one: &Piece, other: &Piece) -> V2 {
    let (short, long) = if apart(one.a, one.b) < apart(other.a, other.b) { (one, other) } else { (other, one) };
    let along = |step: i32| V2::new(short.a.x + (short.b.x - short.a.x) / 8 * step, short.a.y + (short.b.y - short.a.y) / 8 * step);
    (0..=8).map(along).min_by_key(|&at| long.outline().distance(at, at) as i64).unwrap_or(short.a)
}

fn nearest(world: &World, route: &Route, at: V2) -> usize {
    (0..route.spots.len()).min_by_key(|&spot| (apart(world.grid.at(route.spots[spot].cell as usize), at) as i64, spot)).unwrap_or(0)
}

fn tangled(world: &World, one: &Piece, other: &Piece) -> bool {
    let gap = one.layer.map_or(world.style.clearance, |layer| world.style.gaps[layer]).min(world.style.clearance);
    clash(&Piece { gap, ..one.clone() }, &Piece { gap, ..other.clone() })
}

fn clash(one: &Piece, other: &Piece) -> bool {
    let meet = one.layer.is_none() || other.layer.is_none() || one.layer == other.layer;
    let far = other.radius + one.gap.max(other.gap);
    let reach = far + one.radius;
    let beyond = |a: i32, b: i32, c: i32, d: i32| a.max(b) + reach < c.min(d) || c.max(d) + reach < a.min(b);
    if !meet || one.net == other.net || beyond(one.a.x, one.b.x, other.a.x, other.b.x) || beyond(one.a.y, one.b.y, other.a.y, other.b.y) {
        return false;
    }
    one.outline().distance(other.a, other.b) < f64::from(far) - 2.0
}
