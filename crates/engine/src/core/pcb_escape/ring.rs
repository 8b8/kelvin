use crate::geom::V2;

use super::outline::{Bounds, segment_to_segment};
use super::problem::apart;

/// The edge of the escape area as one closed line, to compare the order in which nets leave with the order of their targets.
#[derive(Clone, Copy)]
pub(crate) struct Ring {
    bounds: Bounds,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Leg {
    from: i64,
    turn: i64,
}

impl Ring {
    pub(crate) fn new(bounds: Bounds) -> Ring {
        Ring { bounds }
    }

    fn sides(&self) -> (i64, i64) {
        let Bounds { low, high } = self.bounds;
        (i64::from(high.x) - i64::from(low.x), i64::from(high.y) - i64::from(low.y))
    }

    pub(crate) fn length(&self) -> i64 {
        let (wide, high) = self.sides();
        2 * (wide + high)
    }

    /// The place of a point on the ring, clockwise from the lower corner; a point elsewhere is moved along the ray from the middle.
    pub(crate) fn place(&self, at: V2) -> i64 {
        let Bounds { low, high } = self.bounds;
        let (wide, tall) = self.sides();
        let middle = (f64::from(low.x) + wide as f64 / 2.0, f64::from(low.y) + tall as f64 / 2.0);
        let (dx, dy) = (f64::from(at.x) - middle.0, f64::from(at.y) - middle.1);
        let scale = (2.0 * dx.abs() / wide as f64).max(2.0 * dy.abs() / tall as f64).max(f64::MIN_POSITIVE);
        let (x, y) = ((dx / scale + wide as f64 / 2.0) as i64, (dy / scale + tall as f64 / 2.0) as i64);
        if 2.0 * dy.abs() / tall as f64 >= scale * (1.0 - 1e-9) {
            if dy < 0.0 { x } else { wide + tall + (wide - x) }
        } else if dx > 0.0 {
            wide + y
        } else {
            2 * wide + tall + (tall - y)
        }
    }

    pub(crate) fn leg(&self, exit: V2, toward: V2) -> Leg {
        let length = self.length();
        let from = self.place(exit);
        let turn = (self.place(toward) - from + length / 2).rem_euclid(length) - length / 2;
        Leg { from, turn }
    }

    /// Whether two legs outside the ring cross when each takes the shorter way round.
    pub(crate) fn crosses(&self, a: Leg, b: Leg) -> bool {
        let length = self.length();
        let before = a.from - b.from;
        before.div_euclid(length) != (before + a.turn - b.turn).div_euclid(length)
    }

    /// The length outside the ring from an exit to a target, with the way round the chip when the chip is between them.
    pub(crate) fn outside(&self, exit: V2, toward: V2) -> i64 {
        let Bounds { low, high } = self.bounds;
        let inner = Bounds { low: V2::new(low.x + 1, low.y + 1), high: V2::new(high.x - 1, high.y - 1) };
        let direct = octile(exit, toward);
        if inner.holds(toward) {
            return direct;
        }
        let corners = [low, V2::new(high.x, low.y), high, V2::new(low.x, high.y)];
        let inside = [(low, high), (corners[1], corners[3])];
        let through = inside.iter().any(|&(a, b)| segment_to_segment(exit, toward, a, b) == 0.0);
        if through { self.leg(exit, toward).turn.abs().max(direct) + (apart(exit, toward) as i64) / 4 } else { direct }
    }
}

pub(crate) fn octile(a: V2, b: V2) -> i64 {
    let (dx, dy) = ((i64::from(a.x) - i64::from(b.x)).abs(), (i64::from(a.y) - i64::from(b.y)).abs());
    dx.max(dy) + dx.min(dy) * 414 / 1000
}
