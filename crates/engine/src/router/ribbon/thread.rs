use crate::geom::V2;

use super::super::maze::Crowd;
use super::super::pns_algo_base::AlgoCtx;
use super::super::pns_item::{ItemRef, ANY_T};
use super::super::pns_line::Line;
use super::super::pns_link_holder::LinkHolder;
use super::super::pns_node::{NodeId, World};
use super::super::pns_optimizer::{Optimizer, MERGE_SEGMENTS};
use super::super::pns_segment::Segment;
use super::super::pns_walkaround::{WalkPolicy, Walkaround, WalkaroundStatus};
use super::loom::{owner, Loom};
use super::{Aim, Plan, RibbonPlacer, Shown};

const STRETCH: f64 = 1.5;
const HELD: i32 = 1_000;
const ROUNDS: usize = 14;
const FIRST_TOLL: u32 = 20;

fn free(world: &World<'_>, node: NodeId, line: &Line) -> bool {
    world.check_colliding(node, ItemRef::from(line), ANY_T).is_none()
}

fn around(ctx: &AlgoCtx<'_, '_>, node: NodeId, line: Line) -> Line {
    if free(ctx.world, node, &line) {
        return line;
    }
    let mut walkaround = Walkaround::new(node, ctx.settings);
    walkaround.set_allowed_policies(&[WalkPolicy::Shortest]);
    walkaround.set_length_limit(true, STRETCH);
    let mut result = walkaround.route(ctx.world, ctx.settings, &line);
    let shortest = WalkPolicy::Shortest as usize;
    if result.status[shortest] == WalkaroundStatus::Done { std::mem::take(&mut result.lines[shortest]) } else { line }
}

impl RibbonPlacer {
    pub(super) fn threaded(&self, ctx: &mut AlgoCtx<'_, '_>, loom: &mut Loom, plan: &Plan) -> Option<Shown> {
        let paths = self.thread(ctx.world, loom, plan)?;
        let threaded = Plan { order: plan.order.clone(), paths: self.tidied(ctx, plan, &paths), end: plan.end, flush: plan.flush, aim: plan.aim };
        let heads = self.clear(ctx.world, self.stop().node, &threaded, ANY_T)?;
        Some(Shown::new(threaded, None, self.stop().node, heads))
    }

    fn zone(&self, world: &World<'_>, plan: &Plan, lane: usize, path: &[V2]) -> Vec<Vec<V2>> {
        let line = self.line(plan.order[lane], path);
        let beside = plan.order[if lane == 0 { 1 } else { lane - 1 }];
        let clearance = self.gap(world, plan.order[lane], beside) - (line.width() + self.strands[beside].size.width) / 2;
        let sides = (0..line.line.segment_count()).map(|index| Segment::from_line(world, &line, line.line.csegment(index)));
        sides.map(|side| side.hull(clearance, self.strands[beside].size.width).cpoints().to_vec()).collect()
    }

    fn stubbed(&self, world: &World<'_>, loom: &Loom, plan: &Plan) -> (Vec<u8>, Vec<V2>) {
        let mut sheet = loom.sheet.clone();
        let (step_x, step_y) = plan.end.heading.step();
        let back = V2::new(step_x as i32 * loom.back, step_y as i32 * loom.back);
        let stubs = plan.paths.iter().enumerate().map(|(lane, path)| {
            let end = path[path.len() - 1];
            let stub = Some(end - back).filter(|stub| plan.aim == Aim::Cursor && self.is_free(world, plan.order[lane], &[end, *stub]));
            for outline in self.zone(world, plan, lane, &[end, stub.unwrap_or(end + V2::new(HELD, 0))]) {
                loom.grid.cover(&mut sheet, &outline, owner(plan.order[lane]));
            }
            stub.unwrap_or(end)
        });
        let stubs = stubs.collect();
        (sheet, stubs)
    }

    fn thread(&self, world: &World<'_>, loom: &mut Loom, plan: &Plan) -> Option<Vec<Vec<V2>>> {
        let count = plan.order.len();
        let (sheet, stubs) = self.stubbed(world, loom, plan);
        let (mut crowded, mut disputed) = (vec![0u8; sheet.len()], vec![0u16; sheet.len()]);
        let mut laid: Vec<(Vec<V2>, Vec<usize>)> = vec![Default::default(); count];
        let mut toll = FIRST_TOLL;
        for round in 0..ROUNDS {
            let mut crossed = false;
            for lane in 0..count {
                let (path, zone) = &laid[lane];
                if round > 0 && !loom.grid.on(path).iter().any(|cell| crowded[*cell] > 1) {
                    continue;
                }
                zone.iter().for_each(|cell| crowded[*cell] -= 1);
                let course = &plan.paths[lane];
                let crowd = Crowd { sheet: &sheet, crowded: &crowded, toll, disputed: &disputed };
                let mut path = loom.search.path(&loom.grid, &crowd, owner(plan.order[lane]), course[0], stubs[lane], course)?;
                let mut zone = Vec::new();
                self.zone(world, plan, lane, &path).iter().for_each(|outline| loom.grid.inside(outline, |cells| zone.extend(cells)));
                zone.sort_unstable();
                zone.dedup();
                for cell in loom.grid.on(&path).into_iter().filter(|cell| crowded[*cell] > 0) {
                    disputed[cell] += 1;
                    crossed = true;
                }
                zone.iter().for_each(|cell| crowded[*cell] += 1);
                path.push(course[course.len() - 1]);
                laid[lane] = (path, zone);
            }
            if !crossed {
                return Some(laid.into_iter().map(|(path, _)| path).collect());
            }
            toll = toll * 3 / 2;
        }
        None
    }

    fn tidied(&self, ctx: &mut AlgoCtx<'_, '_>, plan: &Plan, paths: &[Vec<V2>]) -> Vec<Vec<V2>> {
        let node = ctx.world.branch(self.stop().node);
        let mut laid: Vec<Line> = paths.iter().enumerate().map(|(lane, path)| self.line(plan.order[lane], path)).collect();
        laid.iter_mut().for_each(|line| ctx.world.add_line(node, line, false));
        for line in &mut laid {
            ctx.world.remove_line(node, line);
            line.clear_links();
            *line = around(ctx, node, std::mem::take(line));
            let mut tidy = line.clone();
            Optimizer::optimize_line(&mut tidy, MERGE_SEGMENTS, ctx.world, node, ctx.settings.get_corner_mode(), V2::ZERO);
            if free(ctx.world, node, &tidy) {
                *line = tidy;
            }
            ctx.world.add_line(node, line, false);
        }
        ctx.world.delete_node(node);
        laid.iter().map(|line| line.line.cpoints().to_vec()).collect()
    }
}
