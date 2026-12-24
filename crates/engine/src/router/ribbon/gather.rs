use crate::geom::V2;

use super::super::maze::{Field, Patience};
use super::super::pns_node::World;
use super::frame::{Frame, Heading, Lanes};
use super::loom::Loom;
use super::{Aim, From, Plan, RibbonPlacer};

const EFFORT: usize = 400_000;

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

impl RibbonPlacer {
    pub(super) fn gathered(&self, world: &World<'_>, loom: &Loom, to: V2) -> Option<Plan> {
        let origin = loom.grid.nearest(to)?;
        let starts = self.starts();
        let cells = loom.sheet.len();
        let mut tree = Field::new(loom.grid.clone(), vec![loom.sheet.clone()], vec![false; cells], origin, |_| true, (starts[starts.len() / 2], 0))?;
        let paths: Vec<Vec<V2>> = starts.iter().map(|start| tree.way_home(*start, 0, EFFORT, &Patience::default()).and_then(|mut legs| legs.pop()).map(|leg| leg.points)).collect::<Option<_>>()?;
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
        let slots = self.slots(world, loom, &front, (&order, &gaps), &wanted, |_| (i64::MIN, i64::MAX))?;
        let course = |(strand, slot): (&usize, &i64)| {
            let mut path = paths[*strand].clone();
            path.pop();
            path.push(front.point(0, *slot));
            path
        };
        Some(Plan { paths: order.iter().zip(&slots).map(course).collect(), order, end: front, flush: false, aim: Aim::Cursor })
    }
}
