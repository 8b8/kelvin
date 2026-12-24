use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use crate::geom::V2;
use crate::pcb::board::Board;
use crate::pcb::connectivity::ConnectivityData;

use super::CommandError;
use super::job::Job;
use super::pcb_route::RouterInputs;
use super::pcb_route_auto::{Checkpoints, Entry, Plan};
use super::pcb_route_spec::Spec;

mod couples;
mod distance;
mod ground;
mod halo;
mod heap;
mod judge;
mod lattice;
mod lay;
mod negotiate;
mod nets;
pub(super) mod openings;
mod polish;
mod search;
mod setup;
mod stubs;
mod style;
mod walls;

use couples::Couple;
use judge::{Judge, Verdict};
use negotiate::Mesh;
use nets::Net;
use polish::Change;

fn knob(name: &str, or: u32) -> u32 {
    std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or)
}

const CHECKS: usize = 10;
const FIRST_PRESSURE: u32 = 300;
const REPAIR_PRESSURE: u32 = 6_000;
const PATIENCE: usize = 4;
const HARVEST_EVERY: Duration = Duration::from_secs(20);
const RESERVE: u32 = 4;
const FIRST_RESERVE: u32 = 14;
const PAIRED_CONNECTIONS: usize = 1_500;
const POLISHES: usize = 8;
const LOOKS: usize = 40;
const EFFORT: usize = 400_000_000;

#[derive(Clone, Copy)]
struct Recipe {
    pairs: bool,
    cells: i32,
    via_length: i32,
}

const RECIPES: [Recipe; 5] = [
    Recipe { pairs: true, cells: 4, via_length: 1_500_000 },
    Recipe { pairs: false, cells: 4, via_length: 1_500_000 },
    Recipe { pairs: false, cells: 6, via_length: 1_500_000 },
    Recipe { pairs: false, cells: 4, via_length: 800_000 },
    Recipe { pairs: false, cells: 5, via_length: 1_500_000 },
];

struct Outcome {
    open: usize,
    entries: Vec<Entry>,
}

enum Tried {
    Done { best: Option<Outcome>, effort: usize },
    Faulty(BTreeSet<usize>),
}

pub(super) struct Request<'a> {
    pub(super) plan: &'a Plan,
    pub(super) base: &'a Board,
    pub(super) inputs: &'a RouterInputs,
    pub(super) spec: &'a RefCell<Spec>,
    pub(super) job: &'a Job,
}

fn starts(plan: &Plan, base: &Board) -> BTreeMap<i32, V2> {
    let mut starts: BTreeMap<i32, V2> = BTreeMap::new();
    for connection in plan.connections.iter().filter(|connection| !plan.windows.contains_key(&connection.net)) {
        starts.entry(connection.net).or_insert(connection.from);
    }
    for &net in &plan.plane_nets {
        let pads = base.footprints.iter().flat_map(|footprint| &footprint.pads).filter(|pad| pad.net == net);
        if let Some(at) = pads.map(|pad| pad.pos).next() {
            starts.entry(net).or_insert(at);
        }
    }
    starts
}

pub(super) fn route(request: &Request<'_>, checkpoints: &mut Checkpoints) -> Result<Vec<Entry>, CommandError> {
    let Request { plan, base, inputs, job, .. } = *request;
    let starts = starts(plan, base);
    if starts.is_empty() {
        return Ok(Vec::new());
    }
    let mut couples = if knob("PAIRS", 1) == 1 && plan.connections.len() < PAIRED_CONNECTIONS { couples::couples(base, inputs, &starts.keys().copied().collect(), job)? } else { Vec::new() };
    let mut best: Option<Outcome> = None;
    let mut spent = 0;
    for (index, recipe) in RECIPES.iter().enumerate().filter(|(_, recipe)| !recipe.pairs || !couples.is_empty()).collect::<Vec<_>>() {
        if spent > EFFORT || job.cancelled() || index >= knob("RECIPES", 5) as usize {
            break;
        }
        let tried = loop {
            let chosen: &[Couple] = if recipe.pairs { &couples } else { &[] };
            match attempt(request, *recipe, &starts, chosen, best.as_ref().map(|best| best.open), checkpoints)? {
                Tried::Done { best, effort } => {
                    spent += effort;
                    break best;
                }
                Tried::Faulty(bad) => {
                    let mut index = 0;
                    couples.retain(|_| {
                        index += 1;
                        !bad.contains(&(index - 1))
                    });
                }
            }
        };
        eprintln!("MESH recipe {index} open {:?} at {:?}", tried.as_ref().map(|tried| tried.open), job.elapsed());
        if let Some(tried) = tried.filter(|tried| best.as_ref().is_none_or(|best| tried.open < best.open)) {
            best = Some(tried);
        }
        if best.as_ref().is_some_and(|best| best.open == 0) {
            break;
        }
    }
    Ok(best.map_or_else(Vec::new, |best| best.entries))
}

fn retie(mesh: &mut Mesh<'_>, board: &Board, base_tracks: usize) {
    let mut bare = board.clone();
    bare.tracks.truncate(base_tracks);
    let data = ConnectivityData::build(&mut bare);
    for index in 0..mesh.nets.len() {
        let net = &mesh.nets[index];
        if !net.poured && net.groups > 0 {
            continue;
        }
        let ties = nets::ties(&bare, &data, mesh.lattice, &mesh.walls[net.style], net, base_tracks);
        let net = &mut mesh.nets[index];
        (net.terminals, net.groups, net.zones, net.cover) = (ties.terminals, ties.groups, ties.zones, ties.cover);
        mesh.unreachable.retain(|&(other, _)| other != index);
    }
}

struct Attempt<'a, 'm> {
    request: &'a Request<'a>,
    base: &'a Board,
    couples: &'a [Couple],
    judge: Judge<'a>,
    mesh: Mesh<'m>,
}

impl Attempt<'_, '_> {
    fn outcome(&self) -> Outcome {
        let connections = &self.request.plan.connections;
        let mut entries = lay::entries(&self.mesh, self.base, connections);
        entries.extend(couples::entries(self.couples, self.base, connections));
        let open = self.mesh.open();
        if open == 0 {
            let joined: BTreeSet<usize> = entries.iter().flat_map(|entry| &entry.of).copied().collect();
            let poured = (0..connections.len()).filter(|index| !joined.contains(index) && !self.request.plan.windows.contains_key(&connections[*index].net));
            if let Some(first) = entries.first_mut() {
                first.of.extend(poured);
            }
        }
        Outcome { open, entries }
    }

    fn look(&mut self) -> Option<Verdict> {
        let first = lay::lay(&self.mesh, self.base);
        let placed = self.judge.placed(&self.mesh, &first);
        self.mesh.remove(&placed.bad);
        let laid = lay::lay(&self.mesh, self.base);
        let board = self.judge.pour(&laid)?;
        let mut verdict = self.judge.poured(&self.mesh, &laid, &board);
        retie(&mut self.mesh, &board, self.base.tracks.len());
        for scar in placed.scars {
            self.mesh.scar(&scar);
        }
        verdict.couples.extend(placed.couples);
        verdict.unowned += placed.bad.len();
        Some(verdict)
    }

    fn inspect(&mut self) -> Option<Verdict> {
        let laid = lay::lay(&self.mesh, self.base);
        let placed = self.judge.placed(&self.mesh, &laid);
        if placed.faults() > 0 {
            return Some(placed).filter(|_| !self.request.job.cancelled());
        }
        let board = self.judge.pour(&laid)?;
        let poured = self.judge.poured(&self.mesh, &laid, &board);
        retie(&mut self.mesh, &board, self.base.tracks.len());
        Some(poured).filter(|_| !self.request.job.cancelled())
    }

    fn settle(&mut self, mut changes: Vec<Change>, looks: &mut usize) -> usize {
        while !changes.is_empty() {
            let verdict = if *looks > 0 { self.inspect() } else { None };
            *looks = looks.saturating_sub(1);
            let Some(verdict) = verdict else {
                self.mesh.revert(&changes, &mut Vec::new());
                return 0;
            };
            if verdict.faults() == 0 && self.mesh.open() == 0 {
                return changes.len();
            }
            let named: BTreeSet<usize> = verdict.bad.iter().map(|&(net, _)| net).collect();
            let (undone, mut kept): (Vec<Change>, Vec<Change>) = changes.into_iter().partition(|change| named.contains(&change.net));
            if undone.is_empty() && kept.len() > 1 {
                let later = kept.split_off(kept.len() / 2);
                self.mesh.revert(&later, &mut kept);
                let settled = self.settle(kept, looks);
                let later = self.mesh.apply(later);
                return settled + self.settle(later, looks);
            }
            if undone.is_empty() {
                self.mesh.revert(&kept, &mut Vec::new());
                return 0;
            }
            self.mesh.revert(&undone, &mut kept);
            changes = kept;
        }
        0
    }

    fn polish(&mut self, via_cost: u32, stopped: &dyn Fn() -> bool) -> Option<Outcome> {
        let mut finest = None;
        for round in 0..POLISHES {
            let vias = self.mesh.vias();
            let changes = self.mesh.polish(via_cost, stopped);
            let count = changes.len();
            let mut looks = LOOKS;
            let settled = self.settle(changes, &mut looks);
            if settled > 0 {
                self.inspect()?;
                finest = Some(self.outcome());
            }
            let now = self.mesh.vias();
            eprintln!("MESH polish {round} vias {vias} to {now}, {settled} of {count} nets changed at {:?}", self.request.job.elapsed());
            if stopped() || 100 * (vias - now.min(vias)) < vias {
                break;
            }
        }
        finest
    }

    fn harvest(&mut self, nets: &[Net]) -> Option<Outcome> {
        let kept = std::mem::replace(&mut self.mesh.nets, nets.to_vec());
        let unreachable = self.mesh.unreachable.clone();
        let mut outcome = None;
        for _ in 0..CHECKS {
            let Some(verdict) = self.inspect() else { break };
            if verdict.bad.is_empty() {
                outcome = Some(()).filter(|()| verdict.couples.is_empty()).map(|()| self.outcome());
                break;
            }
            self.mesh.forget(&verdict.bad);
        }
        self.mesh.nets = kept;
        self.mesh.unreachable = unreachable;
        outcome
    }
}

fn attempt(request: &Request<'_>, recipe: Recipe, starts: &BTreeMap<i32, V2>, couples: &[Couple], beaten: Option<usize>, checkpoints: &mut Checkpoints) -> Result<Tried, CommandError> {
    let Request { plan, base: before, inputs, spec, job } = *request;
    let clock = Instant::now();
    let base = &couples::with_couples(before, couples);
    let judge = Judge::new(plan, before, base, couples::owners(couples), inputs, job);
    let mut judged = clock.elapsed() * 3;
    let survey = setup::Survey { plan, base, inputs, starts, recipe };
    let (mut tool, styles) = survey.styles(&mut spec.borrow_mut())?;
    let lattice = survey.lattice(&styles);
    let mut mesh = survey.mesh(&lattice, styles, &mut tool, spec, &judge.bridged);
    drop(tool);
    retie(&mut mesh, base, base.tracks.len());
    eprintln!("MESH lattice {}x{}x{} pitch {} nets {} couples {} set up in {:?}", lattice.nx, lattice.ny, lattice.layers.len(), lattice.pitch, mesh.nets.len(), couples.len(), clock.elapsed());
    let mut order: Vec<usize> = (0..mesh.nets.len()).collect();
    order.sort_by_key(|&index| (mesh.nets[index].bounds(&lattice).map_or(0, |bounds| bounds.span()), index));
    let mut run = Attempt { request, base, couples, judge, mesh };
    let mut best: Option<(usize, usize, Vec<Net>)> = None;
    let mut kept: Option<Outcome> = None;
    let mut keep = |outcome: Option<Outcome>, kept: &mut Option<Outcome>| {
        let Some(outcome) = outcome.filter(|outcome| kept.as_ref().is_none_or(|kept| outcome.open < kept.open)) else { return };
        if beaten.is_none_or(|beaten| outcome.open < beaten) {
            checkpoints.accept(plan, before, inputs, &outcome.entries, job);
        }
        *kept = Some(outcome);
    };
    let mut harvested = job.elapsed();
    for check in 0..CHECKS {
        let margin = judged * if kept.is_some() { RESERVE } else { FIRST_RESERVE };
        let stopped = || job.cancelled() || job.search_time_left().is_some_and(|left| left < margin);
        run.mesh.negotiate(&order, check == 0, if check == 0 { FIRST_PRESSURE } else { REPAIR_PRESSURE * check as u32 }, &stopped);
        let left = run.mesh.prune();
        if best.as_ref().is_some_and(|&(_, at, _)| check > at + PATIENCE) {
            break;
        }
        let looked = Instant::now();
        let Some(verdict) = run.look() else { break };
        judged = looked.elapsed();
        job.note_check(judged);
        if !verdict.couples.is_empty() && !job.cancelled() {
            return Ok(Tried::Faulty(verdict.couples));
        }
        let (open, faults) = (run.mesh.open(), verdict.faults());
        eprintln!("MESH check {check} pruned {left} open {open} faults {faults} judged in {judged:?} at {:?}", job.elapsed());
        if faults == 0 && !job.cancelled() {
            keep(Some(run.outcome()), &mut kept);
        }
        run.mesh.learn(verdict);
        if best.as_ref().is_none_or(|(least, ..)| open + faults < *least) {
            best = Some((open + faults, check, run.mesh.nets.clone()));
        }
        if open + faults == 0 || stopped() {
            break;
        }
        if job.elapsed() > harvested + HARVEST_EVERY.max(judged * 10) {
            let nets = run.mesh.nets.clone();
            keep(run.harvest(&nets), &mut kept);
            harvested = job.elapsed();
        }
    }
    if let Some((least, _, nets)) = best
        && kept.as_ref().is_none_or(|kept| least < kept.open)
    {
        keep(run.harvest(&nets), &mut kept);
    }
    if kept.as_ref().is_some_and(|kept| kept.open == 0) && run.mesh.open() == 0 && knob("POLISH", 1) == 1 {
        let margin = judged * RESERVE;
        let stopped = || job.cancelled() || job.search_time_left().is_some_and(|left| left < margin);
        let via_cost = knob("VIAP", 6_000_000) / lattice.pitch as u32 * search::STEP;
        if let Some(finest) = run.polish(via_cost, &stopped) {
            checkpoints.accept(plan, before, inputs, &finest.entries, job);
            kept = Some(finest);
        }
    }
    Ok(Tried::Done { best: kept, effort: run.mesh.effort() })
}
