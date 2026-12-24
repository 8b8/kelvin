use std::collections::BTreeSet;

use crate::geom::shape::ErrorLoc;
use crate::geom::shape_poly_set::ShapePolySet;
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::item::Drawing;
use crate::pcb::layer::{B_CU, B_MASK, F_CU, F_MASK, PcbLayerId};

use super::ground::fill_rows;
use super::lattice::Lattice;

pub(in crate::core) fn bare_openings(board: &Board, bridged: &BTreeSet<Kiid>, mask: PcbLayerId, copper: PcbLayerId, room: i32) -> ShapePolySet {
    let error = board.design.max_error;
    let mut open = ShapePolySet::new();
    let drawings = board.drawings.iter().chain(board.footprints.iter().flat_map(|footprint| &footprint.drawings));
    for shape in drawings.filter_map(|drawing| match drawing {
        Drawing::Shape(shape) if shape.layer == mask && !bridged.contains(&shape.uuid) => Some(shape),
        _ => None,
    }) {
        shape.base.transform_shape_to_polygon(&mut open, room, error, ErrorLoc::Outside, false);
    }
    for pad in board.footprints.iter().flat_map(|footprint| &footprint.pads).filter(|pad| pad.is_on_layer(mask) && !pad.is_on_layer(copper)) {
        pad.transform_shape_to_polygon(&mut open, mask, room, error, ErrorLoc::Outside, error);
    }
    open
}

pub(super) fn price_openings(board: &Board, bridged: &BTreeSet<Kiid>, lattice: &Lattice, room: i32, price: u16, history: &mut [u16]) {
    for (mask, copper) in [(F_MASK, F_CU), (B_MASK, B_CU)] {
        let Some(layer) = lattice.layer_index(copper) else { continue };
        let open = bare_openings(board, bridged, mask, copper, room);
        for outline in 0..open.outline_count() {
            fill_rows(lattice, open.coutline(outline).cpoints(), |cells| history[layer * lattice.flat..][cells].fill(price));
        }
    }
}
