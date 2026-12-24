use std::collections::BTreeMap;

use crate::geom::V2;

use super::lattice::Block;
use super::problem::{Pin, Problem, SURFACE, Want, apart};

const NEIGHBOURS: usize = 2;

fn axis(mut values: Vec<i32>, near: i32) -> Vec<i32> {
    values.sort_unstable();
    values.dedup_by(|next, kept| *next - *kept <= near);
    let mids: Vec<i32> = values.windows(2).map(|pair| pair[0] + (pair[1] - pair[0]) / 2).collect();
    let outer = match values[..] {
        [first, second, .., before, last] => vec![first - (second - first) / 2, last + (last - before) / 2],
        _ => Vec::new(),
    };
    values.extend(mids.into_iter().chain(outer));
    values.sort_unstable();
    values.dedup();
    values
}

fn around(lines: &[i32], at: i32) -> &[i32] {
    let middle = lines.partition_point(|&line| line < at);
    &lines[middle.saturating_sub(NEIGHBOURS)..(middle + NEIGHBOURS + 1).min(lines.len())]
}

struct Ground<'a> {
    problem: &'a Problem,
    pads: Vec<Block>,
    xs: Vec<i32>,
    ys: Vec<i32>,
    middle: V2,
}

impl Ground<'_> {
    fn choices(&self, pin: &Pin) -> Vec<V2> {
        let rules = &self.problem.rules;
        let ring = f64::from(rules.via / 2);
        let reach = pin.outline.bounds().grown(2 * self.problem.pitch);
        let foreign = |block: &&Block| block.net != pin.net && block.outline.bounds().meets(reach);
        let walls: Vec<(&Block, bool, bool)> = self.pads.iter().filter(foreign).map(|block| (block, true, true))
            .chain(self.problem.walls.iter().filter(|wall| foreign(&&wall.block)).map(|wall| (&wall.block, wall.layers >> SURFACE & 1 == 1, wall.vias)))
            .collect();
        let fits = |at: V2| {
            walls.iter().all(|(block, surface, vias)| {
                (!vias || block.outline.distance(at, at) >= ring + f64::from(block.gap))
                    && (!surface || block.outline.distance(pin.at, at) >= f64::from(block.gap + rules.width / 2))
            })
        };
        let outward = |at: V2| i64::from((at.x - pin.at.x).signum() * (pin.at.x - self.middle.x).signum() + (at.y - pin.at.y).signum() * (pin.at.y - self.middle.y).signum());
        let beside = around(&self.ys, pin.at.y).iter().flat_map(|&y| around(&self.xs, pin.at.x).iter().map(move |&x| V2::new(x, y)));
        let mut found: Vec<(i64, V2)> = beside
            .filter(|&at| pin.outline.distance(at, at) >= ring)
            .map(|at| (apart(at, pin.at) as i64 / i64::from(self.problem.pitch / 16) * 16 - outward(at), at))
            .collect();
        if rules.via_in_pad {
            found.push((i64::MIN, pin.at));
        }
        found.sort_by_key(|&(cost, at)| (cost, at.y, at.x));
        found.into_iter().map(|(_, at)| at).filter(|&at| fits(at)).collect()
    }
}

struct Taken<'a> {
    problem: &'a Problem,
    by: BTreeMap<(i32, i32), usize>,
}

impl Taken<'_> {
    fn rivals(&self, pin: usize, at: V2) -> Vec<usize> {
        let step = self.problem.rules.via_step();
        let row = self.by.range((at.y - step, i32::MIN)..=(at.y + step, i32::MAX));
        row.filter(|&(&(y, x), &other)| other != pin && apart(V2::new(x, y), at) < f64::from(step)).map(|(_, &other)| other).collect()
    }
}

fn seat(pin: usize, choices: &[Vec<V2>], seats: &mut [Option<V2>], taken: &mut Taken, tried: &mut Vec<(usize, V2)>) -> bool {
    for &at in &choices[pin] {
        if tried.contains(&(pin, at)) {
            continue;
        }
        tried.push((pin, at));
        let rivals = taken.rivals(pin, at);
        let [rival] = rivals[..] else {
            if rivals.is_empty() {
                taken.by.insert((at.y, at.x), pin);
                seats[pin] = Some(at);
                return true;
            }
            continue;
        };
        let held = seats[rival].take().expect("a rival has a seat");
        taken.by.remove(&(held.y, held.x));
        taken.by.insert((at.y, at.x), pin);
        seats[pin] = Some(at);
        if seat(rival, choices, seats, taken, tried) {
            return true;
        }
        taken.by.remove(&(at.y, at.x));
        taken.by.insert((held.y, held.x), rival);
        seats[rival] = Some(held);
        seats[pin] = None;
    }
    false
}

/// Gives each pin that leaves or needs a plane a place for its via, all together: a pin moves over when another has no other place.
pub(crate) fn assign(problem: &Problem) -> Vec<Option<V2>> {
    let near = problem.pitch / 10;
    let ground = Ground {
        problem,
        pads: problem.pins.iter().map(|pin| problem.pad_block(pin)).collect(),
        xs: axis(problem.pins.iter().map(|pin| pin.at.x).collect(), near),
        ys: axis(problem.pins.iter().map(|pin| pin.at.y).collect(), near),
        middle: problem.middle(),
    };
    let choices: Vec<Vec<V2>> = problem.pins.iter().map(|pin| if pin.want == Want::Nothing { Vec::new() } else { ground.choices(pin) }).collect();
    let mut seats = vec![None; choices.len()];
    let mut taken = Taken { problem, by: BTreeMap::new() };
    for pin in 0..choices.len() {
        seat(pin, &choices, &mut seats, &mut taken, &mut Vec::new());
    }
    seats
}
