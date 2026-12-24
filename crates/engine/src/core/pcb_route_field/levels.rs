use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub(super) type Spot = (u8, i32, i32);

const BIAS: i32 = 1 << 27;
const AXIS: u32 = 28;
const MASK: u128 = (1 << AXIS) - 1;

#[derive(Default)]
pub(super) struct Levels(BinaryHeap<Reverse<u128>>);

impl Levels {
    pub(super) fn push(&mut self, worst: u32, steps: u32, (layer, x, y): Spot) {
        self.0.push(Reverse((u128::from(worst) << 96) | (u128::from(steps) << 64) | (u128::from(layer) << (2 * AXIS)) | (((x + BIAS) as u128) << AXIS) | (y + BIAS) as u128));
    }

    pub(super) fn pop(&mut self) -> Option<(u32, u32, Spot)> {
        let Reverse(key) = self.0.pop()?;
        let axis = |value: u128| (value & MASK) as i32 - BIAS;
        Some(((key >> 96) as u32, (key >> 64) as u32, ((key >> (2 * AXIS)) as u8, axis(key >> AXIS), axis(key))))
    }
}
