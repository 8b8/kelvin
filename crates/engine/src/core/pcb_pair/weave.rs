use std::cmp::Reverse;

use super::super::job::Job;
use super::super::pcb_escape::cells::Cells;
use super::ends::Link;
use super::far::Far;
use super::gate::{Gate, arrivals, direct, gates};
use super::seek::{Price, Scratch, Seeker, dive_price};
use super::trace::{Duo, Strand, trace};
use super::world::{Piece, World};

const ROUNDS: usize = 14;
const FIRST_PRICE: u64 = 1_500;
const PAST: u16 = 400;
const GATE_TOLL: u64 = 6;
const SHORT: f64 = 2_500_000.0;
const CELL: i32 = 1_000_000;
const REPAIRS: usize = 12;

struct Gates {
    from: Vec<Gate>,
    to: Vec<Gate>,
    far: Far,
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
    gates: Vec<Option<Gates>>,
    scratch: Scratch,
    index: Cells,
}

impl<'a> Weaver<'a> {
    pub(super) fn new(worlds: &'a mut [World], links: &'a [Link], style_of: Vec<usize>) -> Weaver<'a> {
        let past = worlds.iter().map(|world| vec![vec![0; world.grid.cells()]; world.layers()]).collect();
        Weaver { worlds, laid: links.iter().map(|_| None).collect(), gates: links.iter().map(|_| None).collect(), scratch: Scratch::default(), links, style_of, past, index: Cells::new(CELL) }
    }

    fn lift(&mut self, link: usize) {
        for piece in self.laid[link].take().into_iter().flat_map(|laid| laid.pieces) {
            self.worlds.iter_mut().for_each(|world| world.crowd_with(&piece, false));
            self.index.take(piece.outline().bounds().grown(piece.gap), link as u32);
        }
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

    fn tolls(&self, link: usize, gates: &[Gate], price: u64) -> Vec<u64> {
        let world = &self.worlds[self.style_of[link]];
        let clashes = |piece: &Piece| self.index.near(piece.outline().bounds()).any(|other| self.laid[other as usize].as_ref().is_some_and(|other| other.pieces.iter().any(|other| clash(piece, other))));
        let toll = |gate: &Gate| {
            let layer = usize::from(gate.spot.layer);
            let legs = gate.legs.iter().zip(self.links[link].nets);
            let pieces = legs.flat_map(|(leg, net)| leg.windows(2).map(move |pair| Piece { layer: Some(layer), net, a: pair[0], b: pair[1], radius: world.style.widths[layer] / 2, gap: world.style.clearance }));
            pieces.filter(clashes).count() as u64 * price * GATE_TOLL
        };
        gates.iter().map(toll).collect()
    }

    fn short(&mut self, link: usize) -> bool {
        let Link { nets, ends, length } = &self.links[link];
        let world = &self.worlds[self.style_of[link]];
        let Some((layer, lines)) = (*length < SHORT).then(|| direct(world, *nets, ends)).flatten() else { return false };
        self.lay(link, Duo { strands: lines.map(|line| Strand { lines: vec![(layer, line)] }), coupled: 0.0 });
        true
    }

    fn route(&mut self, link: usize, price: u64) -> bool {
        if self.short(link) {
            return true;
        }
        let style = self.style_of[link];
        let Link { nets, ends, .. } = &self.links[link];
        if self.gates[link].is_none() {
            let world = &self.worlds[style];
            let to = arrivals(gates(world, *nets, &ends[1]));
            self.gates[link] = Some(Gates { from: gates(world, *nets, &ends[0]), far: Far::to(world, &to, dive_price(world)), to });
        }
        let Some(Gates { from, to, far }) = self.gates[link].take() else { return false };
        let tolls = [self.tolls(link, &from, price), self.tolls(link, &to, price)];
        let routed = self.search(link, price, (&from, &to, &tolls, &far));
        self.gates[link] = Some(Gates { from, to, far });
        routed
    }

    fn search(&mut self, link: usize, price: u64, (from, to, tolls, far): (&[Gate], &[Gate], &[Vec<u64>; 2], &Far)) -> bool {
        let style = self.style_of[link];
        let nets = &self.links[link].nets;
        for _ in 0..REPAIRS {
            let world = &self.worlds[style];
            let Some(route) = Seeker::new(world, &self.past[style], Price { shared: price }, *nets, &mut self.scratch).find(from, to, tolls, far) else { return false };
            let duo = trace(world, &route, &from[route.from], &to[route.to]);
            let bad = (0..2).flat_map(|side| duo.strands[side].pieces(world, nets[side])).find(|piece| !world.clear(piece));
            let Some(bad) = bad else {
                self.lay(link, duo);
                return true;
            };
            let near = route.spots.iter().min_by_key(|spot| {
                let at = world.grid.at(spot.cell as usize);
                (piece_far(&bad, at) as i64, spot.cell)
            });
            let Some(&near) = near else { return false };
            self.worlds[style].shut(near.layer.into(), near.cell as usize);
        }
        false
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

    pub(super) fn weave(&mut self, job: &Job) {
        let mut order: Vec<usize> = (0..self.links.len()).collect();
        order.sort_by_key(|&link| (self.links[link].length as i64, link));
        let clock = std::time::Instant::now();
        let mut price = FIRST_PRICE;
        for round in 0..ROUNDS {
            let mut quiet = true;
            for &link in &order {
                if job.cancelled() {
                    break;
                }
                if round > 0 && self.rivals(link).is_empty() {
                    continue;
                }
                quiet = false;
                let riv: Vec<_> = self.rivals(link).iter().map(|&r| self.links[r].nets[0]).collect();
                self.lift(link);
                let c = std::time::Instant::now();
                let ok = self.route(link, price);
                if c.elapsed().as_millis() > 300 || round > 5 || !ok { eprintln!("DBG   link {link} net {} at {:?}->{:?} len {:.1} ok {ok} {:?} seen {} gates {:?} rivals {riv:?}", self.links[link].nets[0], self.links[link].ends[0].at[0], self.links[link].ends[1].at[0], self.links[link].length / 1e6, c.elapsed(), self.scratch.count(), self.gates[link].as_ref().map(|g| (g.from.len(), g.to.len()))); }
            }
            eprintln!("DBG round {round} open {} clash {} {:?}", self.laid.iter().filter(|laid| laid.is_none()).count(), (0..self.links.len()).filter(|&link| !self.rivals(link).is_empty()).count(), clock.elapsed());
            if quiet {
                break;
            }
            (0..self.links.len()).filter(|&link| !self.rivals(link).is_empty()).collect::<Vec<_>>().into_iter().for_each(|link| self.remember(link));
            price = price * 3 / 2;
        }
        self.settle();
    }

    fn settle(&mut self) {
        while let Some((_, worst)) = (0..self.links.len()).map(|link| (self.rivals(link).len(), Reverse(link))).max().filter(|&(count, _)| count > 0) {
            self.lift(worst.0);
        }
    }

    pub(super) fn duo(&self, link: usize) -> Option<&Duo> {
        self.laid[link].as_ref().map(|laid| &laid.duo)
    }
}

fn piece_far(piece: &Piece, at: crate::geom::V2) -> f64 {
    piece.outline().distance(at, at)
}

fn clash(one: &Piece, other: &Piece) -> bool {
    let meet = one.layer.is_none() || other.layer.is_none() || one.layer == other.layer;
    meet && one.net != other.net && one.outline().distance(other.a, other.b) < f64::from(other.radius + one.gap.max(other.gap)) - 2.0
}
