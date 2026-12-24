use crate::geom::V2;

use super::super::pcb_escape::cells::Cells;
use super::super::pcb_escape::lattice::Block;
use super::super::pcb_escape::outline::{Bounds, Outline};
use super::super::pcb_escape::problem::Wall;
use super::grid::{Grid, aside};
use super::style::Style;

const CELL: i32 = 1_000_000;

/// One piece of planned copper. No layer means a via, which is on all of them.
#[derive(Clone, Debug)]
pub(super) struct Piece {
    pub(super) layer: Option<usize>,
    pub(super) net: i32,
    pub(super) a: V2,
    pub(super) b: V2,
    pub(super) radius: i32,
    pub(super) gap: i32,
}

impl Piece {
    pub(super) fn outline(&self) -> Outline {
        Outline::Capsule { a: self.a, b: self.b, radius: self.radius }
    }
}

/// The board as pairs of one style see it.
pub(super) struct World {
    pub(super) grid: Grid,
    pub(super) style: Style,
    walls: Vec<Wall>,
    index: Cells,
    /// The layers on which the middle of the pair cannot be, one bit for each.
    shut: Vec<u32>,
    /// Where no single via can be.
    no_via: Vec<bool>,
    /// How many planned pieces of other pairs are too close, for each layer and then for vias.
    crowd: Vec<Vec<u8>>,
}

fn reach(grid: &Grid, far: i32) -> f64 {
    let half = f64::from(grid.step) * std::f64::consts::FRAC_1_SQRT_2;
    f64::from(far).hypot(half)
}

impl World {
    pub(super) fn new(grid: Grid, style: Style, walls: Vec<Wall>) -> World {
        let mut index = Cells::new(CELL);
        let mut shut = vec![0_u32; grid.cells()];
        let mut no_via = vec![false; grid.cells()];
        let layers = style.widths.len();
        for (item, wall) in walls.iter().enumerate() {
            let Block { outline, gap, .. } = &wall.block;
            index.put(outline.bounds().grown((*gap).max(style.rules.via_gap())), item as u32);
            for layer in (0..layers).filter(|layer| wall.layers >> layer & 1 == 1) {
                let far = reach(&grid, style.half(layer) + gap);
                grid.inside(outline.bounds().grown(far as i32 + grid.step)).filter(|&cell| outline.distance(grid.at(cell), grid.at(cell)) < far).for_each(|cell| shut[cell] |= 1 << layer);
            }
            if wall.vias {
                let far = f64::from(style.rules.via / 2 + gap - grid.step);
                grid.inside(outline.bounds().grown(far.max(0.0) as i32 + grid.step)).filter(|&cell| outline.distance(grid.at(cell), grid.at(cell)) < far).for_each(|cell| no_via[cell] = true);
            }
        }
        World { grid, crowd: vec![vec![0; grid.cells()]; layers + 1], style, walls, index, shut, no_via }
    }

    pub(super) fn layers(&self) -> usize {
        self.style.widths.len()
    }

    pub(super) fn is_open(&self, layer: usize, cell: usize) -> bool {
        self.shut[cell] >> layer & 1 == 0
    }

    pub(super) fn shut(&mut self, layer: usize, cell: usize) {
        self.shut[cell] |= 1 << layer;
    }

    pub(super) fn crowd(&self, layer: usize, cell: usize) -> u8 {
        self.crowd[layer][cell]
    }

    pub(super) fn via_crowd(&self, at: V2) -> u8 {
        self.grid.nearest(at).map_or(0, |cell| self.crowd[self.layers()][cell])
    }

    /// Whether copper of `net` from `a` to `b` keeps its distance from everything on the board that is not planned copper.
    pub(super) fn clear(&self, piece: &Piece) -> bool {
        let area = Bounds::of([piece.a, piece.b]).expect("two points").grown(piece.radius + piece.gap);
        self.index.near(area).map(|item| &self.walls[item as usize]).all(|wall| {
            let touches = piece.layer.map_or(wall.vias, |layer| wall.layers >> layer & 1 == 1);
            let ring = if piece.layer.is_none() && wall.layers != 0 && wall.block.gap > 0 { self.style.rules.via_gap() } else { 0 };
            !touches || wall.block.net == piece.net || wall.block.outline.distance(piece.a, piece.b) >= f64::from(piece.radius + wall.block.gap.max(ring))
        })
    }

    pub(super) fn holds_via(&self, at: V2, net: i32) -> bool {
        let free = self.grid.nearest(at).is_some_and(|cell| !self.no_via[cell]);
        free && self.clear(&Piece { layer: None, net, a: at, b: at, radius: self.style.rules.via / 2, gap: self.style.rules.via_gap() })
    }

    pub(super) fn may_dive(&self, low: (i32, i32), wide: i32) -> bool {
        let far = f64::from(self.style.via_pitch()) / 2.0;
        let free = |cell: usize, way: usize, far: f64| self.grid.nearest(aside(self.grid.at(cell), way, far)).is_some_and(|cell| !self.no_via[cell]);
        let mut cells = (low.1..low.1 + wide).flat_map(|y| (low.0..low.0 + wide).filter_map(move |x| self.grid.cell(x, y)));
        cells.any(|cell| (0..4).any(|way| free(cell, way, far) && free(cell, way, -far)))
    }

    /// Adds planned copper to the crowd, or takes it out.
    pub(super) fn crowd_with(&mut self, piece: &Piece, add: bool) {
        let outline = piece.outline();
        let grid = self.grid;
        let gap = piece.gap.max(self.style.clearance);
        let layers = self.layers();
        let mut stamp = |on: usize, far: i32| {
            let far = reach(&grid, far + gap);
            for cell in grid.inside(outline.bounds().grown(far as i32 + grid.step)) {
                if outline.distance(grid.at(cell), grid.at(cell)) < far {
                    let count = &mut self.crowd[on][cell];
                    *count = if add { count.saturating_add(1) } else { count.saturating_sub(1) };
                }
            }
        };
        for layer in (0..layers).filter(|&layer| piece.layer.is_none_or(|on| on == layer)) {
            stamp(layer, self.style.half(layer));
        }
        stamp(layers, self.style.rules.via / 2);
    }
}
