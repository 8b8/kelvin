use crate::geom::V2;

use super::super::maze::{Field, FREE, TAKEN};
use super::super::pns_algo_base::AlgoCtx;
use super::super::pns_node::World;
use super::frame::{Frame, Heading, Lanes};
use super::loom::Loom;
use super::{Aim, From, Plan, RibbonPlacer, Shown};

const EFFORT: usize = 400_000;
const RETREATS: i32 = 4;

fn turns(path: &[V2], leaving: Heading) -> Vec<u8> {
    let mut came = leaving;
    let step = |pair: &[V2]| {
        let heading = Heading::nearest(pair[1], pair[0]);
        let turn = (heading.index() + 12 - came.index()) % 8;
        came = heading;
        turn as u8
    };
    path.windows(2).rev().map(step).collect()
}

fn back_along(path: &[V2], mut distance: f64) -> Option<V2> {
    for side in path.windows(2).rev() {
        let (dx, dy) = (f64::from(side[0].x - side[1].x), f64::from(side[0].y - side[1].y));
        let length = dx.hypot(dy);
        if length > distance {
            return Some(side[1] + V2::new((dx * distance / length) as i32, (dy * distance / length) as i32));
        }
        distance -= length;
    }
    None
}

impl RibbonPlacer {
    pub(super) fn gathering(&self, ctx: &mut AlgoCtx<'_, '_>, loom: &mut Loom, mut to: V2) -> Option<Shown> {
        let width: i32 = (1..self.strands.len()).map(|strand| self.gap(ctx.world, strand - 1, strand)).sum();
        for retreat in 0..RETREATS {
            let (plan, spine) = self.gathered(ctx.world, loom, to)?;
            if let Some(shown) = plan.and_then(|plan| self.threaded(ctx, loom, &plan)) {
                return Some(shown);
            }
            to = back_along(&spine, f64::from(width << retreat))?;
        }
        None
    }

    fn gathered(&self, world: &World<'_>, loom: &Loom, to: V2) -> Option<(Option<Plan>, Vec<V2>)> {
        let origin = loom.grid.nearest(to)?;
        let starts = self.starts();
        let open: Vec<u8> = loom.sheet.iter().map(|cell| if *cell == FREE { FREE } else { TAKEN }).collect();
        let drops = vec![false; open.len()];
        let mut tree = Field::new(loom.grid.clone(), vec![open], drops, origin, |_| true, (starts[starts.len() / 2], 0))?;
        let mut home = |strand: usize| {
            let doors: Vec<V2> = Heading::all().filter_map(|leaving| loom.door(strand, starts[strand], leaving)).collect();
            let mut points = tree.way_from_any(&doors, EFFORT)?;
            points.insert(0, starts[strand]);
            Some(points)
        };
        let paths: Vec<Vec<V2>> = (0..starts.len()).map(&mut home).collect::<Option<_>>()?;
        let arrivals = paths.iter().filter(|path| path.len() > 1).map(|path| Heading::nearest(path[path.len() - 2], path[path.len() - 1]));
        let mut arriving = [0usize; 8];
        arrivals.for_each(|heading| arriving[heading.index()] += 1);
        let heading = Heading::all().max_by_key(|heading| arriving[heading.index()])?;
        let mut order: Vec<usize> = (0..paths.len()).collect();
        if matches!(self.stop().from, From::Scattered(_)) && self.stops.len() == 1 {
            let on_grid = |path: &Vec<V2>| loom.grid.on(path).into_iter().map(|cell| loom.grid.at(cell)).collect::<Vec<V2>>();
            order.sort_by_cached_key(|strand| std::cmp::Reverse(turns(&on_grid(&paths[*strand]), heading.turned(4))));
        }
        let gaps: Vec<i32> = order.windows(2).map(|pair| self.gap(world, pair[0], pair[1])).collect();
        let lanes = Lanes::new(&gaps);
        let front = Frame { origin, heading };
        let wanted: Vec<i64> = (0..order.len()).map(|lane| lanes.aside(lane, heading)).collect();
        let spine = paths[order[order.len() / 2]].clone();
        let Some(slots) = self.slots(world, loom, &front, (&order, &gaps), &wanted, |_| (i64::MIN, i64::MAX)) else { return Some((None, spine)) };
        let course = |(strand, slot): (&usize, &i64)| {
            let mut path = paths[*strand].clone();
            path.pop();
            path.push(front.point(0, *slot));
            path
        };
        Some((Some(Plan { paths: order.iter().zip(&slots).map(course).collect(), order, end: front, flush: false, aim: Aim::Cursor }), spine))
    }
}
