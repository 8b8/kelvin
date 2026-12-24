use crate::geom::V2;

use super::augment::{Most, most};
use super::field::Field;
use super::problem::{Problem, SURFACE, Want};
use super::search::{Path, Search};
use super::sites;

const ROUNDS: usize = 6;
const UNTANGLES: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Way {
    /// The pin wants nothing.
    Rest,
    /// A via and nothing more: the plane is below.
    Plane { via: V2 },
    /// A path from the pad on the surface, or from the via on another layer, to the edge of the escape area.
    Out { layer: usize, via: Option<V2>, path: Vec<V2> },
    /// No place for a via that the pin needs.
    NoSite,
    /// Behind a full cut.
    Shut,
}

impl Way {
    pub(crate) fn via(&self) -> Option<V2> {
        match self {
            Way::Plane { via } => Some(*via),
            Way::Out { via, .. } => *via,
            _ => None,
        }
    }
}

/// The places that are full, and how many pins are behind them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Full {
    pub(crate) pins: usize,
    pub(crate) room: usize,
    pub(crate) cut: Vec<(usize, V2)>,
}

pub(crate) struct Solution {
    pub(crate) ways: Vec<Way>,
    pub(crate) full: Option<Full>,
    pub(crate) crossings: usize,
}

struct Round {
    field: Field,
    most: Most,
    crossings: usize,
}

fn leaves(field: &Field, path: &Path) -> usize {
    field.layer_of(path[0] as usize)
}

fn round(problem: &Problem, seats: &[Option<V2>], dives: &[Option<V2>], before: Option<&Round>) -> Round {
    let field = Field::new(problem, seats, dives);
    let starts: Vec<Vec<usize>> = (0..problem.pins.len()).map(|pin| field.starts(problem, pin, seats[pin].filter(|_| dives[pin].is_some()))).collect();
    let keep = |path: &Option<Path>| path.clone().filter(|path| field.allows(path));
    let kept = before.map_or_else(|| vec![None; problem.pins.len()], |before| before.most.paths.iter().map(keep).collect());
    let mut search = Search::new(problem, &field, &starts, kept);
    search.greedy();
    let mut most = most(&field, &starts, &search.paths);
    let mut search = Search::new(problem, &field, &starts, most.paths);
    search.improve();
    for _ in 0..UNTANGLES {
        if !search.uncross() {
            break;
        }
        search.improve();
    }
    let crossings = search.crossings();
    most.paths = std::mem::take(&mut search.paths);
    drop(search);
    Round { field, most, crossings }
}

fn escaped(round: &Round) -> usize {
    round.most.paths.iter().flatten().count()
}

/// Solves the escape of every pin of one chip together.
pub(crate) fn solve(problem: &Problem) -> Solution {
    let seats = sites::assign(problem);
    let mut dives = seats.clone();
    let mut best = round(problem, &seats, &dives, None);
    for _ in 0..ROUNDS {
        let mut freed = false;
        for (pin, path) in best.most.paths.iter().enumerate() {
            if path.as_ref().is_some_and(|path| leaves(&best.field, path) == SURFACE) && dives[pin].take().is_some() {
                freed = true;
            }
        }
        if !freed {
            break;
        }
        let next = round(problem, &seats, &dives, Some(&best));
        if escaped(&next) < escaped(&best) {
            break;
        }
        best = next;
    }
    let ways = problem.pins.iter().enumerate().map(|(pin, data)| way(&best, data.want, seats[pin], pin)).collect();
    let full = (!best.most.behind.is_empty()).then(|| Full {
        pins: best.most.behind.len(),
        room: best.most.cut.len(),
        cut: best.most.cut.iter().map(|&node| (best.field.layer_of(node), best.field.at(node))).collect(),
    });
    Solution { ways, full, crossings: best.crossings }
}

fn way(round: &Round, want: Want, seat: Option<V2>, pin: usize) -> Way {
    match want {
        Want::Nothing => Way::Rest,
        Want::Plane => seat.map_or(Way::NoSite, |via| Way::Plane { via }),
        Want::Leave { .. } => match &round.most.paths[pin] {
            Some(path) => {
                let layer = leaves(&round.field, path);
                let points = path.iter().map(|&node| round.field.at(node as usize)).collect();
                Way::Out { layer, via: seat.filter(|_| layer != SURFACE), path: points }
            }
            None if seat.is_none() => Way::NoSite,
            None => Way::Shut,
        },
    }
}
