use crate::geom::V2;

use super::frame::{fan, Fan, Frame, Heading, Lanes};

const LEAST_APART: f64 = 0.25;

#[derive(Clone, Debug)]
pub(super) struct Spacing {
    pub(super) gaps: Vec<i32>,
    pub(super) lanes: Lanes,
}

impl Spacing {
    fn new(gaps: Vec<i32>) -> Spacing {
        Spacing { lanes: Lanes::new(&gaps), gaps }
    }

    pub(super) fn half_width(&self) -> f64 {
        self.gaps.iter().map(|gap| f64::from(*gap)).sum::<f64>() / 2.0
    }
}

#[derive(Clone, Debug)]
pub(super) struct Exit {
    pub(super) frame: Frame,
    pub(super) order: Vec<usize>,
    pub(super) spacing: Spacing,
    pub(super) strands: Vec<Vec<V2>>,
    pub(super) bent: usize,
    depth: i64,
}

impl Exit {
    fn fanned(frame: Frame, order: Vec<usize>, anchors: &[V2], spacing: Spacing) -> Exit {
        let Fan { strands, depth } = fan(&frame, anchors, &spacing.gaps, &spacing.lanes);
        let bent = strands.iter().map(|strand| strand.len().saturating_sub(2)).max().unwrap_or(0);
        Exit { frame, order, spacing, strands, bent, depth }
    }

    pub(super) fn flush(frame: Frame, ends: &[V2], gap: impl Fn(usize, usize) -> i32) -> Exit {
        let spacing = Spacing::new((1..ends.len()).map(|lane| gap(lane - 1, lane)).collect());
        Exit { frame, order: (0..ends.len()).collect(), spacing, strands: ends.iter().map(|end| vec![*end]).collect(), bent: 0, depth: 0 }
    }

    pub(super) fn mouth(&self) -> V2 {
        self.frame.point(self.depth, 0)
    }

    pub(super) fn depth_length(&self) -> f64 {
        self.depth as f64 * self.frame.heading.step_length()
    }
}

pub(super) fn exits(points: &[V2], gap: impl Fn(usize, usize) -> i32) -> Vec<Exit> {
    let leaving = |heading: Heading| {
        let flat = Frame { origin: points[0], heading };
        let mut order: Vec<usize> = (0..points.len()).collect();
        order.sort_by_key(|&index| (flat.aside(points[index]), index));
        let gaps: Vec<i32> = order.windows(2).map(|pair| gap(pair[0], pair[1])).collect();
        let aside = |index: usize| flat.aside(points[index]);
        let told_apart = order.windows(2).zip(&gaps).all(|(pair, gap)| (aside(pair[1]) - aside(pair[0])) as f64 * heading.step_length() >= f64::from(*gap) * LEAST_APART);
        told_apart.then(|| {
            let anchors: Vec<V2> = order.iter().map(|&index| points[index]).collect();
            let middle = (aside(order[0]) + aside(order[order.len() - 1])) / 2;
            let frame = Frame { origin: flat.point(0, middle), heading };
            Exit::fanned(frame, order, &anchors, Spacing::new(gaps))
        })
    };
    Heading::all().filter_map(leaving).collect()
}

pub(super) struct ViaSpacing {
    pub(super) beside_lane: i32,
    pub(super) between_vias: i32,
}

pub(super) fn via_bank(at: V2, arriving: Heading, count: usize, gap: impl Fn(usize, usize) -> i32, vias: impl Fn(usize, usize) -> ViaSpacing) -> Option<Exit> {
    let frame = Frame { origin: at, heading: arriving.turned(4) };
    let order: Vec<usize> = (0..count).rev().collect();
    let gaps: Vec<i32> = order.windows(2).map(|pair| gap(pair[0], pair[1])).collect();
    let needs: Vec<ViaSpacing> = order.windows(2).map(|pair| vias(pair[0], pair[1])).collect();
    let mut aside = vec![0i64];
    for (need, gap) in needs.iter().zip(&gaps) {
        aside.push(aside[aside.len() - 1] + frame.steps_for(f64::from(need.beside_lane.max(*gap))));
    }
    let middle = aside[aside.len() - 1] / 2;
    let length = frame.heading.step_length();
    let back = |need: &ViaSpacing, apart: i64| (f64::from(need.between_vias).powi(2) - (apart as f64 * length).powi(2)).max(0.0).sqrt();
    let row = frame.steps_for(needs.iter().zip(aside.windows(2)).map(|(need, pair)| back(need, pair[1] - pair[0])).fold(0.0, f64::max));
    let anchors: Vec<V2> = aside.iter().enumerate().map(|(lane, aside)| frame.point(-(lane as i64 % 2) * row, aside - middle)).collect();
    let apart = |a: usize, b: usize| f64::from(anchors[a].x - anchors[b].x).hypot(f64::from(anchors[a].y - anchors[b].y)) + 1.0 >= f64::from(vias(order[a], order[b]).between_vias);
    let legal = (0..count).all(|a| (a + 1..count.min(a + 5)).all(|b| apart(a, b)));
    legal.then(|| Exit::fanned(frame, order, &anchors, Spacing::new(gaps)))
}

pub(super) fn swapped(order: &[usize], wanted: &[usize]) -> usize {
    let mut place = vec![0; wanted.len()];
    wanted.iter().enumerate().for_each(|(at, strand)| place[*strand] = at);
    let mut longest: Vec<usize> = Vec::new();
    for at in order.iter().map(|strand| place[*strand]) {
        let slot = longest.partition_point(|last| *last < at);
        match longest.get_mut(slot) {
            Some(last) => *last = at,
            None => longest.push(at),
        }
    }
    order.len() - longest.len()
}
