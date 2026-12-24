use crate::geom::box2::Box2I;
use crate::geom::V2;

use super::maze::{tidied, Field, Grid, TAKEN};
use super::pns_algo_base::AlgoCtx;
use super::pns_item::{ItemId, ItemRef, NetHandle, ANY_T};
use super::pns_layerset::PnsLayerRange;
use super::pns_line::Line;
use super::pns_node::{NodeId, World};
use super::pns_sizes_settings::SizesSettings;
use super::pns_via::Via;

const MARGIN: i32 = 6_000_000;
const CELLS_PER_GAP: i32 = 4;
const MOST_STATES: i64 = 6_000_000;
const EFFORT: usize = 150_000;
const OWN: u8 = TAKEN + 1;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Quest {
    pub(super) net: NetHandle,
    pub(super) target: ItemId,
    pub(super) goal: V2,
    pub(super) goal_layers: PnsLayerRange,
    pub(super) through: PnsLayerRange,
}

pub(super) struct Head {
    pub(super) end: V2,
    pub(super) layer: i32,
    pub(super) node: NodeId,
}

pub(super) struct Ghost {
    pub(super) node: NodeId,
    pub(super) lines: Vec<Line>,
    pub(super) vias: Vec<Via>,
}

type Sizes = (i32, i32, i32);

#[derive(Default)]
pub(super) struct GhostFinder {
    field: Option<(Quest, Sizes, Field)>,
    pub(super) ghost: Option<Ghost>,
}

fn sizes_of(sizes: &SizesSettings) -> Sizes {
    (sizes.track_width, sizes.via_diameter, sizes.via_drill)
}

fn line(net: NetHandle, width: i32, layer: i32, points: &[V2]) -> Line {
    let mut line = Line::default();
    line.base.net = net;
    line.base.set_layer(layer);
    line.set_width(width);
    line.set_shape(crate::geom::shape_line_chain::ShapeLineChain::from_points(points, false));
    line.line.simplify2(true);
    line
}

impl GhostFinder {
    pub(super) fn find(&mut self, ctx: &mut AlgoCtx<'_, '_>, sizes: &SizesSettings, quest: Quest, head: &Head) {
        self.ghost = None;
        if head.end == quest.goal && quest.goal_layers.overlaps_layer(head.layer) {
            return;
        }
        let known = self.field.as_ref().is_some_and(|(kept, kept_sizes, field)| *kept == quest && *kept_sizes == sizes_of(sizes) && field.holds(head.end));
        if !known {
            self.field = grown(ctx.world, sizes, &quest, head).map(|field| (quest, sizes_of(sizes), field));
        }
        let Some((_, _, field)) = &mut self.field else { return };
        let first = quest.through.start();
        let Some(legs) = field.way_home(head.end, (head.layer - first) as usize, EFFORT) else { return };
        let vias: Vec<Via> = legs.windows(2).map(|pair| via(sizes, &quest, pair[1].points[0])).collect();
        let lines: Vec<Line> = legs
            .iter()
            .map(|leg| line(quest.net, sizes.track_width, first + leg.layer as i32, &leg.points))
            .filter(|line| line.segment_count() > 0)
            .map(|line| tidied(ctx, head.node, line))
            .collect();
        let free = |item: ItemRef<'_>| ctx.world.check_colliding(head.node, item, ANY_T).is_none();
        if lines.iter().all(|line| free(ItemRef::from(line))) && vias.iter().all(|via| free(ItemRef::from(via))) {
            self.ghost = Some(Ghost { node: head.node, lines, vias });
        }
    }
}

fn via(sizes: &SizesSettings, quest: &Quest, at: V2) -> Via {
    Via::new(at, quest.through, sizes.via_diameter, sizes.via_drill, quest.net, super::pns_via::ViaType::Through)
}

fn grown(world: &World<'_>, sizes: &SizesSettings, quest: &Quest, head: &Head) -> Option<Field> {
    let mut area = Box2I::from_size(quest.goal, V2::ZERO);
    area.merge_point(head.end);
    let area = area.inflated_by(MARGIN);
    let layers = quest.through.start()..=quest.through.end();
    let count = i64::from(quest.through.end() - quest.through.start() + 1);
    let probe = |width: i32, layer: i32| line(NetHandle::default(), width, layer, &[quest.goal, quest.goal + V2::new(1, 0)]);
    let mut pitch = (sizes.clearance.max(0) + sizes.track_width) / CELLS_PER_GAP + 1;
    while area.width() / i64::from(pitch) * (area.height() / i64::from(pitch)) * count > MOST_STATES {
        pitch = pitch * 5 / 4 + 1;
    }
    let grid = Grid::over(area, pitch, quest.goal)?;
    let sheet = |width: i32| move |layer: i32| (width, layer);
    let painted = |(width, layer): (i32, i32)| grid.sheet(world, World::ROOT, &probe(width, layer), |net| if net == quest.net { OWN } else { TAKEN });
    let tracks: Vec<Vec<u8>> = layers.clone().map(sheet(sizes.track_width)).map(painted).collect();
    let drops = Grid::drops(&layers.map(sheet(sizes.via_diameter)).map(painted).collect::<Vec<_>>());
    let first = quest.through.start();
    Field::new(grid, tracks, drops, quest.goal, |layer| quest.goal_layers.overlaps_layer(first + layer as i32), (head.end, (head.layer - first) as usize))
}
