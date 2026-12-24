use crate::libeval::drc_rule::DrcRuleCondition;
use crate::pcb::expr::functions::{collides_with_courtyard, sniff_kiid};
use crate::pcb::expr::item::ItemId;
use crate::pcb::expr::{ExprBoard, PcbExpr};
use crate::pcb::layer::{B_CU, F_CU};

pub(super) struct Places {
    areas: Vec<ItemId>,
}

impl Places {
    pub(super) fn cover(condition: &DrcRuleCondition<PcbExpr>) -> bool {
        let names_an_item = |text: &str| text == "A" || text == "B" || sniff_kiid(text);
        condition.reads_only_places() && !condition.expression().split(['\'', '"']).any(names_an_item)
    }

    pub(super) fn of(board: &ExprBoard) -> Places {
        Places { areas: board.zones_named("*") }
    }

    pub(super) fn around(&self, board: &ExprBoard, item: ItemId) -> Vec<u32> {
        let bounds = board.bounding_box(item);
        let layer = item.layer(board.board);
        let mut around = Vec::new();
        board.query_courtyard_index(&bounds, |footprint| {
            for (side, bit) in [(F_CU, 0), (B_CU, 1)] {
                if collides_with_courtyard(board, item, None, layer, footprint, side) {
                    around.push(2 * footprint as u32 + bit);
                }
            }
            true
        });
        around.sort_unstable();
        let shape = board.effective_shape(item, layer);
        let first_area = 2 * board.board.footprints.len() as u32;
        for (index, &area) in self.areas.iter().enumerate() {
            if board.bounding_box(area).intersects(&bounds) && board.deflated_zone_outline(area).collide_shape(shape.as_ref(), 0, None, None) {
                around.push(first_area + index as u32);
            }
        }
        around
    }
}
