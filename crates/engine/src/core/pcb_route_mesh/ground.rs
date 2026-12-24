use std::collections::BTreeMap;

use crate::geom::V2;
use crate::pcb::connectivity::items::ZoneLayer;

use super::lattice::Lattice;

#[derive(Clone)]
pub(super) struct Cover {
    layers: BTreeMap<usize, Vec<u16>>,
}

impl Cover {
    pub(super) fn of<'z>(lattice: &Lattice, islands: impl Iterator<Item = (usize, usize, &'z ZoneLayer)>) -> Option<Cover> {
        let mut cover = Cover { layers: BTreeMap::new() };
        for (group, layer, fill) in islands {
            let map = cover.layers.entry(layer).or_insert_with(|| vec![0; lattice.flat]);
            let label = u16::try_from(group + 1).unwrap_or(0);
            fill_rows(lattice, fill.outline().cpoints(), |cells| map[cells].fill(label));
        }
        (!cover.layers.is_empty()).then_some(cover)
    }

    pub(super) fn group(&self, lattice: &Lattice, node: u32) -> Option<usize> {
        let map = self.layers.get(&(node as usize / lattice.flat))?;
        (map[node as usize % lattice.flat] as usize).checked_sub(1)
    }

    pub(super) fn nodes<'c>(&'c self, lattice: &'c Lattice, wanted: impl Fn(usize) -> bool + 'c) -> impl Iterator<Item = u32> + 'c {
        self.layers.iter().flat_map(move |(&layer, map)| map.iter().enumerate().map(move |(at, &group)| (layer * lattice.flat + at, group)))
            .filter(move |&(_, group)| group > 0 && wanted(group as usize - 1))
            .map(|(node, _)| node as u32)
    }
}

pub(super) fn fill_rows(lattice: &Lattice, points: &[V2], mut fill: impl FnMut(std::ops::Range<usize>)) {
    let mut crossings: BTreeMap<usize, Vec<f64>> = BTreeMap::new();
    for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1)) {
        if a.y == b.y {
            continue;
        }
        let (a, b) = if a.y < b.y { (a, b) } else { (b, a) };
        let row = |y: i32| (y - lattice.origin.y + lattice.pitch - 1).div_euclid(lattice.pitch).clamp(0, lattice.ny as i32);
        for row in row(a.y)..row(b.y) {
            let y = f64::from(lattice.origin.y + row * lattice.pitch);
            let x = f64::from(a.x) + (y - f64::from(a.y)) * (f64::from(b.x) - f64::from(a.x)) / (f64::from(b.y) - f64::from(a.y));
            crossings.entry(row as usize).or_default().push((x - f64::from(lattice.origin.x)) / f64::from(lattice.pitch));
        }
    }
    for (row, mut xs) in crossings {
        xs.sort_by(f64::total_cmp);
        for pair in xs.chunks_exact(2) {
            let (first, last) = (pair[0].ceil().max(0.0) as usize, pair[1].floor().min(lattice.nx as f64 - 1.0));
            if last >= first as f64 {
                fill(row * lattice.nx + first..row * lattice.nx + last as usize + 1);
            }
        }
    }
}
