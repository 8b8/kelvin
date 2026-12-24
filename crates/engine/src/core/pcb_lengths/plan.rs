use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::board_outline::update_board_outline;
use crate::pcb::connectivity::ConnectivityData;
use crate::pcb::design_settings::BoardDesignSettings;
use crate::pcb::layer::PcbLayerId;
use crate::pcb::track::BoardTrack;

use super::super::CommandError;
use super::super::job::Job;
use super::super::pcb_escape::chip::signal_stack;
use super::super::pcb_escape::frame::Frame;
use super::super::pcb_escape::laid::{push_track, refused};
use super::super::pcb_escape::outline::Bounds;
use super::super::pcb_escape::problem::Rules;
use super::super::pcb_escape::walls::Walls;
use super::super::pcb_route::RouterInputs;
use super::super::pcb_route_spec::{Spec, Window};
use super::super::pcb_route_tune::{measured, whole_length};
use super::bumps::choose;
use super::chain::Chains;
use super::host::{Bump, Host};
use super::room::Room;

const MOST_HOSTS: usize = 12;
const TRIES: usize = 4;
/// A length counts as reached at this part of its tolerance.
const CLOSER: i64 = 4;
/// How much the two sides of a pair may differ.
const SKEW: i64 = 50_000;
/// The highest bump that closes the skew of a pair, in track widths.
const SKEW_BUMP: f64 = 4.0;

#[derive(PartialEq)]
pub(super) enum State {
    Matched,
    Open,
    TooLong,
    Short,
    Refused,
}

/// One length to bring right: of a net or a pair with all that series resistors join to it, or the part of a net that a rule measures.
pub(super) struct Signal {
    pub(super) nets: Vec<i32>,
    pub(super) partners: Vec<i32>,
    pub(super) window: Option<Window>,
    pub(super) before: i64,
    pub(super) after: i64,
    pub(super) target: i64,
    within: i64,
    pub(super) state: State,
}

pub(super) struct Matched {
    pub(super) signals: Vec<Signal>,
    pub(super) added: Vec<BoardTrack>,
    pub(super) removed: BTreeSet<Kiid>,
}

pub(super) struct Goal {
    pub(super) target: Option<i64>,
    pub(super) within: i64,
}

#[derive(Default)]
struct Changed {
    added: Vec<BoardTrack>,
    removed: BTreeSet<Kiid>,
}

impl Changed {
    fn on(&self, board: &Board) -> Board {
        let mut board = board.clone();
        board.tracks.retain(|item| !self.removed.contains(&item.uuid()));
        board.tracks.extend(self.added.iter().cloned());
        board
    }

    fn then(mut self, next: Changed) -> Changed {
        self.added.retain(|item| !next.removed.contains(&item.uuid()));
        self.added.extend(next.added);
        self.removed.extend(next.removed);
        self
    }
}

struct Matcher<'a> {
    inputs: &'a RouterInputs,
    spec: Spec,
    layers: Vec<PcbLayerId>,
    room: Room,
    work: Board,
}

impl Matcher<'_> {
    /// The length of one side of a signal and the copper that makes it.
    fn length(&self, board: &Board, nets: &[i32], window: Option<&Window>) -> (i64, Option<HashSet<Kiid>>) {
        match window {
            Some(window) => measured(board, self.inputs, nets[0], window).map_or((0, None), |found| (found.length, Some(found.items))),
            None => (nets.iter().map(|&net| whole_length(board, self.inputs, net)).sum(), None),
        }
    }

    fn longest(&self, board: &Board, signal: &Signal) -> i64 {
        let sides = [&signal.nets, &signal.partners].into_iter().filter(|nets| !nets.is_empty());
        sides.map(|nets| self.length(board, nets, signal.window.as_ref()).0).max().unwrap_or_default()
    }

    /// Brings nets, or pairs of them, to a length with bumps up to `tallest`, and measures after each try.
    fn reach(&mut self, pairs: &[(i32, Option<i32>)], window: Option<&Window>, (target, within): (i64, i64), tallest: Option<f64>) -> Changed {
        let nets: Vec<i32> = pairs.iter().map(|&(net, _)| net).collect();
        let (before, measured) = self.length(&self.work, &nets, window);
        let mut hosts: Vec<Host> = pairs.iter().flat_map(|&pair| Host::of(&self.work, &self.room, &mut self.spec, &self.layers, pair)).collect();
        hosts.retain(|host| measured.as_ref().is_none_or(|measured| host.ids().any(|id| measured.contains(&id))));
        hosts.sort_by(|a, b| b.length.total_cmp(&a.length));
        hosts.truncate(MOST_HOSTS);
        let mut asked = target - before;
        let mut best = (asked.abs(), Vec::new(), Changed::default());
        for _ in 0..TRIES {
            let bumps = choose(&hosts, &self.room, asked as f64, tallest);
            let changed = drawn(&hosts, &bumps);
            let missing = target - self.length(&changed.on(&self.work), &nets, window).0;
            if missing.abs() < best.0 {
                best = (missing.abs(), bumps, changed);
            }
            asked += missing;
            if missing.abs() <= within / CLOSER || missing == target - before || asked <= 0 {
                break;
            }
        }
        let (_, bumps, changed) = best;
        hosts.iter().zip(&bumps).for_each(|(host, bumps)| host.occupy(&mut self.room, bumps));
        self.work = changed.on(&self.work);
        changed
    }

    fn lengthen(&mut self, signal: &Signal) -> Changed {
        let goal = (signal.target, signal.within);
        let pairs: Vec<(i32, Option<i32>)> = signal.nets.iter().map(|&net| (net, self.spec.net(net).and_then(|spec| spec.partner).filter(|partner| signal.partners.contains(partner)))).collect();
        let window = signal.window.as_ref();
        if signal.partners.is_empty() {
            return self.reach(&pairs, window, goal, None);
        }
        let sides = [&signal.nets, &signal.partners].map(|nets| self.length(&self.work, nets, window).0);
        let common = goal.0 - sides[0].max(sides[1]);
        let mut changed = if common > goal.1 { self.reach(&pairs, window, (sides[0] + common, goal.1), None) } else { Changed::default() };
        let sides = [&signal.nets, &signal.partners].map(|nets| self.length(&self.work, nets, window).0);
        let (short, long) = if sides[0] < sides[1] { (&signal.nets, sides[1]) } else { (&signal.partners, sides[0]) };
        if (sides[0] - sides[1]).abs() > SKEW {
            let alone: Vec<(i32, Option<i32>)> = short.iter().map(|&net| (net, None)).collect();
            changed = changed.then(self.reach(&alone, window, (long, SKEW), Some(SKEW_BUMP)));
        }
        changed
    }
}

fn drawn(hosts: &[Host], bumps: &[Vec<Bump>]) -> Changed {
    let mut changed = Changed::default();
    for (host, bumps) in hosts.iter().zip(bumps).filter(|(_, bumps)| !bumps.is_empty()) {
        changed.removed.extend(host.ids());
        for (track, line) in host.drawn(bumps) {
            line.windows(2).for_each(|pair| push_track(&mut changed.added, pair[0], pair[1], track.layer, track.width, track.net));
        }
    }
    changed
}

fn windows(spec: &Spec, net: i32) -> Vec<Window> {
    let Some(net) = spec.net(net) else { return Vec::new() };
    let skew = net.skew.iter().filter(|skew| !skew.within_pair).map(|skew| skew.window.clone());
    net.length.iter().cloned().chain(skew).collect()
}

fn signals(board: &Board, spec: &Spec, nets: &BTreeSet<i32>, by_rule: bool) -> Vec<Signal> {
    let unjoined: BTreeSet<i32> = ConnectivityData::build(&mut board.clone()).unconnected_edges().iter().map(|edge| edge.net).collect();
    let chains = Chains::of(board);
    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for &net in nets {
        if seen.contains(&net) {
            continue;
        }
        let partner = spec.net(net).and_then(|spec| spec.partner);
        let windows = if by_rule { windows(spec, net) } else { Vec::new() };
        let chain = |net: i32| if windows.is_empty() { chains.from(net) } else { vec![net] };
        let (nets, partners) = (chain(net), partner.map_or_else(Vec::new, chain));
        seen.extend(nets.iter().chain(&partners).copied());
        let open = nets.iter().chain(&partners).any(|net| unjoined.contains(net));
        let kinds: Vec<Option<Window>> = if windows.is_empty() { vec![None] } else { windows.into_iter().map(Some).collect() };
        found.extend(kinds.into_iter().map(|window| Signal { nets: nets.clone(), partners: partners.clone(), window, before: 0, after: 0, target: 0, within: 0, state: if open { State::Open } else { State::Matched } }));
    }
    found
}

/// The longest signal sets the target of those without a window of their own.
fn aim(signals: &mut [Signal], goal: &Goal) {
    let mut longest: BTreeMap<Option<String>, i64> = BTreeMap::new();
    let group = |signal: &Signal| signal.window.as_ref().map(|window| window.rule.clone());
    for signal in signals.iter().filter(|signal| signal.state != State::Open) {
        let held = longest.entry(group(signal)).or_default();
        *held = (*held).max(signal.before);
    }
    for signal in signals {
        let longest = longest.get(&group(signal)).copied().unwrap_or_default();
        (signal.target, signal.within) = match signal.window.as_ref().map(|window| (window.min, window.max)) {
            Some((Some(min), Some(max))) => (min + (max - min) / 2, (max - min) / 2),
            Some((Some(min), None)) => (min.max(signal.before), goal.within),
            Some((None, Some(most))) => (longest, goal.within.max(most / 2)),
            _ => (goal.target.unwrap_or(longest), goal.within),
        };
    }
}

fn room(board: &Board, design: &BoardDesignSettings, layers: &[PcbLayerId]) -> Room {
    let bbox = update_board_outline(board).bbox(0);
    let area = Bounds::of([bbox.origin(), bbox.end()]).expect("two points");
    let rules = Rules { width: 0, clearance: 0, via: 0, drill: 0, hole_gap: 0, hole_clearance: design.hole_clearance };
    Room::new(Walls::new(board, design, Frame::whole_board(), area, layers, rules).collect(|_, _| false, |_| 0))
}

/// Brings every signal of a group to the length that its rule asks for, to the length of the longest, or to a given length, with bumps in the tracks that are there.
pub(super) fn plan(board: &Board, inputs: &RouterInputs, nets: &BTreeSet<i32>, goal: &Goal, job: &Job) -> Result<Matched, CommandError> {
    let design = BoardDesignSettings::load(inputs.project_file(), board);
    let every: BTreeSet<i32> = (1..board.nets.len() as i32).collect();
    let spec = Spec::read(board, inputs.board_file(), inputs.project_file(), inputs.rules(), &every, Some(job));
    let layers = signal_stack(board);
    let mut signals = signals(board, &spec, nets, goal.target.is_none());
    let mut bare = board.clone();
    bare.zones.retain(|zone| zone.is_rule_area);
    let mut matcher = Matcher { inputs, room: room(board, &design, &layers), layers, spec, work: bare.clone() };
    for signal in &mut signals {
        signal.before = matcher.longest(&bare, signal);
    }
    aim(&mut signals, goal);
    let mut order: Vec<usize> = (0..signals.len()).filter(|&index| signals[index].state != State::Open).collect();
    order.sort_by_key(|&index| (signals[index].before - signals[index].target, index));
    let mut changes = Vec::new();
    for index in order {
        if job.cancelled() {
            break;
        }
        let changed = matcher.lengthen(&signals[index]);
        changes.push((index, changed));
    }
    let every = |changes: &[(usize, Changed)]| changes.iter().flat_map(|(_, changed)| changed.removed.iter().copied()).collect::<BTreeSet<Kiid>>();
    let removed = every(&changes);
    let mut rest = bare.clone();
    rest.tracks.retain(|item| !removed.contains(&item.uuid()));
    let planned: Vec<(usize, &BoardTrack)> = changes.iter().flat_map(|(signal, changed)| changed.added.iter().map(move |item| (*signal, item))).filter(|(_, item)| !removed.contains(&item.uuid())).collect();
    let bad: BTreeSet<usize> = refused(&rest, inputs, &planned, job)?.into_iter().map(|(signal, _)| signal).collect();
    changes.retain(|(signal, _)| !bad.contains(signal));
    let whole = changes.into_iter().fold(Changed::default(), |all, (_, next)| all.then(next));
    let after = whole.on(&bare);
    for (index, signal) in signals.iter_mut().enumerate().filter(|(_, signal)| signal.state != State::Open) {
        signal.after = matcher.longest(&after, signal);
        signal.state = match signal.after - signal.target {
            _ if bad.contains(&index) => State::Refused,
            over if over > signal.within => State::TooLong,
            over if over < -signal.within => State::Short,
            _ => State::Matched,
        };
    }
    let own: BTreeSet<Kiid> = board.tracks.iter().map(BoardTrack::uuid).collect();
    Ok(Matched { signals, added: whole.added, removed: whole.removed.intersection(&own).copied().collect() })
}
