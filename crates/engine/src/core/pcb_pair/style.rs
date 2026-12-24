use crate::geom::V2;
use crate::pcb::design_settings::BoardDesignSettings;
use crate::pcb::layer::PcbLayerId;

use super::super::pcb_escape::problem::Rules;
use super::super::pcb_route_spec::Spec;

/// The sizes of a pair: the width and gap that its rules give on each layer, and its vias.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Style {
    pub(super) widths: Vec<i32>,
    pub(super) gaps: Vec<i32>,
    pub(super) clearance: i32,
    pub(super) rules: Rules,
}

impl Style {
    pub(super) fn of(spec: &mut Spec, design: &BoardDesignSettings, layers: &[PcbLayerId], net: i32, at: V2) -> Style {
        let sizes: Vec<_> = layers.iter().map(|&layer| spec.sizes(net, layer, at)).collect();
        let clearance = sizes.iter().map(|sizes| sizes.clearance).max().unwrap_or_default();
        let widths: Vec<i32> = sizes.iter().map(|sizes| sizes.width).collect();
        let gaps = sizes.iter().map(|sizes| sizes.pair_gap.unwrap_or(sizes.clearance)).collect();
        let rules = Rules { width: widths[0], clearance, via: sizes[0].via_diameter, drill: sizes[0].via_drill, hole_gap: design.hole_to_hole_min, hole_clearance: design.hole_clearance };
        Style { widths, gaps, clearance, rules }
    }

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
