use super::super::pcb_escape::problem::Rules;

/// The sizes of a pair: the width and gap that its rules give on each layer, and its vias.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Style {
    pub(super) widths: Vec<i32>,
    pub(super) gaps: Vec<i32>,
    pub(super) clearance: i32,
    pub(super) rules: Rules,
}

impl Style {
    /// From the middle of the pair to the outer edge of its copper.
    pub(super) fn half(&self, layer: usize) -> i32 {
        self.widths[layer] + self.gaps[layer] / 2
    }

    /// From the middle of one track to the middle of the other.
    pub(super) fn pitch(&self, layer: usize) -> i32 {
        self.widths[layer] + self.gaps[layer]
    }

    /// From the middle of one via of the pair to the middle of the other.
    pub(super) fn via_pitch(&self) -> i32 {
        let widest = (0..self.widths.len()).map(|layer| self.pitch(layer)).max().unwrap_or_default();
        self.rules.via_step().max(widest)
    }

    pub(super) fn via_ring(&self) -> i32 {
        self.rules.via / 2 + self.rules.via_gap()
    }
}
