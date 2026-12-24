use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::gate::Gate;
use super::grid::WAYS;
use super::seek::{SLANT, STRAIGHT};
use super::world::World;

const FINE: i32 = 4;
const NOWHERE: u32 = u32::MAX;
const EAGER: u64 = 110;

pub(super) struct Far {
    nx: i32,
    ny: i32,
    costs: Vec<u32>,
}

impl Far {
    pub(super) fn to(world: &World, gates: &[Gate], dive: u64) -> Far {
        let (nx, ny) = ((world.grid.nx + FINE - 1) / FINE, (world.grid.ny + FINE - 1) / FINE);
        let cells = nx as usize * ny as usize;
        let layers = world.layers();
        let mut far = Far { nx, ny, costs: vec![NOWHERE; cells * layers] };
        let mut open = BinaryHeap::new();
        for gate in gates {
            let node = far.node(world, gate.spot.layer.into(), gate.spot.cell as usize);
            let cost = (gate.cost * STRAIGHT as f64 / f64::from(world.grid.step)) as u32;
            if cost < far.costs[node] {
                far.costs[node] = cost;
                open.push(Reverse((cost, node)));
            }
        }
        while let Some(Reverse((cost, node))) = open.pop() {
            if cost > far.costs[node] {
                continue;
            }
            let (layer, cell) = (node / cells, node % cells);
            let (x, y) = ((cell % nx as usize) as i32, (cell / nx as usize) as i32);
            let mut reach = |next: usize, price: u64| {
                let total = cost + price as u32;
                if total < far.costs[next] {
                    far.costs[next] = total;
                    open.push(Reverse((total, next)));
                }
            };
            for (way, (dx, dy)) in WAYS.into_iter().enumerate() {
                let (x, y) = (x + dx, y + dy);
                if x >= 0 && y >= 0 && x < nx && y < ny && world.any_open(layer, x * FINE, y * FINE, FINE) {
                    let price = FINE as u64 * if way.is_multiple_of(2) { STRAIGHT } else { SLANT };
                    reach(layer * cells + y as usize * nx as usize + x as usize, price);
                }
            }
            for other in (0..layers).filter(|&other| other != layer && world.any_open(other, x * FINE, y * FINE, FINE)) {
                reach(other * cells + cell, dive);
            }
        }
        far
    }

    fn node(&self, world: &World, layer: usize, cell: usize) -> usize {
        let (x, y) = world.grid.split(cell);
        layer * self.nx as usize * self.ny as usize + (y / FINE) as usize * self.nx as usize + (x / FINE) as usize
    }

    pub(super) fn least(&self, world: &World, layer: usize, cell: usize) -> Option<u64> {
        let cost = self.costs[self.node(world, layer, cell)];
        (cost != NOWHERE).then(|| u64::from(cost) * EAGER / 100)
    }
}
