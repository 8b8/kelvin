use crate::geom::box2::Box2I;
use crate::geom::V2;

use super::super::maze::{Grid, Search, FREE, TAKEN};
use super::super::pns_item::ItemRef;
use super::super::pns_node::World;
use super::RibbonPlacer;

const MARGIN: i32 = 4_000_000;
const CELLS_PER_GAP: i32 = 5;

pub(super) struct Loom {
    pub(super) grid: Grid,
    pub(super) sheet: Vec<u8>,
    pub(super) search: Search,
    pub(super) back: i32,
    rooms: Vec<u16>,
    doors: Vec<Vec<u16>>,
}

pub(super) fn owner(strand: usize) -> u8 {
    strand as u8 + TAKEN + 1
}

impl Loom {
    pub(super) fn holds(&self, p: V2) -> bool {
        self.grid.area().inflated_by(-MARGIN / 2).contains(p)
    }

    pub(super) fn leads_to(&self, strand: usize, at: V2) -> bool {
        self.grid.cell(at).is_some_and(|cell| self.sheet[cell] == owner(strand) || self.sheet[cell] == FREE && self.doors[strand].contains(&self.rooms[cell]))
    }
}

impl RibbonPlacer {
    fn pitch(&self, world: &World<'_>) -> i32 {
        (0..self.strands.len()).map(|strand| self.gap(world, strand, strand)).max().unwrap_or(0) / CELLS_PER_GAP + 1
    }

    pub(super) fn loom(&self, world: &World<'_>, to: V2) -> Option<Loom> {
        let mut area = Box2I::from_size(to, V2::ZERO);
        self.starts().into_iter().for_each(|start| {
            area.merge_point(start);
        });
        let pitch = self.pitch(world);
        let grid = Grid::over(area.inflated_by(MARGIN), pitch, to)?;
        let widest = (0..self.strands.len()).max_by_key(|strand| self.gap(world, *strand, *strand))?;
        let mut probe = self.line(widest, &[to, to + V2::new(1, 0)]);
        probe.base.net = Default::default();
        let sheet = grid.sheet(world, self.stop().node, &probe, |net| self.strands.iter().position(|strand| strand.net == net).map_or(TAKEN, owner));
        let (rooms, doors) = grid.rooms(&sheet, self.strands.len(), owner);
        Some(Loom { search: Search::new(&grid), back: CELLS_PER_GAP * pitch, grid, sheet, rooms, doors })
    }

    pub(super) fn is_free(&self, world: &World<'_>, strand: usize, path: &[V2]) -> bool {
        world.check_colliding(self.stop().node, ItemRef::from(&self.line(strand, path)), super::ANY_T).is_none()
    }
}
