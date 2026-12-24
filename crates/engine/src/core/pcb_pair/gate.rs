use crate::geom::V2;

use super::super::pcb_escape::copper::one_bend;
use super::super::pcb_escape::outline::{Bounds, segment_to_segment};
use super::super::pcb_escape::problem::apart;
use super::grid::{WAYS, aside};
use super::world::{Piece, World};

/// The most ways between one end of a pair and the coupled part that a search is offered.
const GATES: usize = 160;
const PER_CELL: usize = 3;
const REACH: i32 = 1_500_000;
/// What a nanometre of uncoupled track costs, in hundredths of a coupled one.
const ALONE: f64 = 1.6;
const UNEVEN: f64 = 2.0;

/// The two points where a pair starts or ends, and the layers it can use there.
#[derive(Clone, Debug)]
pub(super) struct End {
    pub(super) at: [V2; 2],
    pub(super) layers: u32,
}

/// Where the middle of the pair is, on which layer, which way it goes, and whether its first net is on the left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct Spot {
    pub(super) cell: u32,
    pub(super) layer: u8,
    pub(super) way: u8,
    pub(super) left: bool,
}

impl Spot {
    /// The points of the two nets beside the middle.
    pub(super) fn sides(&self, world: &World, pitch: i32) -> [V2; 2] {
        let middle = world.grid.at(self.cell as usize);
        let far = f64::from(pitch) / 2.0;
        let sign = if self.left { 1.0 } else { -1.0 };
        [aside(middle, self.way.into(), sign * far), aside(middle, self.way.into(), -sign * far)]
    }
}

/// A way for both nets from an end to a spot. The legs run away from the end.
#[derive(Clone, Debug)]
pub(super) struct Gate {
    pub(super) spot: Spot,
    pub(super) cost: f64,
    pub(super) legs: [Vec<V2>; 2],
}

fn length(line: &[V2]) -> f64 {
    line.windows(2).map(|pair| apart(pair[0], pair[1])).sum()
}

/// Whether a leg runs into the pair without a turn sharper than 45 degrees.
fn joins(leg: &[V2], way: usize) -> bool {
    let [.., a, b] = leg else { return true };
    let (dx, dy) = (f64::from(b.x - a.x), f64::from(b.y - a.y));
    let (wx, wy) = (f64::from(WAYS[way].0), f64::from(WAYS[way].1));
    (dx * wx + dy * wy) / (dx.hypot(dy) * wx.hypot(wy)) > 0.7
}

fn gap_between(one: &[V2], other: &[V2]) -> f64 {
    one.windows(2).flat_map(|a| other.windows(2).map(move |b| segment_to_segment(a[0], a[1], b[0], b[1]))).fold(f64::INFINITY, f64::min)
}

struct Maker<'a> {
    world: &'a World,
    nets: [i32; 2],
    end: &'a End,
}

impl Maker<'_> {
    fn piece(&self, layer: usize, side: usize, a: V2, b: V2) -> Piece {
        Piece { layer: Some(layer), net: self.nets[side], a, b, radius: self.world.style.widths[layer] / 2, gap: self.world.style.clearance }
    }

    fn legs(&self, spot: Spot) -> Option<Gate> {
        let layer = usize::from(spot.layer);
        let ends = spot.sides(self.world, self.world.style.pitch(layer));
        let mut choices = [Vec::new(), Vec::new()];
        for side in 0..2 {
            let found = one_bend(self.end.at[side], ends[side]);
            choices[side] = found.into_iter().filter(|leg| leg.len() > 1 && joins(leg, spot.way.into())).filter(|leg| leg.windows(2).all(|pair| self.world.clear(&self.piece(layer, side, pair[0], pair[1])))).collect();
        }
        let least = f64::from(self.world.style.pitch(layer)) - 2.0;
        let [first, second] = &choices;
        let mut best: Option<Gate> = None;
        for (a, b) in first.iter().flat_map(|a| second.iter().map(move |b| (a, b))).filter(|(a, b)| gap_between(a, b) >= least) {
            let (p, n) = (length(a), length(b));
            let cost = ALONE * (p + n) / 2.0 + UNEVEN * (p - n).abs();
            if best.as_ref().is_none_or(|best| cost < best.cost) {
                best = Some(Gate { spot, cost, legs: [a.clone(), b.clone()] });
            }
        }
        best
    }
}

pub(super) fn direct(world: &World, nets: [i32; 2], ends: &[End; 2]) -> Option<(usize, [Vec<V2>; 2])> {
    let shared = ends[0].layers & ends[1].layers;
    let maker = Maker { world, nets, end: &ends[0] };
    let clear = |layer: usize, side: usize, line: &[V2]| line.windows(2).all(|pair| world.clear(&maker.piece(layer, side, pair[0], pair[1])));
    (0..world.layers()).filter(|layer| shared >> layer & 1 == 1).find_map(|layer| {
        let [p, n] = [0, 1].map(|side| one_bend(ends[0].at[side], ends[1].at[side]).into_iter().filter(|line| clear(layer, side, line)).collect::<Vec<_>>());
        let least = f64::from(world.style.pitch(layer)) - 2.0;
        p.iter().flat_map(|a| n.iter().map(move |b| (a, b))).find(|(a, b)| gap_between(a, b) >= least).map(|(a, b)| (layer, [a.clone(), b.clone()]))
    })
}

/// The cheapest ways to gather the two nets of an end into a coupled pair. With `leaving` false the pair runs towards the end.
pub(super) fn gates(world: &World, nets: [i32; 2], end: &End) -> Vec<Gate> {
    let [p, n] = end.at;
    let middle = V2::new(p.x + (n.x - p.x) / 2, p.y + (n.y - p.y) / 2);
    let maker = Maker { world, nets, end };
    let reach = REACH + apart(p, n) as i32;
    let mut cells: Vec<usize> = world.grid.inside(Bounds::of([middle]).expect("one point").grown(reach)).collect();
    let far = |cell: usize| apart(world.grid.at(cell), middle);
    cells.sort_by(|&a, &b| far(a).total_cmp(&far(b)).then(a.cmp(&b)));
    let mut found = Vec::new();
    for layer in (0..world.layers()).filter(|layer| end.layers >> layer & 1 == 1) {
        let mut held = 0;
        for &cell in cells.iter().filter(|&&cell| world.is_open(layer, cell)) {
            if held >= GATES {
                break;
            }
            let spots = (0..WAYS.len()).flat_map(|way| [true, false].map(|left| Spot { cell: cell as u32, layer: layer as u8, way: way as u8, left }));
            let mut here: Vec<Gate> = spots.filter_map(|spot| maker.legs(spot)).collect();
            here.sort_by(|a, b| a.cost.total_cmp(&b.cost).then(a.spot.cmp(&b.spot)));
            here.truncate(PER_CELL);
            held += here.len();
            found.extend(here);
        }
    }
    found
}

/// The same gates as places where a pair arrives.
pub(super) fn arrivals(gates: Vec<Gate>) -> Vec<Gate> {
    let turned = |spot: Spot| Spot { way: (spot.way + 4) % 8, left: !spot.left, ..spot };
    gates.into_iter().map(|gate| Gate { spot: turned(gate.spot), ..gate }).collect()
}
