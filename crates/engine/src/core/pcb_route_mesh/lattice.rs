use crate::geom::V2;
use crate::geom::box2::Box2I;
use crate::pcb::layer::PcbLayerId;

use super::super::pcb_route_field::TILE;

pub(super) const SIDE: usize = TILE as usize;
pub(super) const DX: [i32; 8] = [1, 1, 0, -1, -1, -1, 0, 1];
pub(super) const DY: [i32; 8] = [0, 1, 1, 1, 0, -1, -1, -1];

pub(super) struct Lattice {
    pub(super) origin: V2,
    pub(super) pitch: i32,
    pub(super) nx: usize,
    pub(super) ny: usize,
    pub(super) flat: usize,
    pub(super) layers: Vec<PcbLayerId>,
}

impl Lattice {
    pub(super) fn over(area: &Box2I, pitch: i32, layers: Vec<PcbLayerId>) -> Lattice {
        let cells = |span: i64| ((span / i64::from(pitch)) as usize + 2).next_multiple_of(SIDE);
        let origin = V2::new(area.left() - pitch, area.top() - pitch);
        let (nx, ny) = (cells(i64::from(area.right()) - i64::from(origin.x)), cells(i64::from(area.bottom()) - i64::from(origin.y)));
        Lattice { origin, pitch, nx, ny, flat: nx * ny, layers }
    }

    pub(super) fn nodes(&self) -> usize {
        self.flat * self.layers.len()
    }

    pub(super) fn place(&self, x: i32, y: i32) -> V2 {
        V2::new(self.origin.x + x * self.pitch, self.origin.y + y * self.pitch)
    }

    pub(super) fn split(&self, node: u32) -> (usize, i32, i32) {
        let node = node as usize;
        let (layer, flat) = (node / self.flat, node % self.flat);
        (layer, (flat % self.nx) as i32, (flat / self.nx) as i32)
    }

    pub(super) fn at(&self, node: u32) -> V2 {
        let (_, x, y) = self.split(node);
        self.place(x, y)
    }

    pub(super) fn node(&self, layer: usize, x: i32, y: i32) -> u32 {
        (layer * self.flat + y as usize * self.nx + x as usize) as u32
    }

    pub(super) fn holds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as usize) < self.nx && (y as usize) < self.ny
    }

    pub(super) fn nearest(&self, at: V2) -> (i32, i32) {
        let round = |along: i32, from: i32, count: usize| (along - from + self.pitch / 2).div_euclid(self.pitch).clamp(0, count as i32 - 1);
        (round(at.x, self.origin.x, self.nx), round(at.y, self.origin.y, self.ny))
    }

    pub(super) fn layer_index(&self, layer: PcbLayerId) -> Option<usize> {
        self.layers.iter().position(|&other| other == layer)
    }
}
