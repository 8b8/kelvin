use super::cost::{HARD, SEAT_GRID as GRID, State, Table, Work};
use super::model::{Edge, Near, Rect, Seat};

const BESIDE_STEP: f64 = 0.25;
const BESIDE_REACH: f64 = 5.0;
const BESIDE_GAIN: f64 = 0.2;
const BESIDE_ROOM: f64 = 0.4;
const BESIDE_WIRE: f64 = 1.02;
const BESIDE_TRIES: usize = 40;
const SURELY: f64 = 1e-5;
const AWAY: [f64; 2] = [1e6, 1e6];

struct Grid {
    size: [usize; 2],
    taken: Vec<bool>,
}

impl Table<'_> {
    fn taken(&self, state: &State, index: usize, turns: u8, grid: &mut Grid) {
        let block = &self.problem.blocks[index];
        let mine = &self.shapes[index][usize::from(turns)].rects;
        let [wide, high] = grid.size;
        grid.taken.clear();
        grid.taken.resize(wide * high, false);
        for (other, held) in self.problem.blocks.iter().enumerate() {
            if other == index || !(0..2).any(|side| block.sides[side] && held.sides[side]) {
                continue;
            }
            let seat = state.seats[other];
            for b in &self.shape(other, seat).rects {
                let b = b.at(seat.at);
                for a in mine {
                    let solid = |r: &Rect| r.x2 - r.x1 > 2.0 * SURELY && r.y2 - r.y1 > 2.0 * SURELY;
                    if !solid(a) || !solid(&b) {
                        continue;
                    }
                    let span = |low: f64, high: f64, origin: f64, count: usize| {
                        let first = ((low + SURELY - origin) / GRID).floor() + 1.0;
                        let past = ((high - SURELY - origin) / GRID).ceil();
                        (first.max(0.0) as usize).min(count)..(past.max(0.0) as usize).min(count)
                    };
                    let across = span(b.x1 - a.x2, b.x2 - a.x1, self.bounds.x1, wide);
                    let down = span(b.y1 - a.y2, b.y2 - a.y1, self.bounds.y1, high);
                    if !across.is_empty() {
                        for y in down {
                            grid.taken[y * wide..][across.clone()].fill(true);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn rescue(&self, state: &mut State, index: usize, home: Option<Seat>, work: &mut Work) {
        let (block, bounds) = (&self.problem.blocks[index], self.bounds);
        let steps = |low: f64, high: f64| ((high - low) / GRID).ceil().max(0.0) as usize + 1;
        let mut grid = Grid { size: [steps(bounds.x1, bounds.x2), steps(bounds.y1, bounds.y2)], taken: Vec::new() };
        let held = state.seats[index];
        let mut best: Option<(f64, Seat)> = None;
        let mut offer = |seat: Seat, state: &mut State, work: &mut Work| {
            let beaten = |cost: f64| best.is_some_and(|(least, _)| cost >= least);
            if let Some(home) = home {
                let cost = super::cost::length([seat.at, home.at]) + if seat.turns == home.turns { 0.0 } else { 3.0 };
                if !beaten(cost) {
                    self.put(state, index, seat);
                    if !self.violates(state, index) {
                        best = Some((cost, seat));
                    }
                }
                return;
            }
            self.put(state, index, seat);
            if beaten(self.floor_cost(state, index) - 1e-7) || self.violates(state, index) {
                return;
            }
            let local = self.seat_cost(state, index, HARD) + self.near_cost(&state.seats, index);
            if beaten(local - 1e-7) {
                return;
            }
            let cost = local + self.nets_of[index].iter().map(|&net| self.problem.weights[net] * self.tree_length(&state.seats, net, work)).sum::<f64>();
            if !beaten(cost) {
                best = Some((cost, seat));
            }
        };
        for turns in 0..4 {
            if (work.stop)() {
                break;
            }
            self.taken(state, index, turns, &mut grid);
            let [wide, high] = grid.size;
            for x in 0..wide {
                for y in 0..high {
                    if !grid.taken[y * wide + x] {
                        offer(Seat { at: [bounds.x1 + x as f64 * GRID, bounds.y1 + y as f64 * GRID], turns }, state, work);
                    }
                }
            }
            if block.edge != Edge::None {
                for side in 0..4 {
                    for along in 0..=40 {
                        offer(self.to_edge(index, f64::from(along) / 40.0, side, turns), state, work);
                    }
                }
            }
        }
        self.put(state, index, held);
        if let Some((_, seat)) = best {
            self.step(state, &[(index, seat)], 0.0, HARD * 100.0, work);
        }
    }

    pub(super) fn beside(&self, mut state: State, work: &mut Work) -> State {
        let area = |index: usize| { let body = self.problem.blocks[index].body; (body.x2 - body.x1) * (body.y2 - body.y1) };
        let mut pairs = self.problem.near.clone();
        pairs.sort_by(|a, b| area(a.block).total_cmp(&area(b.block)));
        let mut seated: Vec<usize> = Vec::new();
        for Near { block, pad, host, host_pad } in pairs {
            if !self.problem.blocks[block].movable {
                continue;
            }
            if (work.stop)() {
                break;
            }
            let pin = self.pad(&state.seats, (host, host_pad));
            let apart = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
            let now = apart(self.pad(&state.seats, (block, pad)), pin);
            let reach = (now - BESIDE_GAIN).min(BESIDE_REACH);
            let steps = (reach / BESIDE_STEP).ceil() as i32;
            let mut found: Vec<(f64, Vec<usize>, Seat)> = Vec::new();
            let home = state.seats[block];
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
                        self.put(&mut state, block, seat);
                        let Some(over) = self.over(&state, block, host, &seated) else { continue };
                        let behind = pads.iter().map(|other| apart([other[0] + seat.at[0], other[1] + seat.at[1]], pin)).fold(0.0, f64::max) - near;
                        found.push((near - 0.3 * behind + 1.5 * over.len() as f64, over, seat));
                    }
                }
            }
            self.put(&mut state, block, home);
            found.sort_by(|a, b| a.0.total_cmp(&b.0));
            let (held_wire, held_crossings) = self.measure(&state);
            for (_, over, seat) in found.into_iter().take(BESIDE_TRIES) {
                if (work.stop)() {
                    break;
                }
                let mut seats = state.seats.clone();
                seats[block] = seat;
                let homes: Vec<Seat> = over.iter().map(|&other| { let home = seats[other]; seats[other].at = AWAY; home }).collect();
                let mut tried = self.state(seats, work);
                for (&other, home) in over.iter().zip(homes) {
                    self.rescue(&mut tried, other, Some(home), work);
                }
                let (wire, crossings) = self.measure(&tried);
                if over.iter().all(|&other| tried.seats[other].at != AWAY) && crossings <= held_crossings + 1 && wire <= held_wire * BESIDE_WIRE {
                    state = self.state(tried.seats, work);
                    break;
                }
            }
            seated.push(block);
        }
        state
    }

    fn over(&self, state: &State, block: usize, host: usize, seated: &[usize]) -> Option<Vec<usize>> {
        let mut over: Vec<usize> = Vec::new();
        for other in self.around(state, block, BESIDE_ROOM) {
            let held = &self.problem.blocks[other];
            let room = if other == host { 0.0 } else { BESIDE_ROOM };
            if !self.rects(state, block).any(|a| self.rects(state, other).any(|b| a.overlap(&b, room) > 1e-6)) {
                continue;
            }
            over.push(other);
            if over.len() > 2 || !held.movable || held.edge != Edge::None || other == host || seated.contains(&other) {
                return None;
            }
        }
        Some(over)
    }

    pub(super) fn left(&self, state: &State, order: &[usize]) -> Vec<usize> {
        order.iter().rev().copied().filter(|&index| self.violates(state, index)).collect()
    }

    pub(super) fn repack(&self, state: &State, order: &[usize], work: &mut Work) -> State {
        let mut seats = state.seats.clone();
        for &index in order {
            seats[index].at = AWAY;
        }
        let mut packed = self.state(seats, work);
        for &index in order {
            self.rescue(&mut packed, index, Some(state.seats[index]), work);
        }
        let seated: Vec<usize> = order.iter().copied().filter(|&index| packed.seats[index].at != AWAY).collect();
        for &index in order.iter().filter(|index| !seated.contains(index)) {
            packed.seats[index] = state.seats[index];
        }
        let mut packed = self.state(packed.seats, work);
        self.settle(&mut packed, &seated, work);
        packed
    }
}
