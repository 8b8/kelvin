use crate::geom::V2;

use super::cells::Cells;
use super::lattice::Block;
use super::outline::{Bounds, segment_to_segment};
use super::problem::{Problem, SURFACE, apart};
use super::solve::Way;

const PASSES: usize = 4;
const SHORTEST_CUT: i32 = 20_000;

struct Layer {
    blocks: Vec<Block>,
    fixed: Cells,
    tracks: Cells,
}

struct Bench<'a> {
    problem: &'a Problem,
    layers: Vec<Layer>,
    lines: Vec<Option<(usize, Vec<V2>)>>,
}

fn span(a: V2, b: V2) -> Bounds {
    Bounds::of([a, b]).expect("two points")
}

impl Bench<'_> {
    fn new<'a>(problem: &'a Problem, ways: &[Way]) -> Bench<'a> {
        let cells = || Cells::new(problem.pitch);
        let mut layers: Vec<Layer> = (0..problem.layers()).map(|_| Layer { blocks: Vec::new(), fixed: cells(), tracks: cells() }).collect();
        let mut add = |layer: usize, block: Block| {
            let Layer { blocks, fixed, .. } = &mut layers[layer];
            fixed.put(block.outline.bounds().grown(block.gap + problem.widths[layer]), blocks.len() as u32);
            blocks.push(block);
        };
        for wall in &problem.walls {
            (0..problem.layers()).filter(|layer| wall.layers >> layer & 1 == 1).for_each(|layer| add(layer, wall.block.clone()));
        }
        for (pin, way) in problem.pins.iter().zip(ways) {
            add(SURFACE, problem.pad_block(pin));
            if let Some(at) = way.via() {
                (0..problem.layers()).for_each(|layer| add(layer, problem.via_block(pin, at)));
                add(SURFACE, problem.stub_block(pin, at));
            }
        }
        let lines = ways.iter().map(|way| if let Way::Out { layer, path, .. } = way { Some((*layer, straight(path))) } else { None }).collect();
        let mut bench = Bench { problem, layers, lines };
        (0..ways.len()).for_each(|pin| bench.index(pin));
        bench
    }

    fn index(&mut self, pin: usize) {
        if let Some((layer, line)) = &self.lines[pin] {
            for pair in line.windows(2) {
                self.layers[*layer].tracks.put(span(pair[0], pair[1]), pin as u32);
            }
        }
    }

    fn clear(&self, pin: usize, layer: usize, a: V2, b: V2) -> bool {
        let rules = &self.problem.rules;
        let own = &self.problem.pins[pin];
        let gap = self.problem.gap(own);
        let here = &self.layers[layer];
        let width = self.problem.widths[layer];
        let step = |other: usize| f64::from(width + gap.max(self.problem.pins[other].gap));
        let half = f64::from(self.problem.widths[layer]) / 2.0;
        let solid = here.fixed.near(span(a, b)).all(|block| {
            let block = &here.blocks[block as usize];
            block.net == own.net || block.outline.distance(a, b) >= f64::from(block.gap.max(own.gap)) + half
        });
        solid && here.tracks.near(span(a, b).grown(width + rules.clearance + self.problem.slack())).all(|other| {
            let other = other as usize;
            other == pin || self.lines[other].as_ref().is_none_or(|(_, line)| line.windows(2).all(|pair| segment_to_segment(a, b, pair[0], pair[1]) >= step(other)))
        })
    }

    /// How far a stretch of track is too close to copper beside it, as the shift that would clear it.
    fn shortfall(&self, pin: usize, layer: usize, a: V2, b: V2) -> Option<V2> {
        let own = &self.problem.pins[pin];
        let half = f64::from(self.problem.widths[layer]) / 2.0;
        let here = &self.layers[layer];
        let near = here.fixed.near(span(a, b)).map(|block| &here.blocks[block as usize]).filter(|block| block.net != own.net);
        let missing = near.map(|block| (f64::from(block.gap.max(own.gap)) + half - block.outline.distance(a, b), block)).max_by(|one, other| one.0.total_cmp(&other.0));
        let (missing, block) = missing.filter(|&(missing, _)| missing > 0.0 && missing <= f64::from(self.problem.slack()) + 1.0)?;
        let Bounds { low, high } = block.outline.bounds();
        let by = missing.ceil() as i32;
        let away = |here: i32, low: i32, high: i32| if 2 * i64::from(here) > i64::from(low) + i64::from(high) { by } else { -by };
        Some(if a.x == b.x { V2::new(away(a.x, low.x, high.x), 0) } else { V2::new(0, away(a.y, low.y, high.y)) })
    }

    /// Shifts each straight stretch that is a little too close to copper beside it.
    fn nudge(&mut self, pin: usize) {
        let Some((layer, line)) = self.lines[pin].clone() else { return };
        for index in 0..line.len() - 1 {
            let Some((_, line)) = &self.lines[pin] else { return };
            let Some(by) = self.shortfall(pin, layer, line[index], line[index + 1]) else { continue };
            let mut moved = line.clone();
            moved[index] = moved[index] + by;
            moved[index + 1] = moved[index + 1] + by;
            let touched = index.saturating_sub(1)..(index + 3).min(moved.len());
            if moved[touched].windows(2).all(|pair| self.clear(pin, layer, pair[0], pair[1])) {
                self.lines[pin] = Some((layer, moved));
                self.index(pin);
            }
        }
    }

    /// Cuts the corner at `index` as far as the copper around it lets it.
    fn cut(&mut self, pin: usize, index: usize) -> bool {
        let Some((layer, line)) = &self.lines[pin] else { return false };
        let layer = *layer;
        let (before, corner, after) = (line[index - 1], line[index], line[index + 1]);
        let last = line.len() - 1;
        let room = |end: V2, shared: bool| if shared { apart(end, corner) / 2.0 } else { apart(end, corner) };
        let most = room(before, index > 1).min(room(after, index + 1 < last)) as i32;
        let toward = |end: V2, cut: i32| V2::new(corner.x + (end.x - corner.x).signum() * cut, corner.y + (end.y - corner.y).signum() * cut);
        let fits = [most, most / 2, most / 4, most / 8].into_iter().filter(|&cut| cut >= SHORTEST_CUT);
        let Some(cut) = fits.into_iter().find(|&cut| self.clear(pin, layer, toward(before, cut), toward(after, cut))) else { return false };
        let points = [toward(before, cut), toward(after, cut)];
        let (_, line) = self.lines[pin].as_mut().expect("the line was read above");
        line.splice(index..=index, points);
        line.dedup();
        self.index(pin);
        true
    }

    /// Replaces a stretch of the line with one bend where that is shorter, or as long with fewer bends.
    fn pull(&mut self, pin: usize) -> bool {
        let Some((layer, line)) = &self.lines[pin] else { return false };
        let layer = *layer;
        for reach in (2..line.len()).rev() {
            for from in 0..line.len() - reach {
                let (a, b) = (line[from], line[from + reach]);
                let old = length(&line[from..=from + reach]);
                let found = one_bend(a, b).into_iter().find(|new| {
                    let shorter = length(new) + 1.0 < old || length(new) < old + 1.0 && new.len() < reach + 1;
                    shorter && new.windows(2).all(|pair| self.clear(pin, layer, pair[0], pair[1]))
                });
                if let Some(new) = found {
                    let (_, line) = self.lines[pin].as_mut().expect("the line was read above");
                    line.splice(from..=from + reach, new);
                    self.index(pin);
                    return true;
                }
            }
        }
        false
    }
}

fn length(line: &[V2]) -> f64 {
    line.windows(2).map(|pair| apart(pair[0], pair[1])).sum()
}

/// The ways from `a` to `b` with one bend of 45 degrees.
fn one_bend(a: V2, b: V2) -> [Vec<V2>; 2] {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let slant = dx.abs().min(dy.abs());
    let lean = V2::new(slant * dx.signum(), slant * dy.signum());
    [V2::new(a.x + lean.x, a.y + lean.y), V2::new(b.x - lean.x, b.y - lean.y)].map(|bend| straight(&[a, bend, b]))
}

fn square(line: &[V2], index: usize) -> bool {
    let (a, b, c) = (line[index - 1], line[index], line[index + 1]);
    (a.x == b.x && b.y == c.y || a.y == b.y && b.x == c.x) && a != b && b != c
}

/// Leaves out each point between two others on one line.
fn straight(path: &[V2]) -> Vec<V2> {
    let mut line: Vec<V2> = Vec::with_capacity(path.len());
    for &at in path {
        while let [.., a, b] = line[..]
            && i64::from(b.x - a.x) * i64::from(at.y - b.y) == i64::from(b.y - a.y) * i64::from(at.x - b.x)
        {
            line.pop();
        }
        if line.last() != Some(&at) {
            line.push(at);
        }
    }
    line
}

/// The line of each pin that leaves, with its square corners cut at 45 degrees.
pub(crate) fn lines(problem: &Problem, ways: &[Way]) -> Vec<Option<Vec<V2>>> {
    let mut bench = Bench::new(problem, ways);
    (0..ways.len()).for_each(|pin| bench.nudge(pin));
    for _ in 0..PASSES {
        let mut changed = false;
        for pin in 0..ways.len() {
            let mut index = 1;
            while bench.lines[pin].as_ref().is_some_and(|(_, line)| index + 1 < line.len()) {
                let corner = bench.lines[pin].as_ref().is_some_and(|(_, line)| square(line, index));
                let cut = corner && bench.cut(pin, index);
                changed |= cut;
                index += if cut { 2 } else { 1 };
            }
        }
        for pin in 0..ways.len() {
            while bench.pull(pin) {
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    bench.lines.into_iter().map(|line| line.map(|(_, line)| straight(&line))).collect()
}
