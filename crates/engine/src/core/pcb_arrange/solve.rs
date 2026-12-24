use std::f64::consts::TAU;

const STARTS: u64 = 4;
const STEPS_PER_PART: usize = 14_000;
const MOST_STEPS: usize = 420_000;
const GRID: f64 = 0.5;
const FLUSH: f64 = 0.3;
const AWAY: [f64; 2] = [1e6, 1e6];

const HARD: f64 = 60.0;
const SOFT: f64 = 5.0;
const EDGE: f64 = 6.0;
const NEAR: f64 = 4.0;
const CROSSING: f64 = 2.5;
const LONG_SIDE: f64 = 5.0;
const ON_COPPER: f64 = 15.0;
const CELL: f64 = 0.25;
const BESIDE_STEP: f64 = 0.25;
const BESIDE_REACH: f64 = 5.0;
const BESIDE_GAIN: f64 = 0.2;
const BESIDE_ROOM: f64 = 0.4;
const BESIDE_WIRE: f64 = 1.02;
const BESIDE_TRIES: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Rect {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

impl Rect {
    fn turned(self, turns: u8) -> Rect {
        let (a, b) = (turn([self.x1, self.y1], turns), turn([self.x2, self.y2], turns));
        Rect { x1: a[0].min(b[0]), y1: a[1].min(b[1]), x2: a[0].max(b[0]), y2: a[1].max(b[1]) }
    }

    fn at(self, [x, y]: [f64; 2]) -> Rect {
        Rect { x1: self.x1 + x, y1: self.y1 + y, x2: self.x2 + x, y2: self.y2 + y }
    }

    fn overlap(&self, other: &Rect, gap: f64) -> f64 {
        let x = self.x2.min(other.x2) - self.x1.max(other.x1) + gap;
        let y = self.y2.min(other.y2) - self.y1.max(other.y1) + gap;
        if x > 0.0 && y > 0.0 { x.min(y) } else { 0.0 }
    }

    fn side(&self, side: u8) -> f64 {
        [self.y1, self.x1, self.y2, self.x2][usize::from(side)]
    }
}

fn turn([x, y]: [f64; 2], turns: u8) -> [f64; 2] {
    match turns {
        0 => [x, y],
        1 => [y, -x],
        2 => [-x, -y],
        _ => [-y, x],
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Edge {
    None,
    Any,
    Faces(u8),
}

#[derive(Debug, Clone)]
pub(super) struct Block {
    pub rects: Vec<Rect>,
    pub body: Rect,
    pub sides: [bool; 2],
    pub edge: Edge,
    pub pads: Vec<(usize, [f64; 2])>,
    pub busy: bool,
    pub movable: bool,
    pub at: [f64; 2],
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Near {
    pub block: usize,
    pub pad: usize,
    pub host: usize,
    pub host_pad: usize,
}

#[derive(Debug, Clone)]
pub(super) struct Problem {
    pub blocks: Vec<Block>,
    pub weights: Vec<f64>,
    pub near: Vec<Near>,
    pub outline: Vec<Vec<[f64; 2]>>,
    pub margin: f64,
    pub gap: f64,
    pub copper: Option<Copper>,
}

#[derive(Debug, Clone)]
pub(super) struct Copper {
    origin: [f64; 2],
    size: [usize; 2],
    cells: [Vec<u32>; 3],
}

impl Copper {
    pub(super) fn new(outline: &[Vec<[f64; 2]>], strips: &[([bool; 3], [[f64; 2]; 2], f64)]) -> Copper {
        let points = || outline.iter().flatten();
        let origin = [0, 1].map(|axis| points().map(|point| point[axis]).fold(f64::MAX, f64::min));
        let size = [0, 1].map(|axis| ((points().map(|point| point[axis]).fold(f64::MIN, f64::max) - origin[axis]) / CELL).ceil().max(1.0) as usize + 1);
        let mut cells = [(); 3].map(|()| vec![0; size[0] * size[1]]);
        for (levels, [from, to], width) in strips {
            let steps = ((to[0] - from[0]).hypot(to[1] - from[1]) / CELL).ceil().max(1.0) as usize;
            for step in 0..=steps {
                let part = step as f64 / steps as f64;
                let span = [0, 1].map(|axis| {
                    let at = (from[axis] + (to[axis] - from[axis]) * part - origin[axis]) / CELL;
                    let reach = width / 2.0 / CELL;
                    ((at - reach).ceil().max(1.0) as usize, (at + reach).ceil().max(0.0) as usize)
                });
                for y in span[1].0..=span[1].1.min(size[1] - 1) {
                    for x in span[0].0..=span[0].1.min(size[0] - 1) {
                        for level in (0..3).filter(|&level| levels[level]) {
                            cells[level][y * size[0] + x] = 1;
                        }
                    }
                }
            }
        }
        for level in &mut cells {
            for y in 1..size[1] {
                let mut row = 0;
                for x in 0..size[0] {
                    row += level[y * size[0] + x];
                    level[y * size[0] + x] = row + level[(y - 1) * size[0] + x];
                }
            }
        }
        Copper { origin, size, cells }
    }

    fn under(&self, rect: &Rect, sides: [bool; 2]) -> f64 {
        let at = |value: f64, axis: usize| (((value - self.origin[axis]) / CELL).round().max(0.0) as usize).min(self.size[axis] - 1);
        let (x1, y1, x2, y2) = (at(rect.x1, 0), at(rect.y1, 1), at(rect.x2, 0), at(rect.y2, 1));
        let count = |cells: &[u32]| {
            let sum = |x: usize, y: usize| cells[y * self.size[0] + x];
            sum(x2, y2) + sum(x1, y1) - sum(x1, y2) - sum(x2, y1)
        };
        let levels = [sides[0], sides[1], sides[0] && sides[1]];
        f64::from(self.cells.iter().zip(levels).filter(|(_, wanted)| *wanted).map(|(cells, _)| count(cells)).sum::<u32>()) * CELL * CELL
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Seat {
    pub at: [f64; 2],
    pub turns: u8,
}

#[derive(Debug, Clone)]
pub(super) struct Solved {
    pub seats: Vec<Seat>,
    pub left: Vec<usize>,
    pub wire: [f64; 2],
    pub crossings: [usize; 2],
}

struct Shape {
    rects: Vec<Rect>,
    body: Rect,
    pads: Vec<[f64; 2]>,
    face: Option<u8>,
}

type Link = [[f64; 2]; 2];

struct Table<'a> {
    problem: &'a Problem,
    shapes: Vec<[Shape; 4]>,
    nets: Vec<Vec<(usize, usize)>>,
    nets_of: Vec<Vec<usize>>,
    near_of: Vec<Vec<usize>>,
    bounds: Rect,
    boxy: bool,
    short_sides: bool,
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn below(&mut self, count: usize) -> usize {
        (self.next() % count as u64) as usize
    }
}

fn length([a, b]: Link) -> f64 {
    let (x, y) = ((a[0] - b[0]).abs(), (a[1] - b[1]).abs());
    x.max(y) + 0.414 * x.min(y)
}

fn crosses(a: Link, b: Link) -> bool {
    let side = |[p, q]: Link, r: [f64; 2]| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    side(a, b[0]) * side(a, b[1]) < 0.0 && side(b, a[0]) * side(b, a[1]) < 0.0
}

fn inside(outline: &[Vec<[f64; 2]>], [x, y]: [f64; 2]) -> bool {
    outline.iter().flat_map(|ring| ring.iter().zip(ring.iter().cycle().skip(1))).fold(false, |odd, (a, b)| odd != ((a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0]))
}

struct State {
    seats: Vec<Seat>,
    links: Vec<Vec<Link>>,
}

impl<'a> Table<'a> {
    fn new(problem: &'a Problem, favour_short_sides: bool) -> Table<'a> {
        let shapes = problem
            .blocks
            .iter()
            .map(|block| {
                [0, 1, 2, 3].map(|turns| Shape {
                    rects: block.rects.iter().map(|rect| rect.turned(turns)).collect(),
                    body: block.body.turned(turns),
                    pads: block.pads.iter().map(|(_, at)| turn(*at, turns)).collect(),
                    face: if let Edge::Faces(side) = block.edge { Some((side + turns) % 4) } else { None },
                })
            })
            .collect();
        let mut nets = vec![Vec::new(); problem.weights.len()];
        let mut nets_of = vec![Vec::new(); problem.blocks.len()];
        for (index, block) in problem.blocks.iter().enumerate() {
            for (pad, (net, _)) in block.pads.iter().enumerate() {
                nets[*net].push((index, pad));
                if !nets_of[index].contains(net) {
                    nets_of[index].push(*net);
                }
            }
        }
        for nets in &mut nets_of {
            nets.retain(|net| problem.weights[*net] > 0.0);
        }
        let mut near_of = vec![Vec::new(); problem.blocks.len()];
        for (index, near) in problem.near.iter().enumerate() {
            near_of[near.block].push(index);
            near_of[near.host].push(index);
        }
        let points = || problem.outline.iter().flatten();
        let bounds = Rect {
            x1: points().map(|p| p[0]).fold(f64::MAX, f64::min),
            y1: points().map(|p| p[1]).fold(f64::MAX, f64::min),
            x2: points().map(|p| p[0]).fold(f64::MIN, f64::max),
            y2: points().map(|p| p[1]).fold(f64::MIN, f64::max),
        };
        let area: f64 = problem.outline.iter().map(|ring| ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f64>().abs() / 2.0).sum();
        let boxy = problem.outline.len() == 1 && area > 0.93 * (bounds.x2 - bounds.x1) * (bounds.y2 - bounds.y1);
        let edged: f64 = problem.blocks.iter().filter(|block| block.edge != Edge::None).map(|block| (block.body.x2 - block.body.x1).max(block.body.y2 - block.body.y1)).sum();
        let short_sides = favour_short_sides && edged <= (bounds.x2 - bounds.x1).min(bounds.y2 - bounds.y1);
        Table { problem, shapes, nets, nets_of, near_of, bounds, boxy, short_sides }
    }

    fn shape(&self, index: usize, seat: Seat) -> &Shape {
        &self.shapes[index][usize::from(seat.turns)]
    }

    fn pad(&self, seats: &[Seat], (block, pad): (usize, usize)) -> [f64; 2] {
        let seat = seats[block];
        let [x, y] = self.shape(block, seat).pads[pad];
        [x + seat.at[0], y + seat.at[1]]
    }

    fn tree(&self, seats: &[Seat], net: usize) -> Vec<Link> {
        let points: Vec<[f64; 2]> = self.nets[net].iter().map(|&pad| self.pad(seats, pad)).collect();
        if points.len() < 2 {
            return Vec::new();
        }
        let mut best: Vec<(f64, usize)> = points.iter().map(|&point| (length([points[0], point]), 0)).collect();
        let mut done = vec![false; points.len()];
        done[0] = true;
        let mut links = Vec::with_capacity(points.len() - 1);
        for _ in 1..points.len() {
            let next = (0..points.len()).filter(|&at| !done[at]).min_by(|&a, &b| best[a].0.total_cmp(&best[b].0)).expect("a point is left");
            done[next] = true;
            links.push([points[best[next].1], points[next]]);
            for at in 0..points.len() {
                let reach = length([points[next], points[at]]);
                if !done[at] && reach < best[at].0 {
                    best[at] = (reach, next);
                }
            }
        }
        links
    }

    fn state(&self, seats: Vec<Seat>) -> State {
        let links = (0..self.nets.len()).map(|net| if self.problem.weights[net] > 0.0 { self.tree(&seats, net) } else { Vec::new() }).collect();
        State { seats, links }
    }

    fn inset(&self) -> f64 {
        self.problem.margin.min(FLUSH)
    }

    fn outside(&self, index: usize, seat: Seat) -> f64 {
        let shape = self.shape(index, seat);
        let (rect, margin) = match self.problem.blocks[index].edge {
            Edge::None => (shape.rects.first().map_or(shape.body, |rect| *rect), self.problem.margin),
            _ => (shape.body, self.inset()),
        };
        let (rect, bounds) = (rect.at(seat.at), self.bounds);
        let past = (bounds.x1 + margin - rect.x1).max(0.0) + (bounds.y1 + margin - rect.y1).max(0.0) + (rect.x2 - bounds.x2 + margin).max(0.0) + (rect.y2 - bounds.y2 + margin).max(0.0);
        if self.boxy || past > 0.0 {
            return past;
        }
        let (mx, my) = ((rect.x1 + rect.x2) / 2.0, (rect.y1 + rect.y2) / 2.0);
        let points = [[rect.x1, rect.y1], [mx, rect.y1], [rect.x2, rect.y1], [rect.x1, my], [rect.x2, my], [rect.x1, rect.y2], [mx, rect.y2], [rect.x2, rect.y2]];
        points.iter().filter(|point| !inside(&self.problem.outline, **point)).count() as f64 * 0.5
    }

    fn edge(&self, index: usize, seat: Seat) -> f64 {
        let body = self.shape(index, seat).body.at(seat.at);
        let inset = self.inset();
        let from = |side: u8| (body.side(side) - self.bounds.side(side)) * if side < 2 { 1.0 } else { -1.0 } - inset;
        let (wide, high) = (self.bounds.x2 - self.bounds.x1, self.bounds.y2 - self.bounds.y1);
        let long = |side: u8| if self.short_sides && ((side.is_multiple_of(2) && wide > high * 1.1) || (!side.is_multiple_of(2) && high > wide * 1.1)) { LONG_SIDE } else { 0.0 };
        match self.shape(index, seat).face {
            Some(face) => EDGE * from(face).abs() + long(face),
            None => [0, 1, 2, 3].map(|side| EDGE / 3.0 * from(side).abs() + long(side)).into_iter().fold(f64::MAX, f64::min),
        }
    }

    fn violation(&self, seats: &[Seat], index: usize) -> f64 {
        let mut sum = self.outside(index, seats[index]);
        self.clashes(seats, index, 0.0, &mut |depth, _| sum += depth);
        sum
    }

    fn clashes(&self, seats: &[Seat], index: usize, gap: f64, found: &mut dyn FnMut(f64, f64)) {
        let (block, seat) = (&self.problem.blocks[index], seats[index]);
        let mine = &self.shape(index, seat).rects;
        for (other, held) in self.problem.blocks.iter().enumerate() {
            if other == index || !(0..2).any(|side| block.sides[side] && held.sides[side]) {
                continue;
            }
            let room = if gap > 0.0 && (block.busy || held.busy) { gap * 1.5 } else { gap };
            let theirs = &self.shape(other, seats[other]).rects;
            for a in mine {
                let a = a.at(seat.at);
                for b in theirs {
                    let b = b.at(seats[other].at);
                    let soft = a.overlap(&b, room);
                    if soft > 0.0 {
                        found(a.overlap(&b, 0.0), soft);
                    }
                }
            }
        }
    }

    fn seat_cost(&self, seats: &[Seat], index: usize, hard: f64) -> f64 {
        let block = &self.problem.blocks[index];
        let mut cost = 0.0;
        self.clashes(seats, index, self.problem.gap, &mut |deep, soft| cost += hard * (deep + if deep > 0.0 { 0.2 } else { 0.0 }) + SOFT * soft * soft);
        cost += hard * self.outside(index, seats[index]);
        if let (Some(copper), Some(rect)) = (&self.problem.copper, self.shape(index, seats[index]).rects.first()) {
            cost += ON_COPPER * copper.under(&rect.at(seats[index].at), block.sides);
        }
        if block.edge != Edge::None {
            cost += self.edge(index, seats[index]);
        }
        cost
    }

    fn near_cost(&self, seats: &[Seat], index: usize) -> f64 {
        self.near_of[index]
            .iter()
            .map(|&near| {
                let Near { block, pad, host, host_pad } = self.problem.near[near];
                NEAR * length([self.pad(seats, (block, pad)), self.pad(seats, (host, host_pad))])
            })
            .sum()
    }

    fn wire_cost(&self, net: usize, links: &[Link], state: &State, skip: &[usize]) -> f64 {
        let weight = self.problem.weights[net];
        let mut cost = weight * links.iter().map(|link| length(*link)).sum::<f64>();
        if weight < 0.5 {
            return cost;
        }
        for (other, theirs) in state.links.iter().enumerate() {
            if other != net && !skip.contains(&other) && self.problem.weights[other] >= 0.5 {
                cost += CROSSING * links.iter().map(|link| theirs.iter().filter(|their| crosses(*link, **their)).count()).sum::<usize>() as f64;
            }
        }
        cost
    }

    fn step(&self, state: &mut State, changes: &[(usize, Seat)], heat: f64, hard: f64, random: &mut Random) -> f64 {
        let mut nets: Vec<usize> = changes.iter().flat_map(|(index, _)| self.nets_of[*index].iter().copied()).collect();
        nets.sort_unstable();
        nets.dedup();
        let local = |state: &State| changes.iter().map(|(index, _)| self.seat_cost(&state.seats, *index, hard) + self.near_cost(&state.seats, *index)).sum::<f64>();
        let wires = |state: &State| nets.iter().enumerate().map(|(at, &net)| self.wire_cost(net, &state.links[net], state, &nets[..at])).sum::<f64>();
        let before = local(state) + wires(state);
        let seats: Vec<Seat> = changes.iter().map(|(index, seat)| std::mem::replace(&mut state.seats[*index], *seat)).collect();
        let links: Vec<Vec<Link>> = nets.iter().map(|&net| { let tree = self.tree(&state.seats, net); std::mem::replace(&mut state.links[net], tree) }).collect();
        let gain = local(state) + wires(state) - before;
        if gain <= 0.0 || (heat > 0.0 && random.unit() < (-gain / heat).exp()) {
            return gain;
        }
        for ((index, _), seat) in changes.iter().zip(seats) {
            state.seats[*index] = seat;
        }
        for (net, tree) in nets.iter().zip(links) {
            state.links[*net] = tree;
        }
        0.0
    }

    fn total(&self, state: &State, hard: f64) -> f64 {
        let blocks: f64 = (0..self.problem.blocks.len()).filter(|&index| self.problem.blocks[index].movable).map(|index| self.seat_cost(&state.seats, index, hard) + self.near_cost(&state.seats, index) / 2.0).sum();
        let nets: Vec<usize> = (0..self.nets.len()).collect();
        blocks + nets.iter().map(|&net| self.wire_cost(net, &state.links[net], state, &nets[..net])).sum::<f64>()
    }

    fn snapped(&self, value: f64) -> f64 {
        (value / GRID).round() * GRID
    }

    fn to_edge(&self, index: usize, along: f64, side: u8, turns: u8) -> Seat {
        let body = self.shapes[index][usize::from(turns)].body;
        let inset = self.inset();
        let bounds = self.bounds;
        let spread = |low: f64, high: f64| self.snapped(low + along * (high - low).max(0.0));
        let (x, y) = (spread(bounds.x1 - body.x1, bounds.x2 - body.x2), spread(bounds.y1 - body.y1, bounds.y2 - body.y2));
        let at = match side {
            0 => [x, bounds.y1 + inset - body.y1],
            1 => [bounds.x1 + inset - body.x1, y],
            2 => [x, bounds.y2 - inset - body.y2],
            _ => [bounds.x2 - inset - body.x2, y],
        };
        Seat { at, turns }
    }

    fn proposal(&self, state: &State, index: usize, reach: f64, random: &mut Random) -> Seat {
        let (block, seat) = (&self.problem.blocks[index], state.seats[index]);
        if block.edge != Edge::None && random.unit() < 0.6 {
            let turns = random.below(4) as u8;
            let side = self.shapes[index][usize::from(turns)].face.unwrap_or_else(|| random.below(4) as u8);
            return self.to_edge(index, random.unit(), side, turns);
        }
        let turns = if random.unit() < 0.25 { random.below(4) as u8 } else { seat.turns };
        let mut at = seat.at;
        if random.unit() < 0.15 && !self.nets_of[index].is_empty() {
            let net = self.nets_of[index][random.below(self.nets_of[index].len())];
            let friend = self.nets[net][random.below(self.nets[net].len())];
            if friend.0 != index {
                at = self.pad(&state.seats, friend);
            }
        }
        let angle = random.unit() * TAU;
        let far = reach * random.unit();
        Seat { at: [self.snapped(at[0] + far * angle.cos()), self.snapped(at[1] + far * angle.sin())], turns }
    }

    fn anneal(&self, seed: u64, movable: &[usize]) -> (f64, State) {
        let mut random = Random(0x9e37_79b9_7f4a_7c15 ^ (seed + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9));
        let mut seats: Vec<Seat> = self.problem.blocks.iter().map(|block| Seat { at: block.at, turns: 0 }).collect();
        let (wide, high) = (self.bounds.x2 - self.bounds.x1, self.bounds.y2 - self.bounds.y1);
        for &index in movable {
            seats[index].at = [self.snapped(self.bounds.x1 + wide * random.unit()), self.snapped(self.bounds.y1 + high * random.unit())];
        }
        let mut state = self.state(seats);
        let steps = (movable.len() * STEPS_PER_PART).min(MOST_STEPS);
        let span = wide.max(high);
        for step in 0..steps {
            let left = 1.0 - step as f64 / steps as f64;
            let heat = 0.02 + 0.6 * span * left.powi(3);
            let hard = HARD * (0.05 + 0.95 * (1.0 - left).powi(2));
            let reach = (span * left.powi(2)).max(1.5);
            let index = movable[random.below(movable.len())];
            if movable.len() > 1 && random.unit() < 0.1 {
                let other = movable[random.below(movable.len())];
                if other != index && self.problem.blocks[index].edge == Edge::None && self.problem.blocks[other].edge == Edge::None {
                    let (a, b) = (state.seats[index], state.seats[other]);
                    self.step(&mut state, &[(index, Seat { at: b.at, ..a }), (other, Seat { at: a.at, ..b })], heat, hard, &mut random);
                }
                continue;
            }
            let seat = self.proposal(&state, index, reach, &mut random);
            self.step(&mut state, &[(index, seat)], heat, hard, &mut random);
        }
        self.settle(&mut state, movable, &mut random);
        (self.total(&state, HARD), state)
    }

    fn settle(&self, state: &mut State, movable: &[usize], random: &mut Random) {
        for _ in 0..6 {
            let mut gained = 0.0;
            for &index in movable {
                for x in -3..=3 {
                    for y in -3..=3 {
                        for turns in 0..4 {
                            let seat = state.seats[index];
                            let next = Seat { at: [seat.at[0] + f64::from(x) * GRID, seat.at[1] + f64::from(y) * GRID], turns };
                            if next != seat {
                                gained += self.step(state, &[(index, next)], 0.0, HARD, random);
                            }
                        }
                    }
                }
            }
            if gained > -0.01 {
                break;
            }
        }
    }

    fn rescue(&self, state: &mut State, index: usize, home: Option<Seat>, random: &mut Random) {
        let (block, bounds) = (&self.problem.blocks[index], self.bounds);
        let mut best: Option<(f64, Seat)> = None;
        let mut offer = |seat: Seat, state: &mut State| {
            let old = std::mem::replace(&mut state.seats[index], seat);
            if self.violation(&state.seats, index) < 1e-6 {
                let cost = if let Some(home) = home {
                    length([seat.at, home.at]) + if seat.turns == home.turns { 0.0 } else { 3.0 }
                } else {
                    self.seat_cost(&state.seats, index, HARD) + self.near_cost(&state.seats, index) + self.nets_of[index].iter().map(|&net| self.problem.weights[net] * self.tree(&state.seats, net).iter().map(|link| length(*link)).sum::<f64>()).sum::<f64>()
                };
                if best.is_none_or(|(least, _)| cost < least) {
                    best = Some((cost, seat));
                }
            }
            state.seats[index] = old;
        };
        for turns in 0..4 {
            let steps = |low: f64, high: f64| ((high - low) / GRID).ceil().max(0.0) as usize;
            for x in 0..=steps(bounds.x1, bounds.x2) {
                for y in 0..=steps(bounds.y1, bounds.y2) {
                    offer(Seat { at: [bounds.x1 + x as f64 * GRID, bounds.y1 + y as f64 * GRID], turns }, state);
                }
            }
            if block.edge != Edge::None {
                for side in 0..4 {
                    for along in 0..=40 {
                        offer(self.to_edge(index, f64::from(along) / 40.0, side, turns), state);
                    }
                }
            }
        }
        if let Some((_, seat)) = best {
            self.step(state, &[(index, seat)], 0.0, HARD * 100.0, random);
        }
    }

    fn overlaps(&self, seats: &[Seat], a: usize, b: usize, room: f64) -> bool {
        let (one, two) = (&self.problem.blocks[a], &self.problem.blocks[b]);
        (0..2).any(|side| one.sides[side] && two.sides[side])
            && self.shape(a, seats[a]).rects.iter().any(|x| self.shape(b, seats[b]).rects.iter().any(|y| x.at(seats[a].at).overlap(&y.at(seats[b].at), room) > 1e-6))
    }

    fn beside(&self, state: State, random: &mut Random) -> State {
        let mut state = state;
        let area = |index: usize| { let body = self.problem.blocks[index].body; (body.x2 - body.x1) * (body.y2 - body.y1) };
        let mut pairs = self.problem.near.clone();
        pairs.sort_by(|a, b| area(a.block).total_cmp(&area(b.block)));
        let mut seated: Vec<usize> = Vec::new();
        for Near { block, pad, host, host_pad } in pairs {
            if !self.problem.blocks[block].movable {
                continue;
            }
            let pin = self.pad(&state.seats, (host, host_pad));
            let apart = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
            let now = apart(self.pad(&state.seats, (block, pad)), pin);
            let reach = (now - BESIDE_GAIN).min(BESIDE_REACH);
            let steps = (reach / BESIDE_STEP).ceil() as i32;
            let mut found: Vec<(f64, Vec<usize>, Seat)> = Vec::new();
            for turns in 0..4 {
                let pads = &self.shapes[block][usize::from(turns)].pads;
                for x in -steps..=steps {
                    for y in -steps..=steps {
                        let (dx, dy) = (f64::from(x) * BESIDE_STEP, f64::from(y) * BESIDE_STEP);
                        let near = dx.hypot(dy);
                        if near > reach {
                            continue;
                        }
                        let seat = Seat { at: [pin[0] + dx - pads[pad][0], pin[1] + dy - pads[pad][1]], turns };
                        if self.outside(block, seat) > 0.0 {
                            continue;
                        }
                        let home = state.seats[block];
                        state.seats[block] = seat;
                        let held = |other: usize| !self.problem.blocks[other].movable || self.problem.blocks[other].edge != Edge::None || other == host || seated.contains(&other);
                        let over: Vec<usize> = (0..self.problem.blocks.len()).filter(|&other| other != block && self.overlaps(&state.seats, block, other, if other == host { 0.0 } else { BESIDE_ROOM })).collect();
                        state.seats[block] = home;
                        if over.len() > 2 || over.iter().any(|&other| held(other)) {
                            continue;
                        }
                        let behind = pads.iter().map(|other| apart([other[0] + seat.at[0], other[1] + seat.at[1]], pin)).fold(0.0, f64::max) - near;
                        found.push((near - 0.3 * behind + 1.5 * over.len() as f64, over, seat));
                    }
                }
            }
            found.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, over, seat) in found.into_iter().take(BESIDE_TRIES) {
                let mut seats = state.seats.clone();
                seats[block] = seat;
                let homes: Vec<Seat> = over.iter().map(|&other| { let home = seats[other]; seats[other].at = AWAY; home }).collect();
                let mut tried = self.state(seats);
                for (&other, home) in over.iter().zip(homes) {
                    self.rescue(&mut tried, other, Some(home), random);
                }
                let ((wire, crossings), (held_wire, held_crossings)) = (self.measure(&tried), self.measure(&state));
                if over.iter().all(|&other| tried.seats[other].at != AWAY) && crossings <= held_crossings + 1 && wire <= held_wire * BESIDE_WIRE {
                    state = self.state(tried.seats);
                    break;
                }
            }
            seated.push(block);
        }
        state
    }

    fn left(&self, state: &State, order: &[usize]) -> Vec<usize> {
        order.iter().rev().copied().filter(|&index| self.violation(&state.seats, index) > 1e-6).collect()
    }

    fn repack(&self, state: &State, order: &[usize], random: &mut Random) -> State {
        let mut seats = state.seats.clone();
        for &index in order {
            seats[index].at = AWAY;
        }
        let mut packed = self.state(seats);
        for &index in order {
            self.rescue(&mut packed, index, Some(state.seats[index]), random);
        }
        let seated: Vec<usize> = order.iter().copied().filter(|&index| packed.seats[index].at != AWAY).collect();
        for &index in order.iter().filter(|index| !seated.contains(index)) {
            packed.seats[index] = state.seats[index];
        }
        let mut packed = self.state(packed.seats);
        self.settle(&mut packed, &seated, random);
        packed
    }

    fn measure(&self, state: &State) -> (f64, usize) {
        let counted: Vec<usize> = (0..self.nets.len()).filter(|&net| self.problem.weights[net] >= 0.5).collect();
        let wire = counted.iter().flat_map(|&net| &state.links[net]).map(|link| length(*link)).sum();
        let crossings = counted.iter().enumerate().map(|(at, &net)| counted[..at].iter().map(|&other| state.links[net].iter().map(|link| state.links[other].iter().filter(|their| crosses(*link, **their)).count()).sum::<usize>()).sum::<usize>()).sum();
        (wire, crossings)
    }
}

pub(super) fn solve(problem: &Problem) -> Solved {
    let (solved, favoured) = attempt(problem, true);
    if solved.left.is_empty() || !favoured {
        return solved;
    }
    let (plain, _) = attempt(problem, false);
    if plain.left.len() < solved.left.len() { plain } else { solved }
}

fn attempt(problem: &Problem, favour_short_sides: bool) -> (Solved, bool) {
    let table = Table::new(problem, favour_short_sides);
    let movable: Vec<usize> = (0..problem.blocks.len()).filter(|&index| problem.blocks[index].movable).collect();
    let start = table.state(problem.blocks.iter().map(|block| Seat { at: block.at, turns: 0 }).collect());
    let before = table.measure(&start);
    if movable.is_empty() {
        return (Solved { seats: start.seats, left: Vec::new(), wire: [before.0; 2], crossings: [before.1; 2] }, table.short_sides);
    }
    let runs: Vec<(f64, State)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..STARTS).map(|seed| scope.spawn({ let (table, movable) = (&table, &movable); move || table.anneal(seed, movable) })).collect();
        threads.into_iter().map(|thread| thread.join().expect("a placement run does not panic")).collect()
    });
    let mut state = runs.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).expect("there is one run at least").1;
    let mut random = Random(1);
    let mut order = movable.clone();
    order.sort_by(|&a, &b| {
        let area = |index: usize| { let body = problem.blocks[index].body; (body.x2 - body.x1) * (body.y2 - body.y1) };
        area(b).total_cmp(&area(a))
    });
    for _ in 0..2 {
        for &index in &order {
            if table.violation(&state.seats, index) > 1e-6 {
                table.rescue(&mut state, index, None, &mut random);
            }
        }
    }
    let mut left = table.left(&state, &order);
    if !left.is_empty() {
        let packed = table.repack(&state, &order, &mut random);
        let rest = table.left(&packed, &order);
        if rest.len() < left.len() {
            (state, left) = (packed, rest);
        }
    }
    if left.is_empty() {
        state = table.beside(state, &mut random);
    }
    let after = table.measure(&state);
    (Solved { seats: state.seats, left, wire: [before.0, after.0], crossings: [before.1, after.1] }, table.short_sides)
}
