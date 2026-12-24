use crate::geom::V2;

use super::super::pcb_escape::outline::Bounds;

/// The eight ways to go, each 45 degrees from the one before.
pub(super) const WAYS: [(i32, i32); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];

/// Where the middle of a pair can be: the points of a square grid on each layer.
#[derive(Clone, Copy, Debug)]
pub(super) struct Grid {
    pub(super) low: V2,
    pub(super) step: i32,
    pub(super) nx: i32,
    pub(super) ny: i32,
}

impl Grid {
    pub(super) fn over(area: Bounds, step: i32) -> Grid {
        Grid { low: area.low, step, nx: (area.high.x - area.low.x) / step + 1, ny: (area.high.y - area.low.y) / step + 1 }
    }

    pub(super) fn cells(&self) -> usize {
        self.nx as usize * self.ny as usize
    }

    pub(super) fn cell(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && x < self.nx && y < self.ny).then(|| y as usize * self.nx as usize + x as usize)
    }

    pub(super) fn split(&self, cell: usize) -> (i32, i32) {
        ((cell % self.nx as usize) as i32, (cell / self.nx as usize) as i32)
    }

    pub(super) fn at(&self, cell: usize) -> V2 {
        let (x, y) = self.split(cell);
        V2::new(self.low.x + x * self.step, self.low.y + y * self.step)
    }

    pub(super) fn nearest(&self, at: V2) -> Option<usize> {
        let line = |value: i32, low: i32| (value - low + self.step / 2).div_euclid(self.step);
        self.cell(line(at.x, self.low.x), line(at.y, self.low.y))
    }

    pub(super) fn ahead(&self, cell: usize, way: usize, steps: i32) -> Option<usize> {
        let (x, y) = self.split(cell);
        self.cell(x + steps * WAYS[way].0, y + steps * WAYS[way].1)
    }

    /// The points inside an area.
    pub(super) fn inside(&self, area: Bounds) -> impl Iterator<Item = usize> + use<> {
        let grid = *self;
        let first = |value: i32, low: i32| ((value - low).div_euclid(grid.step)).max(0);
        let (x0, y0) = (first(area.low.x, grid.low.x), first(area.low.y, grid.low.y));
        let (x1, y1) = ((area.high.x - grid.low.x).div_euclid(grid.step).min(grid.nx - 1), (area.high.y - grid.low.y).div_euclid(grid.step).min(grid.ny - 1));
        (y0..=y1).flat_map(move |y| (x0..=x1).map(move |x| y as usize * grid.nx as usize + x as usize))
    }
}

/// The point `far` to the left of a way, seen along it.
pub(super) fn aside(at: V2, way: usize, far: f64) -> V2 {
    let (dx, dy) = WAYS[way];
    let length = f64::from(dx * dx + dy * dy).sqrt();
    let shift = |part: i32| (far * f64::from(part) / length).round() as i32;
    V2::new(at.x + shift(-dy), at.y + shift(dx))
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Window {
    pub(super) low: (i32, i32),
    pub(super) nx: i32,
    pub(super) ny: i32,
}

impl Window {
    pub(super) fn over(grid: &Grid, area: Bounds, whole: i32) -> Window {
        let line = |value: i32, low: i32, count: i32| ((value - low).div_euclid(grid.step)).clamp(0, count - 1);
        let low = (line(area.low.x, grid.low.x, grid.nx) / whole * whole, line(area.low.y, grid.low.y, grid.ny) / whole * whole);
        let high = (line(area.high.x, grid.low.x, grid.nx), line(area.high.y, grid.low.y, grid.ny));
        Window { low, nx: high.0 - low.0 + 1, ny: high.1 - low.1 + 1 }
    }

    pub(super) fn cells(&self) -> usize {
        self.nx as usize * self.ny as usize
    }

    pub(super) fn cell(&self, grid: &Grid, cell: usize) -> Option<(i32, i32)> {
        let (x, y) = grid.split(cell);
        let (x, y) = (x - self.low.0, y - self.low.1);
        (x >= 0 && y >= 0 && x < self.nx && y < self.ny).then_some((x, y))
    }
}
