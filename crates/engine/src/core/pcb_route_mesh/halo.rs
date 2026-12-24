use super::lattice::Lattice;
use super::style::{Gaps, Grade, Style};

const EPSILON: f64 = 1e-6;

#[derive(Clone, Copy, Debug)]
pub(super) enum Piece {
    Track { layer: usize, a: (i32, i32), b: (i32, i32), thin: bool },
    Via { at: (i32, i32) },
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Span {
    plane: u16,
    row: u16,
    first: u16,
    last: u16,
}

pub(super) struct Reach {
    track: [Vec<f64>; 2],
    track_to_via: [Vec<f64>; 2],
    via_to_track: Vec<f64>,
    vias: f64,
}

impl Reach {
    pub(super) fn between(seen_by: &Grade, owner: &Style, gaps: &Gaps, pitch: i32) -> Reach {
        let layers = 0..seen_by.layers();
        let scale = f64::from(pitch);
        Reach {
            track: [false, true].map(|thin| layers.clone().map(|layer| seen_by.track_gap(&owner.grade(thin), layer) / scale).collect()),
            track_to_via: [false, true].map(|thin| layers.clone().map(|layer| seen_by.via_gap(&owner.grade(thin), layer, gaps) / scale).collect()),
            via_to_track: layers.map(|layer| owner.grade(false).via_gap(seen_by, layer, gaps) / scale).collect(),
            vias: seen_by.vias_gap(&owner.grade(false), gaps) / scale,
        }
    }
}

struct Raster<'a> {
    lattice: &'a Lattice,
    spans: Vec<Span>,
}

impl Raster<'_> {
    fn capsule(&mut self, plane: usize, a: (i32, i32), b: (i32, i32), radius: f64) {
        let (ax, ay, bx, by) = (f64::from(a.0), f64::from(a.1), f64::from(b.0), f64::from(b.1));
        let reach = radius.ceil() as i32;
        let (low, high) = ((a.1.min(b.1) - reach).max(0), (a.1.max(b.1) + reach).min(self.lattice.ny as i32 - 1));
        let (dx, dy) = (bx - ax, by - ay);
        let length = dx.hypot(dy);
        for y in low..=high {
            let row = f64::from(y);
            let (mut left, mut right) = (f64::INFINITY, f64::NEG_INFINITY);
            for (cx, cy) in [(ax, ay), (bx, by)] {
                let rest = radius * radius - (row - cy) * (row - cy);
                if rest > 0.0 {
                    left = left.min(cx - rest.sqrt());
                    right = right.max(cx + rest.sqrt());
                }
            }
            if length > 0.0 {
                let (nx, ny) = (-dy / length * radius, dx / length * radius);
                for side in [-1.0, 1.0] {
                    let (px, py) = (ax + side * nx, ay + side * ny);
                    if dy.abs() > EPSILON {
                        let t = (row - py) / dy;
                        if (0.0..=1.0).contains(&t) {
                            left = left.min(px + t * dx);
                            right = right.max(px + t * dx);
                        }
                    }
                }
            }
            let first = (left + EPSILON).ceil().max(0.0);
            let last = (right - EPSILON).floor().min(self.lattice.nx as f64 - 1.0);
            if first <= last {
                self.spans.push(Span { plane: plane as u16, row: y as u16, first: first as u16, last: last as u16 });
            }
        }
    }

    fn merged(mut self) -> Vec<Span> {
        self.spans.sort_unstable();
        self.spans.dedup_by(|next, kept| {
            let joins = (next.plane, next.row) == (kept.plane, kept.row) && next.first <= kept.last + 1;
            if joins {
                kept.last = kept.last.max(next.last);
            }
            joins
        });
        self.spans.shrink_to_fit();
        self.spans
    }
}

pub(super) fn halo(lattice: &Lattice, pieces: &[Piece], reach: &Reach) -> Vec<Span> {
    let mut raster = Raster { lattice, spans: Vec::new() };
    let vias = lattice.layers.len();
    for piece in pieces {
        match *piece {
            Piece::Track { layer, a, b, thin } => {
                raster.capsule(layer, a, b, reach.track[usize::from(thin)][layer]);
                raster.capsule(vias, a, b, reach.track_to_via[usize::from(thin)][layer]);
            }
            Piece::Via { at } => {
                for layer in 0..vias {
                    raster.capsule(layer, at, at, reach.via_to_track[layer]);
                }
                raster.capsule(vias, at, at, reach.vias);
            }
        }
    }
    raster.merged()
}

pub(super) struct Crowd {
    counts: Vec<u8>,
}

impl Crowd {
    pub(super) fn empty(lattice: &Lattice) -> Crowd {
        Crowd { counts: vec![0; lattice.nodes() + lattice.flat] }
    }

    pub(super) fn counts(&self) -> &[u8] {
        &self.counts
    }

    fn change(&mut self, lattice: &Lattice, spans: &[Span], change: impl Fn(&mut u8)) {
        for span in spans {
            let plane = &mut self.counts[span.plane as usize * lattice.flat..][..lattice.flat];
            for cells in lattice.row(i32::from(span.row), i32::from(span.first), i32::from(span.last)) {
                plane[cells].iter_mut().for_each(&change);
            }
        }
    }

    pub(super) fn add(&mut self, lattice: &Lattice, spans: &[Span]) {
        self.change(lattice, spans, |count| *count += 1);
    }

    pub(super) fn take(&mut self, lattice: &Lattice, spans: &[Span]) {
        self.change(lattice, spans, |count| *count -= 1);
    }
}
