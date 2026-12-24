use crate::geom::shape_line_chain::ShapeLineChain;
use crate::geom::V2;

use super::pns_algo_base::AlgoCtx;
use super::pns_item::{ItemRef, ItemView, NetHandle, ANY_T, SOLID_T};
use super::pns_itemset::ItemSet;
use super::pns_layerset::PnsLayerRange;
use super::pns_line::Line;
use super::pns_node::{NodeId, World};
use super::pns_router::commit_routing;
use super::pns_routing_settings::PnsMode;
use super::pns_sizes_settings::SizesSettings;
use super::pns_shove::{Shove, ShoveStatus, SHP_SHOVE};
use super::pns_via::{Via, ViaType};
use super::pns_walkaround::{WalkPolicy, Walkaround, WalkaroundStatus};

mod bank;
mod frame;
mod ways;

use bank::{exits, via_bank, Exit, Spacing, ViaSpacing};
use frame::{Frame, Heading};
use ways::{ways, Bends};

const TURN: f64 = std::f64::consts::SQRT_2 - 1.0;
const WAYS_TRIED: usize = 48;
const WALKS_TRIED: usize = 3;

#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub at: V2,
    pub layers: PnsLayerRange,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StrandSize {
    pub width: i32,
    pub via_diameter: i32,
    pub via_drill: i32,
}

#[derive(Clone, Debug)]
pub struct Strand {
    pub net: NetHandle,
    pub start: V2,
    pub layers: PnsLayerRange,
    pub size: StrandSize,
    pub target: Option<Target>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RibbonBlocked {
    NoRoom,
    WrongLayer,
    Crossing { swapped: usize },
}

struct Stop {
    node: NodeId,
    open: NodeId,
    layer: i32,
    from: From,
}

enum From {
    Scattered(Vec<V2>),
    Flush { frame: Frame, ends: Vec<V2> },
}

struct Shown {
    order: Vec<usize>,
    top: Option<NodeId>,
    node: NodeId,
    heads: Vec<Line>,
    end: Frame,
    aim: Aim,
}

pub struct RibbonPlacer {
    strands: Vec<Strand>,
    layer: i32,
    stops: Vec<Stop>,
    shown: Option<Shown>,
    placing_via: bool,
    through: PnsLayerRange,
    via_layers: PnsLayerRange,
    via_type: ViaType,
    posture: usize,
    cursor: V2,
    blocked: Option<RibbonBlocked>,
}

struct Plan {
    order: Vec<usize>,
    paths: Vec<Vec<V2>>,
    end: Frame,
    aim: Aim,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Aim {
    Cursor,
    Vias,
    Targets,
}

impl Shown {
    fn new(plan: Plan, top: Option<NodeId>, node: NodeId, heads: Vec<Line>) -> Shown {
        Shown { order: plan.order, top, node, heads, end: plan.end, aim: plan.aim }
    }
}

impl RibbonPlacer {
    pub fn new(strands: Vec<Strand>, layer: i32, through: PnsLayerRange) -> RibbonPlacer {
        RibbonPlacer {
            strands,
            layer,
            stops: Vec::new(),
            shown: None,
            placing_via: false,
            through,
            via_layers: through,
            via_type: ViaType::Through,
            posture: 0,
            cursor: V2::ZERO,
            blocked: None,
        }
    }

    pub fn start(&mut self, ctx: &mut AlgoCtx<'_, '_>) -> bool {
        if self.strands.len() < 2 || self.strands.iter().any(|strand| !strand.layers.overlaps_layer(self.layer)) {
            return false;
        }
        let anchors = self.strands.iter().map(|strand| strand.start).collect();
        self.push_stop(ctx.world, World::ROOT, From::Scattered(anchors));
        true
    }

    fn push_stop(&mut self, world: &mut World<'_>, node: NodeId, from: From) {
        let open = world.branch(node);
        for strand in &self.strands {
            for item in world.all_items_in_net(open, strand.net, ANY_T) {
                world.remove(open, item);
            }
        }
        self.stops.push(Stop { node, open, layer: self.layer, from });
    }

    fn stop(&self) -> &Stop {
        self.stops.last().expect("a ribbon starts at its pads")
    }

    pub fn blocked(&self) -> Option<RibbonBlocked> {
        self.blocked
    }

    pub fn set_sizes(&mut self, sizes: Vec<StrandSize>) {
        self.strands.iter_mut().zip(sizes).for_each(|(strand, size)| strand.size = size);
    }

    pub fn update_sizes(&mut self, sizes: &SizesSettings) {
        self.via_type = sizes.via_type;
        self.via_layers = if sizes.via_type == ViaType::Through { self.through } else { PnsLayerRange::new(sizes.get_layer_top(), sizes.get_layer_bottom()) };
    }

    pub fn strands(&self) -> &[Strand] {
        &self.strands
    }

    fn line(&self, strand: usize, points: &[V2]) -> Line {
        let mut line = Line::default();
        line.base.net = self.strands[strand].net;
        line.base.set_layer(self.layer);
        line.set_width(self.strands[strand].size.width);
        let mut chain = ShapeLineChain::from_points(points, false);
        chain.simplify2(true);
        line.set_shape(chain);
        line
    }

    fn via(&self, strand: usize, at: V2) -> Via {
        let size = self.strands[strand].size;
        Via::new(at, self.via_layers, size.via_diameter, size.via_drill, self.strands[strand].net, self.via_type)
    }

    fn bends(&self, spacing: &Spacing) -> Bends {
        let half = spacing.half_width();
        Bends { lead: half * TURN, link: 2.0 * half * TURN, corner: half.max(200_000.0) * 0.5 }
    }

    fn via_banks(&self, world: &World<'_>, order: &[usize], at: V2) -> Vec<Exit> {
        let vias: Vec<Via> = order.iter().map(|&strand| self.via(strand, V2::ZERO)).collect();
        let gap = |a: usize, b: usize| self.gap(world, order[a], order[b]);
        let spacing = |a: usize, b: usize| {
            let clearance = |a: ItemRef<'_>, b: ItemRef<'_>| world.get_clearance(a, b, false).max(0);
            let copper = |a: usize, b: usize| clearance(ItemRef::from(&vias[a]), ItemRef::from(&vias[b]));
            let line = |lane: usize| self.line(order[lane], &[V2::ZERO, V2::new(1, 0)]);
            let size = |lane: usize| self.strands[order[lane]].size;
            let past = |via: usize, lane: usize| (size(via).via_diameter + size(lane).width + 1) / 2 + clearance(ItemRef::from(&vias[via]), ItemRef::from(&line(lane)));
            let hole = |via: usize| ItemRef { id: None, view: ItemView::Hole(&vias[via].hole, None) };
            let holes = (size(a).via_drill + size(b).via_drill + 1) / 2 + clearance(hole(a), hole(b));
            ViaSpacing { beside_lane: past(a, b).max(past(b, a)) + 2, between_vias: ((size(a).via_diameter + size(b).via_diameter + 1) / 2 + copper(a, b)).max(holes) + 2 }
        };
        let banks = Heading::all().filter_map(|arriving| via_bank(at, arriving, order.len(), gap, spacing));
        banks.map(|mut bank| {
            bank.order.iter_mut().for_each(|lane| *lane = order[*lane]);
            bank
        }).collect()
    }

    fn landings(&self, world: &World<'_>, order: &[usize], aim: Aim, at: V2) -> Result<Vec<Exit>, RibbonBlocked> {
        if aim == Aim::Vias {
            return Ok(self.via_banks(world, order, at));
        }
        let targets: Option<Vec<Target>> = self.strands.iter().map(|strand| strand.target).collect();
        let targets = targets.ok_or(RibbonBlocked::NoRoom)?;
        if targets.iter().any(|target| !target.layers.overlaps_layer(self.layer)) {
            return Err(RibbonBlocked::WrongLayer);
        }
        let points: Vec<V2> = targets.iter().map(|target| target.at).collect();
        let landings = exits(&points, |a, b| self.gap(world, a, b));
        let backwards: Vec<usize> = order.iter().rev().copied().collect();
        let swapped = landings.iter().map(|landing| bank::swapped(&landing.order, &backwards)).min().unwrap_or(0);
        let fitting: Vec<Exit> = landings.into_iter().filter(|landing| landing.order == backwards).collect();
        if fitting.is_empty() { Err(RibbonBlocked::Crossing { swapped }) } else { Ok(fitting) }
    }

    fn gap(&self, world: &World<'_>, a: usize, b: usize) -> i32 {
        let probe = |strand: usize| self.line(strand, &[V2::ZERO, V2::new(1, 0)]);
        let clearance = world.get_clearance(ItemRef::from(&probe(a)), ItemRef::from(&probe(b)), false).max(0);
        clearance + (self.strands[a].size.width + self.strands[b].size.width + 1) / 2 + 2
    }

    fn departures(&self, world: &World<'_>) -> Vec<Exit> {
        let gap = |a: usize, b: usize| self.gap(world, a, b);
        match &self.stop().from {
            From::Flush { frame, ends } => vec![Exit::flush(*frame, ends, gap)],
            From::Scattered(anchors) => {
                let mut exits = exits(anchors, gap);
                if self.stops.len() > 1 {
                    exits.retain(|exit| exit.order.is_sorted());
                }
                exits
            }
        }
    }

    fn clear(&self, world: &World<'_>, node: NodeId, plan: &Plan, kinds: i32) -> Option<Vec<Line>> {
        let count = plan.order.len();
        let outside_in = (0..count).map(|index| if index % 2 == 0 { index / 2 } else { count - 1 - index / 2 });
        let mut lines: Vec<Option<Line>> = vec![None; count];
        for lane in outside_in {
            let mut line = self.line(plan.order[lane], &plan.paths[lane]);
            if plan.aim == Aim::Vias && line.point_count() > 0 {
                line.append_via(&self.via(plan.order[lane], line.clast_point()));
            }
            if line.segment_count() == 0 || line.has_loops() || world.check_colliding(node, ItemRef::from(&line), kinds).is_some() {
                return None;
            }
            lines[lane] = Some(line);
        }
        let lines: Vec<Line> = lines.into_iter().flatten().collect();
        let reach = if plan.aim == Aim::Vias { 4 } else { 1 };
        let apart = |a: usize, b: usize| !ItemRef::from(&lines[a]).collide(ItemRef::from(&lines[b]), world, node, self.layer);
        let clear = (0..count).all(|a| (a + 1..count.min(a + 1 + reach)).all(|b| apart(a, b)));
        clear.then_some(lines)
    }

    fn plan(&self, exit: &Exit, landing: Option<&Exit>, guide: &[V2], aim: Aim) -> Option<Plan> {
        let last = guide.len().checked_sub(2)?;
        let heading = Heading::of(guide[last], guide[last + 1]).unwrap_or_else(|| Heading::nearest(guide[last], guide[last + 1]));
        let count = exit.order.len();
        let paths = (0..count).map(|lane| {
            let mut path = exit.strands[lane].clone();
            path.extend(exit.spacing.lanes.beside(lane, guide)?);
            if let Some(landing) = landing {
                path.extend(landing.strands[count - 1 - lane].iter().rev());
            }
            path.dedup();
            Some(path)
        });
        Some(Plan { order: exit.order.clone(), paths: paths.collect::<Option<_>>()?, end: Frame { origin: guide[last + 1], heading }, aim })
    }

    fn solve(&self, ctx: &mut AlgoCtx<'_, '_>, to: V2, aim: Aim) -> Result<Shown, RibbonBlocked> {
        let departures = self.departures(ctx.world);
        let mut wrong = RibbonBlocked::NoRoom;
        let mut found: Vec<(f64, usize, Option<Exit>, Vec<V2>)> = Vec::new();
        for (index, exit) in departures.iter().enumerate() {
            let bends = self.bends(&exit.spacing);
            let corner = |exit: &Exit| bends.corner * f64::from(exit.bent as i32);
            if aim != Aim::Cursor {
                let landings = match self.landings(ctx.world, &exit.order, aim, to) {
                    Ok(landings) => landings,
                    Err(why) => {
                        wrong = why;
                        continue;
                    }
                };
                for landing in landings {
                    for way in ways(exit.mouth(), exit.frame.heading, landing.mouth(), Some(landing.frame.heading.turned(4)), &bends) {
                        found.push((way.cost + corner(exit) + corner(&landing) + exit.depth_length() + landing.depth_length(), index, Some(landing.clone()), way.points));
                    }
                }
            } else {
                for way in ways(exit.mouth(), exit.frame.heading, to, None, &bends) {
                    found.push((way.cost + corner(exit) + exit.depth_length(), index, None, way.points));
                }
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let stop = self.stop();
        let mut postures = self.posture;
        let mut fallback = None;
        for (_, exit, landing, guide) in found.iter().take(WAYS_TRIED) {
            let Some(plan) = self.plan(&departures[*exit], landing.as_ref(), guide, aim) else { continue };
            if let Some(heads) = self.clear(ctx.world, stop.node, &plan, ANY_T) {
                let shown = Shown::new(plan, None, stop.node, heads);
                if postures == 0 {
                    return Ok(shown);
                }
                postures -= 1;
                fallback = Some(shown);
            }
        }
        if let Some(fallback) = fallback {
            return Ok(fallback);
        }
        let shoves = ctx.settings.mode() == PnsMode::Shove;
        if shoves {
            for (_, exit, landing, guide) in found.iter().take(WAYS_TRIED) {
                let Some(plan) = self.plan(&departures[*exit], landing.as_ref(), guide, aim) else { continue };
                if let Some(shown) = self.shoved(ctx, plan) {
                    return Ok(shown);
                }
            }
        }
        for (_, exit, landing, guide) in found.iter().take(WALKS_TRIED) {
            let exit = &departures[*exit];
            let kinds = if shoves { &[ANY_T, SOLID_T][..] } else { &[ANY_T] };
            for kinds in kinds {
                let Some(guide) = self.walked(ctx, exit, guide, *kinds) else { continue };
                let Some(plan) = self.plan(exit, landing.as_ref(), &guide, aim) else { continue };
                if let Some(heads) = self.clear(ctx.world, stop.node, &plan, ANY_T) {
                    return Ok(Shown::new(plan, None, stop.node, heads));
                }
                if let Some(shown) = shoves.then(|| self.shoved(ctx, plan)).flatten() {
                    return Ok(shown);
                }
            }
        }
        Err(wrong)
    }

    fn walked(&self, ctx: &AlgoCtx<'_, '_>, exit: &Exit, guide: &[V2], kinds: i32) -> Option<Vec<V2>> {
        let widest = exit.order.iter().copied().max_by_key(|strand| self.gap(ctx.world, *strand, *strand))?;
        let mut fat = self.line(widest, guide);
        fat.set_width((2.0 * exit.spacing.half_width()) as i32 + self.strands[widest].size.width);
        let mut walkaround = Walkaround::new(self.stop().open, ctx.settings);
        walkaround.set_item_mask(kinds);
        walkaround.set_length_limit(true, 4.0);
        walkaround.set_allowed_policies(&[WalkPolicy::Shortest]);
        let result = walkaround.route(ctx.world, ctx.settings, &fat);
        let shortest = WalkPolicy::Shortest as usize;
        (result.status[shortest] == WalkaroundStatus::Done).then(|| result.lines[shortest].line.cpoints().to_vec())
    }

    fn shoved(&self, ctx: &mut AlgoCtx<'_, '_>, plan: Plan) -> Option<Shown> {
        let heads = self.clear(ctx.world, self.stop().node, &plan, SOLID_T)?;
        let top = ctx.world.branch(self.stop().node);
        let mut shove = Shove::new(top);
        for head in &heads {
            shove.add_heads_line(ctx.world, head, SHP_SHOVE);
        }
        let ran = shove.run(ctx) == ShoveStatus::Ok;
        let node = shove.current_node();
        let kept = |index: usize| !shove.heads_modified(index as i32) || shove.get_modified_head(index).line.cpoints() == heads[index].line.cpoints();
        if ran && (0..heads.len()).all(kept) && heads.iter().all(|head| ctx.world.check_colliding(node, ItemRef::from(head), ANY_T).is_none()) {
            return Some(Shown::new(plan, Some(top), node, heads));
        }
        ctx.world.kill_children(top);
        ctx.world.delete_node(top);
        None
    }

    fn drop_shown(&mut self, world: &mut World<'_>) {
        if let Some(top) = self.shown.take().and_then(|shown| shown.top) {
            world.kill_children(top);
            world.delete_node(top);
        }
    }

    fn near_targets(&self, p: V2) -> bool {
        let targets: Vec<V2> = self.strands.iter().filter_map(|strand| strand.target).map(|target| target.at).collect();
        if targets.len() < self.strands.len() {
            return false;
        }
        let nearest = targets.iter().map(|at| f64::from(at.x - p.x).hypot(f64::from(at.y - p.y))).fold(f64::MAX, f64::min);
        nearest < 600_000.0
    }

    pub fn move_to(&mut self, ctx: &mut AlgoCtx<'_, '_>, p: V2) -> bool {
        self.cursor = p;
        if self.placing_via {
            return self.show(ctx, p, Aim::Vias);
        }
        (self.near_targets(p) && self.show(ctx, p, Aim::Targets)) || self.show(ctx, p, Aim::Cursor)
    }

    fn show(&mut self, ctx: &mut AlgoCtx<'_, '_>, p: V2, aim: Aim) -> bool {
        match self.solve(ctx, p, aim) {
            Ok(shown) => {
                self.drop_shown(ctx.world);
                self.shown = Some(shown);
                self.blocked = None;
                true
            }
            Err(why) => {
                self.blocked = Some(why);
                false
            }
        }
    }

    pub fn finish(&mut self, ctx: &mut AlgoCtx<'_, '_>) -> bool {
        self.show(ctx, self.cursor, Aim::Targets) && self.fix_route(ctx)
    }

    pub fn fix_route(&mut self, ctx: &mut AlgoCtx<'_, '_>) -> bool {
        let Some(shown) = self.shown.take() else { return false };
        let node = ctx.world.branch(shown.node);
        for head in &shown.heads {
            let mut line = head.clone();
            if line.ends_with_via() {
                let via = line.via().clone_item();
                line.remove_via();
                ctx.world.add_via(node, via);
            }
            ctx.world.add_line(node, &mut line, false);
        }
        self.strands = shown.order.iter().map(|&strand| self.strands[strand].clone()).collect();
        let ends = shown.heads.iter().map(Line::clast_point).collect();
        let from = if shown.aim == Aim::Vias { From::Scattered(ends) } else { From::Flush { frame: shown.end, ends } };
        self.push_stop(ctx.world, node, from);
        (self.posture, self.placing_via) = (0, false);
        shown.aim == Aim::Targets && self.commit_placement(ctx)
    }

    pub fn unfix_route(&mut self, ctx: &mut AlgoCtx<'_, '_>) -> Option<V2> {
        if self.stops.len() < 2 {
            return None;
        }
        self.drop_shown(ctx.world);
        let undone = self.stops.pop()?;
        self.layer = self.stop().layer;
        Some(match undone.from {
            From::Flush { frame, .. } => frame.origin,
            From::Scattered(ends) => ends[ends.len() / 2],
        })
    }

    pub fn commit_placement(&mut self, ctx: &mut AlgoCtx<'_, '_>) -> bool {
        self.shown = None;
        let node = self.stop().node;
        if node != World::ROOT {
            commit_routing(ctx.world, node);
        }
        node != World::ROOT
    }

    pub fn abort_placement(&mut self, ctx: &mut AlgoCtx<'_, '_>) -> bool {
        self.shown = None;
        ctx.world.kill_children(World::ROOT);
        true
    }

    pub fn has_placed_anything(&self) -> bool {
        self.stops.len() > 1
    }

    pub fn toggle_via(&mut self, enabled: bool) -> bool {
        self.placing_via = enabled;
        true
    }

    pub fn is_placing_via(&self) -> bool {
        self.placing_via
    }

    pub fn set_layer(&mut self, layer: i32) -> bool {
        let from_pads = matches!(&self.stop().from, From::Scattered(_));
        let reaches = self.stops.len() > 1 || self.strands.iter().all(|strand| strand.layers.overlaps_layer(layer));
        if from_pads && reaches {
            self.layer = layer;
            self.stops.last_mut().expect("a ribbon starts at its pads").layer = layer;
        }
        from_pads && reaches
    }

    pub fn flip_posture(&mut self) {
        self.posture += 1;
    }

    pub fn traces(&self) -> ItemSet {
        let mut traces = ItemSet::new();
        self.shown.iter().flat_map(|shown| &shown.heads).for_each(|head| traces.add_line(head));
        traces
    }

    pub fn current_end(&self) -> V2 {
        self.shown.as_ref().map_or(self.cursor, |shown| shown.end.origin)
    }

    pub fn current_start(&self) -> V2 {
        match &self.stop().from {
            From::Flush { frame, .. } => frame.origin,
            From::Scattered(anchors) => anchors[anchors.len() / 2],
        }
    }

    pub fn current_nets(&self) -> Vec<NetHandle> {
        self.strands.iter().map(|strand| strand.net).collect()
    }

    pub fn current_layer(&self) -> i32 {
        self.layer
    }

    pub fn current_node(&self) -> NodeId {
        self.shown.as_ref().map_or_else(|| self.stop().node, |shown| shown.node)
    }
}
