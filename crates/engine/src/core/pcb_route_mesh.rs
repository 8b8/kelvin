use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use crate::geom::V2;
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::connectivity::ConnectivityData;
use crate::router::pns_kicad_iface::BoardChange;

use super::CommandError;
use super::job::Job;
use super::pcb_route::RouterInputs;
use super::pcb_route_auto::{Checked, Checkpoints, Plan};
use super::pcb_route_spec::Spec;

mod couples;
mod crew;
mod distance;
mod ground;
mod halo;
mod heap;
mod hunt;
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
mod warm;
mod ways;
mod web;

use couples::Couple;
use hunt::Hunt;
use judge::{Judge, Verdict};
use negotiate::Mesh;
use nets::Net;
use warm::Warm;
use polish::Change;

const CHECKS: usize = 10;
const FIRST_PRESSURE: u32 = 300;
const REPAIR_PRESSURE: u32 = 6_000;
const PATIENCE: usize = 4;
const HARVESTS: usize = 30;
const FIRST_HARVEST: usize = 40_000_000;
const POLISHES: usize = 8;
const LOOKS: usize = 40;
const POLISHED_VIA_LENGTH: i32 = 6_000_000;
const CROWDED: usize = 3_000;
const EFFORT: usize = 400_000_000;

#[derive(Clone, Copy)]
struct Recipe {
    cells: i32,
    via_length: i32,
    first_via_length: i32,
}

const RECIPES: [Recipe; 4] = [
    Recipe { cells: 4, via_length: 1_500_000, first_via_length: 12_000_000 },
    Recipe { cells: 6, via_length: 1_500_000, first_via_length: 6_000_000 },
    Recipe { cells: 4, via_length: 800_000, first_via_length: 800_000 },
    Recipe { cells: 5, via_length: 1_500_000, first_via_length: 1_500_000 },
];

struct Tried {
    effort: usize,
    open: Option<usize>,
    bad: BTreeSet<usize>,
    stray: BTreeSet<Kiid>,
    state: Option<(Board, Warm)>,
}

pub(super) struct Request<'a> {
    pub(super) plan: &'a Plan,
    pub(super) base: &'a Board,
    pub(super) inputs: &'a RouterInputs,
    pub(super) spec: &'a RefCell<Spec>,
    pub(super) job: &'a Job,
}

fn starts(plan: &Plan, base: &Board, spec: &Spec) -> BTreeMap<i32, V2> {
    let kept = |net: i32| !plan.windows.contains_key(&net) && !spec.net(net).is_some_and(|net| net.counted);
    let mut starts: BTreeMap<i32, V2> = BTreeMap::new();
    for connection in plan.connections.iter().filter(|connection| kept(connection.net)) {
        starts.entry(connection.net).or_insert(connection.from);
    }
    for &net in plan.plane_nets.iter().filter(|&&net| kept(net)) {
        let pads = base.footprints.iter().flat_map(|footprint| &footprint.pads).filter(|pad| pad.net == net);
        if let Some(at) = pads.map(|pad| pad.pos).next() {
            starts.entry(net).or_insert(at);
        }
    }
    starts
}

pub(super) fn route(request: &Request<'_>, checkpoints: &mut Checkpoints) -> Result<(), CommandError> {
    let Request { plan, base, inputs, spec, job } = *request;
    let starts = starts(plan, base, &spec.borrow());
    if starts.is_empty() {
        return Ok(());
    }
    let crowded = plan.connections.len() > CROWDED;
    let recipes = RECIPES.map(|recipe| if crowded { Recipe { first_via_length: recipe.via_length, ..recipe } } else { recipe });
    let mut hunt = Hunt::of(request, &starts, couples::couples(base, inputs, &starts.keys().copied().collect(), job)?);
    let mut best = recipes[0];
    for recipe in recipes {
        if hunt.is_over(checkpoints) {
            return Ok(());
        }
        if hunt.with(recipe, checkpoints)? {
            best = recipe;
        }
    }
    if hunt.kept.is_empty() || hunt.is_over(checkpoints) {
        return Ok(());
    }
    hunt.alone(best, checkpoints)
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

struct Desk<'a> {
    request: &'a Request<'a>,
    base: &'a Board,
    couples: &'a [&'a Couple],
    judge: Judge<'a>,
}

impl Desk<'_> {
    fn without_couples(&self, mesh: &Mesh<'_>, faulty: &BTreeSet<usize>) -> Checked {
        let mut checked = self.checked(mesh);
        let nets: BTreeSet<i32> = faulty.iter().flat_map(|&couple| self.couples[couple].nets).collect();
        let lies_on = |change: &BoardChange| matches!(change, BoardChange::Add { item, .. } if nets.contains(&item.net()));
        checked.log.retain(|entry| !entry.changes.iter().any(lies_on));
        checked.open += nets.len();
        checked.pairs -= faulty.len();
        checked
    }

    fn checked(&self, mesh: &Mesh<'_>) -> Checked {
        let plan = self.request.plan;
        let mut log = lay::entries(mesh, self.base, &plan.connections);
        log.extend(couples::entries(self.couples, self.base, &plan.connections));
        let open = mesh.open();
        if open == 0 {
            let joined: BTreeSet<usize> = log.iter().flat_map(|entry| &entry.of).copied().collect();
            let meshed: BTreeSet<i32> = mesh.nets.iter().map(|net| net.code).collect();
            let poured = (0..plan.connections.len()).filter(|index| !joined.contains(index) && meshed.contains(&plan.connections[*index].net));
            if let Some(first) = log.first_mut() {
                first.of.extend(poured);
            }
        }
        Checked { open, pairs: self.couples.len(), log }
    }

    fn offer(&self, mesh: &Mesh<'_>, checkpoints: &mut Checkpoints) -> bool {
        let Request { plan, base, inputs, job, .. } = *self.request;
        checkpoints.offer(plan, base, inputs, self.checked(mesh), job)
    }

    fn look(&self, mesh: &mut Mesh<'_>) -> Option<Verdict> {
        let placed = self.judge.placed(mesh, &lay::lay(mesh, self.base));
        mesh.remove(&placed.bad);
        let laid = lay::lay(mesh, self.base);
        let board = self.judge.pour(&laid)?;
        let mut verdict = self.judge.poured(mesh, &laid, &board);
        retie(mesh, &board, self.base.tracks.len());
        placed.scars.iter().for_each(|scar| mesh.scar(scar));
        verdict.couples.extend(placed.couples);
        verdict.unowned += placed.bad.len();
        Some(verdict).filter(|_| !self.request.job.cancelled())
    }

    fn inspect(&self, mesh: &mut Mesh<'_>) -> Option<Verdict> {
        let laid = lay::lay(mesh, self.base);
        let placed = self.judge.placed(mesh, &laid);
        if placed.faults() > placed.couples.len() {
            return Some(placed).filter(|_| !self.request.job.cancelled());
        }
        let board = self.judge.pour(&laid)?;
        let mut poured = self.judge.poured(mesh, &laid, &board);
        poured.couples.extend(placed.couples);
        retie(mesh, &board, self.base.tracks.len());
        Some(poured).filter(|_| !self.request.job.cancelled())
    }

    fn has_time(&self) -> bool {
        let job = self.request.job;
        !self.couples.is_empty() && job.search_time_left().is_none_or(|left| left > job.elapsed())
    }

    fn harvest(&self, mesh: &mut Mesh<'_>, checkpoints: &mut Checkpoints) {
        if self.has_time() {
            return;
        }
        let live = mesh.nets.clone();
        let unreachable = mesh.unreachable.clone();
        mesh.prune();
        for _ in 0..HARVESTS {
            let Some(verdict) = self.inspect(mesh) else { break };
            if verdict.bad.is_empty() {
                let Request { plan, base, inputs, job, .. } = *self.request;
                checkpoints.offer(plan, base, inputs, self.without_couples(mesh, &verdict.couples), job);
                break;
            }
            mesh.remove(&verdict.bad);
        }
        mesh.adopt(live);
        mesh.unreachable = unreachable;
    }

    fn settle(&self, mesh: &mut Mesh<'_>, mut changes: Vec<Change>, looks: &mut usize) -> usize {
        while !changes.is_empty() {
            let verdict = if *looks > 0 { self.inspect(mesh) } else { None };
            *looks = looks.saturating_sub(1);
            let Some(verdict) = verdict else {
                mesh.revert(&changes, &mut Vec::new());
                return 0;
            };
            if verdict.faults() == 0 && mesh.open() == 0 {
                return changes.len();
            }
            let named: BTreeSet<usize> = verdict.bad.iter().map(|&(net, _)| net).collect();
            let (undone, mut kept): (Vec<Change>, Vec<Change>) = changes.into_iter().partition(|change| named.contains(&change.net));
            if undone.is_empty() && kept.len() > 1 {
                let later = kept.split_off(kept.len() / 2);
                mesh.revert(&later, &mut kept);
                let settled = self.settle(mesh, kept, looks);
                let later = mesh.apply(later);
                return settled + self.settle(mesh, later, looks);
            }
            if undone.is_empty() {
                mesh.revert(&kept, &mut Vec::new());
                return 0;
            }
            mesh.revert(&undone, &mut kept);
            changes = kept;
        }
        0
    }

    fn polish(&self, mesh: &mut Mesh<'_>, via_cost: u32, checkpoints: &mut Checkpoints) {
        let job = self.request.job;
        for _ in 0..POLISHES {
            let vias = mesh.vias();
            let changes = mesh.polish(via_cost);
            let settled = self.settle(mesh, changes, &mut LOOKS.clone());
            if settled > 0 && self.inspect(mesh).is_some_and(|verdict| verdict.faults() == 0) {
                self.offer(mesh, checkpoints);
            }
            let now = mesh.vias();
            if job.cancelled() || 100 * vias.saturating_sub(now) < vias {
                break;
            }
        }
    }
}

fn attempt(request: &Request<'_>, recipe: Recipe, starts: &BTreeMap<i32, V2>, couples: &[&Couple], warm: Option<Warm>, last: bool, checkpoints: &mut Checkpoints) -> Result<Tried, CommandError> {
    let Request { plan, base: before, inputs, spec, job } = *request;
    let base = &couples::with_couples(before, couples);
    let judge = Judge::new(plan, before, base, couples::owners(couples), inputs, job);
    let survey = setup::Survey { plan, base, inputs, starts, recipe, coupled: base.tracks.len() - before.tracks.len(), job };
    let (tool, styles) = survey.styles(&mut spec.borrow_mut())?;
    let mut crew = crew::Crew::of(tool, &plan.world_board(base), inputs)?;
    let Some(lattice) = survey.lattice(&styles) else {
        return Ok(Tried { effort: 0, open: None, bad: BTreeSet::new(), stray: BTreeSet::new(), state: None });
    };
    let mut mesh = survey.mesh(&lattice, styles, &mut crew, spec, &judge.bridged);
    drop(crew);
    if job.cancelled() {
        return Ok(Tried { effort: 0, open: None, bad: BTreeSet::new(), stray: BTreeSet::new(), state: None });
    }
    retie(&mut mesh, base, base.tracks.len());
    let mut order: Vec<usize> = (0..mesh.nets.len()).collect();
    order.sort_by_key(|&index| (mesh.nets[index].bounds(&lattice).map_or(0, |bounds| bounds.span()), index));
    let desk = Desk { request, base, couples, judge };
    let mut best: Option<(usize, usize, Vec<Net>)> = None;
    let mut next = FIRST_HARVEST;
    let (mut clean, mut halved) = (false, false);
    let mut steady = (usize::MAX / 4, 0);
    let first = usize::from(warm.is_some_and(|warm| warm.into(&mut mesh)));
    let ended = |mesh: Mesh<'_>, open: Option<usize>, bad: BTreeSet<usize>| Tried { effort: mesh.effort(), open, bad, stray: BTreeSet::new(), state: Some((desk.judge.with_copper(&lay::lay(&mesh, base)), Warm::of(mesh))) };
    for check in first..CHECKS {
        let mut between = |mesh: &mut Mesh<'_>| {
            let empty_late = || checkpoints.held_open().is_none() && job.search_time_left().is_some_and(|left| left < job.elapsed() / 2);
            let hurried = !halved && if couples.is_empty() { empty_late() } else { !desk.has_time() };
            halved |= hurried;
            if hurried || mesh.effort() >= next {
                desk.harvest(mesh, checkpoints);
                next = mesh.effort() + (mesh.effort() / 2).max(FIRST_HARVEST);
            }
        };
        mesh.negotiate(&order, check == 0, if check == 0 { FIRST_PRESSURE } else { REPAIR_PRESSURE * check as u32 }, &mut between);
        mesh.prune();
        if best.as_ref().is_some_and(|&(_, at, _)| check > at + PATIENCE) {
            break;
        }
        let Some(verdict) = desk.look(&mut mesh) else { break };
        if !verdict.couples.is_empty() || !verdict.stray.is_empty() {
            return Ok(Tried { stray: verdict.stray, ..ended(mesh, None, verdict.couples) });
        }
        let (open, faults) = (mesh.open(), verdict.faults());
        if faults == 0 {
            desk.offer(&mesh, checkpoints);
        }
        mesh.learn(verdict);
        if best.as_ref().is_none_or(|(least, ..)| open + faults < *least) {
            best = Some((open + faults, check, mesh.nets.clone()));
            if open + faults > 0 && mesh.effort() > FIRST_HARVEST {
                desk.harvest(&mut mesh, checkpoints);
            }
        }
        if 4 * (open + faults) <= 3 * steady.0 {
            steady = (open + faults, check);
        }
        clean = open + faults == 0;
        if clean || !couples.is_empty() && check > steady.1 + 1 {
            break;
        }
    }
    if clean && last {
        desk.polish(&mut mesh, (POLISHED_VIA_LENGTH / lattice.pitch) as u32 * search::STEP, checkpoints);
    } else if let Some((_, _, nets)) = best.filter(|_| !clean) {
        mesh.adopt(nets);
        desk.harvest(&mut mesh, checkpoints);
    }
    let blockers = couples::blockers(couples, &mesh, |stuck| {
        let starts = &starts.iter().filter(|(net, _)| stuck.contains(net)).map(|(&net, &at)| (net, at)).collect();
        ways::in_the_way(&setup::Survey { base: before, starts, coupled: 0, ..survey }, spec, &desk.judge.bridged, couples, &mesh)
    })?;
    let open = mesh.open();
    Ok(ended(mesh, Some(open), blockers))
}
