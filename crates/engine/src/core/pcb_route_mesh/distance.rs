use super::lattice::Lattice;
use super::search::{Bounds, DIAGONAL, STEP};

const FAR: u32 = u32::MAX / 4;

pub(super) struct Distance {
    low: (i32, i32),
    across: usize,
    cells: Vec<u32>,
}

impl Distance {
    pub(super) fn unset() -> Distance {
        Distance { low: (0, 0), across: 0, cells: Vec::new() }
    }

    pub(super) fn start(&mut self, window: Bounds) {
        self.low = window.low;
        self.across = (window.high.0 - window.low.0 + 1) as usize;
        self.cells.clear();
        self.cells.resize(self.across * (window.high.1 - window.low.1 + 1) as usize, FAR);
    }

    pub(super) fn seed(&mut self, lattice: &Lattice, node: u32, cost: u32) {
        let (_, x, y) = lattice.split(node);
        if (0..self.across as i32).contains(&(x - self.low.0)) && y >= self.low.1 {
            let at = self.spot(x, y);
            if let Some(cell) = self.cells.get_mut(at) {
                *cell = cost.min(*cell);
            }
        }
    }

    pub(super) fn spread(&mut self) {
        let down = self.cells.len() / self.across;
        for row in 0..down {
            self.sweep(row, row.checked_sub(1));
        }
        for row in (0..down).rev() {
            self.sweep(row, Some(row + 1).filter(|&next| next < down));
        }
    }

    fn sweep(&mut self, row: usize, from: Option<usize>) {
        let across = self.across;
        let (near, far) = match from {
            None => (&mut self.cells[row * across..][..across], None),
            Some(from) if from < row => {
                let (before, after) = self.cells.split_at_mut(row * across);
                (&mut after[..across], Some(&before[from * across..][..across]))
            }
            Some(from) => {
                let (before, after) = self.cells.split_at_mut(from * across);
                (&mut before[row * across..][..across], Some(&after[..across]))
            }
        };
        if let Some(far) = far {
            for x in 0..across {
                let straight = far[x] + STEP;
                let left = if x > 0 { far[x - 1] + DIAGONAL } else { FAR };
                let right = if x + 1 < across { far[x + 1] + DIAGONAL } else { FAR };
                near[x] = near[x].min(straight).min(left).min(right);
            }
        }
        for x in 1..across {
            near[x] = near[x].min(near[x - 1] + STEP);
        }
        for x in (1..across).rev() {
            near[x - 1] = near[x - 1].min(near[x] + STEP);
        }
    }

    fn spot(&self, x: i32, y: i32) -> usize {
        (y - self.low.1) as usize * self.across + (x - self.low.0) as usize
    }

    pub(super) fn left(&self, x: i32, y: i32) -> u32 {
        self.cells[self.spot(x, y)]
    }
}
