use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use crate::geom::V2;
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::board_outline::update_board_outline;
use crate::pcb::connectivity::ConnectivityData;
use crate::pcb::drc::code::DrcCode;
use crate::pcb::item::Drawing;
use crate::pcb::layer::PcbLayerId;
use crate::pcb::drc::report::{MarkerLayer, Violation};
use crate::router::pns_kicad_iface::net_handle;

use super::CommandError;
use super::job::Job;
use super::pcb_route::RouterInputs;
use super::pcb_route_auto::{Entry, Plan, planes};
use super::pcb_route_limits::{apply_to_board, written};
use super::pcb_route_spec::Spec;
use super::pcb_route_verify::{PLACEMENT, SIZES, violations};

mod distance;
mod ground;
mod halo;
mod heap;
mod lattice;
mod lay;
mod negotiate;
mod nets;
mod openings;
mod search;
mod stubs;
mod style;
mod walls;

use lattice::Lattice;
use negotiate::Mesh;
use nets::Net;
use style::{Gaps, Style};
use walls::Mason;

fn knob(name: &str, or: u32) -> u32 {
    std::env::var(name).ok().and_then(|text| text.parse().ok()).unwrap_or(or)
}

const CELLS: i32 = 4;
const FEW_CELLS: i32 = 2;
const MOST_NODES: i64 = 10_000_000;
const FINEST: i32 = 25_000;
const COARSEST: i32 = 200_000;
const VIA_LENGTH: i32 = 1_500_000;
const PLANE_COST: u32 = 6 * search::STEP;
const CHECKS: usize = 10;
const FIRST_PRESSURE: u32 = 300;
const REPAIR_PRESSURE: u32 = 3_000;
const OPENING: u16 = 3_000;
const PATIENCE: usize = 4;
const SCAR: u16 = 4_000;
const SCAR_REACH: i32 = 3;

fn layer_costs(plan: &Plan, lattice: &Lattice) -> Vec<u32> {
    let outer = [0, lattice.layers.len() - 1];
    lattice.layers.iter().enumerate().map(|(index, layer)| if plan.planes().contains(layer) && !outer.contains(&index) { PLANE_COST } else { search::STEP }).collect()
}

fn with_copper(base: &Board, laid: &[lay::Laid]) -> Board {
    let mut board = base.clone();
    laid.iter().for_each(|laid| apply_to_board(&mut board, &laid.changes));
    board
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

const POURED: [DrcCode; 4] = [DrcCode::DanglingTrack, DrcCode::DanglingVia, DrcCode::StarvedThermal, DrcCode::SoldermaskBridge];

type Issue = (DrcCode, Vec<Kiid>, Option<PcbLayerId>);

fn layer_of(violation: &Violation) -> Option<PcbLayerId> {
    match violation.layer {
        MarkerLayer::Board(layer) => Some(layer),
        MarkerLayer::DrawingSheet => None,
    }
}

fn issue(violation: &Violation) -> Issue {
    let mut items = violation.items.clone();
    items.sort_unstable();
    (violation.code, items, layer_of(violation))
}

struct Judge<'a> {
    plan: &'a Plan,
    base: &'a Board,
    inputs: &'a RouterInputs,
    job: &'a Job,
    before: BTreeSet<Issue>,
    bridged: BTreeSet<Kiid>,
}

impl<'a> Judge<'a> {
    fn new(plan: &'a Plan, base: &'a Board, inputs: &'a RouterInputs, job: &'a Job) -> Judge<'a> {
        let mut judge = Judge { plan, base, inputs, job, before: BTreeSet::new(), bridged: BTreeSet::new() };
        let zones: Vec<u32> = (0..base.zones.len() as u32).collect();
        let found = judge.pour(&[]).map(|board| judge.check(board, &POURED, &zones)).unwrap_or_default();
        judge.before = found.iter().map(issue).collect();
        let drawings = base.drawings.iter().chain(base.footprints.iter().flat_map(|footprint| &footprint.drawings));
        let shapes: BTreeSet<Kiid> = drawings.filter_map(|drawing| match drawing {
            Drawing::Shape(shape) => Some(shape.uuid),
            _ => None,
        }).collect();
        judge.bridged = found.iter().filter(|violation| violation.code == DrcCode::SoldermaskBridge).flat_map(|violation| &violation.items).filter(|id| shapes.contains(id)).copied().collect();
        judge
    }

    fn check(&self, board: Board, codes: &[DrcCode], filled: &[u32]) -> Vec<Violation> {
        let mut found = violations(&self.plan.file, self.inputs.project_file(), self.inputs.rules(), board, Some(codes), filled, self.job);
        found.retain(|violation| violation.code != DrcCode::SoldermaskBridge || !violation.items.iter().any(|id| self.bridged.contains(id)));
        found
    }

    fn placed(&self, mesh: &mut Mesh<'_>, laid: &[lay::Laid]) -> BTreeSet<(usize, usize)> {
        let codes: Vec<DrcCode> = PLACEMENT.iter().chain(&SIZES).copied().collect();
        let found = self.check(with_copper(self.base, laid), &codes, &[]);
        self.blame(mesh, laid, found).0
    }

    fn pour(&self, laid: &[lay::Laid]) -> Option<Board> {
        let mut board = with_copper(self.base, laid);
        planes::refill(&mut board, self.inputs, self.job, false).ok()?;
        Some(board)
    }

    fn poured(&self, mesh: &mut Mesh<'_>, laid: &[lay::Laid], board: &Board) -> (BTreeSet<(usize, usize)>, bool) {
        let zones: Vec<u32> = (0..board.zones.len() as u32).collect();
        let mut found = self.check(board.clone(), &POURED, &zones);
        let new: BTreeSet<Kiid> = laid.iter().flat_map(|laid| laid.changes.iter().filter_map(written)).map(|item| item.uuid()).collect();
        found.retain(|violation| violation.code != DrcCode::SoldermaskBridge || violation.items.iter().any(|id| new.contains(id)));
        found.retain(|violation| !self.before.contains(&issue(violation)));
        self.blame(mesh, laid, found)
    }

    fn blame(&self, mesh: &mut Mesh<'_>, laid: &[lay::Laid], found: Vec<Violation>) -> (BTreeSet<(usize, usize)>, bool) {
        let owner: BTreeMap<_, _> = laid.iter().flat_map(|laid| laid.changes.iter().filter_map(written).map(move |item| (item.uuid(), (laid.net, laid.path)))).collect();
        let mut bad = BTreeSet::new();
        let mut unjoined = false;
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for violation in found {
            *kinds.entry(violation.code.title()).or_default() += 1;
            eprintln!("MESH  fault {:?} {} at {:?} nets {:?}", violation.code, violation.message, violation.position, violation.items.iter().filter_map(|id| owner.get(id)).map(|&(net, _)| &self.base.nets[mesh.nets[net].code as usize]).collect::<Vec<_>>());
            let index = layer_of(&violation).and_then(|layer| mesh.lattice.layer_index(layer));
            let layers = index.map_or(0..mesh.lattice.layers.len() + 1, |index| index..index + 1);
            if let Some(&own) = violation.items.iter().filter_map(|id| owner.get(id)).max() {
                bad.insert(own);
                mesh.scar(layers, mesh.lattice.nearest(violation.position), SCAR_REACH, SCAR);
            } else if violation.code == DrcCode::StarvedThermal
                && let Some(pad) = self.base.footprints.iter().flat_map(|footprint| &footprint.pads).find(|pad| violation.items.contains(&pad.uuid))
            {
                if let Some(layer) = layer_of(&violation).filter(|_| violation.message.contains(ISOLATED)) {
                    mesh.detach(pad.net, layer, violation.position);
                    unjoined = true;
                    continue;
                }
                let room = self.base.zones.iter().filter(|zone| zone.net == pad.net).map(|zone| zone.thermal_gap + zone.min_thickness + zone.clearance).max().unwrap_or(0);
                let reach = (pad.bounding_radius(self.base.design.max_error) + room + mesh.styles[0].width[0] / 2) / mesh.lattice.pitch + 1;
                let at = mesh.lattice.nearest(pad.pos);
                let near = mesh.passing(pad.net, layers.clone(), at, reach);
                unjoined |= near.is_empty();
                bad.extend(near);
                mesh.scar(layers, at, reach, SPOKE_SCAR);
                mesh.scar(mesh.lattice.layers.len()..mesh.lattice.layers.len() + 1, at, reach, SPOKE_SCAR);
            }
        }
        eprintln!("MESH faults {kinds:?}");
        (bad, unjoined)
    }
}

const ISOLATED: &str = "spokes connected to isolated island";
const SPOKE_SCAR: u16 = 500;

pub(super) fn route(plan: &Plan, base: &Board, inputs: &RouterInputs, spec: &RefCell<Spec>, job: &Job) -> Result<Vec<Entry>, CommandError> {
    let clock = std::time::Instant::now();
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
    if starts.is_empty() {
        return Ok(Vec::new());
    }
    let mut area = update_board_outline(base).bbox(0);
    for pad in base.footprints.iter().flat_map(|footprint| &footprint.pads) {
        area.merge_point(pad.pos);
    }
    let layers = base.enabled_layers.cu_stack();
    let mut tool = inputs.build(&plan.world_board(base))?;
    tool.use_command_settings();
    let board_least = tool.board_min_track_width();
    let presets = style::preset_vias(base, inputs.project_file());
    let mut styles: Vec<Style> = Vec::new();
    let mut members: Vec<Vec<i32>> = Vec::new();
    let mut style_of = BTreeMap::new();
    for (&net, &at) in &starts {
        let narrowest: Vec<i32> = layers.iter().map(|&layer| tool.width_rule_min(at, net_handle(net), layer).unwrap_or(0).max(board_least)).collect();
        let style = Style::of(plan, &mut spec.borrow_mut(), &layers, net, at, &narrowest, &presets);
        let index = styles.iter().position(|known| *known == style).unwrap_or_else(|| {
            styles.push(style);
            members.push(Vec::new());
            styles.len() - 1
        });
        members[index].push(net);
        style_of.insert(net, index);
    }
    let unit = styles.iter().zip(&members).filter(|(_, nets)| 20 * nets.len() >= starts.len()).map(|(style, _)| style.unit()).min().unwrap_or(COARSEST);
    let pitch_at = |cells: i32| (unit / cells.max((unit + COARSEST - 1) / COARSEST)).max(FINEST);
    let nodes = |pitch: i32| area.width() / i64::from(pitch) * (area.height() / i64::from(pitch)) * layers.len() as i64;
    let pitch = Some(pitch_at(knob("CELLS", CELLS as u32) as i32)).filter(|&pitch| nodes(pitch) < MOST_NODES).unwrap_or(pitch_at(FEW_CELLS));
    let lattice = Lattice::over(&area, pitch, lattice::phase(base, pitch), layers);
    eprintln!("MESH pitch {pitch} lattice {}x{}x{} styles {} nets {}", lattice.nx, lattice.ny, lattice.layers.len(), styles.len(), starts.len());
    for style in &styles {
        eprintln!("MESH style {style:?}");
    }
    let mut mason = Mason { ties: walls::Ties::of(base), lattice: &lattice, tool: &mut tool, board: base, spec };
    let walls: Vec<_> = styles.iter().zip(&members).map(|(style, nets)| mason.build(style, nets)).collect();
    eprintln!("MESH walls at {:.1} s", clock.elapsed().as_secs_f64());
    let mut surveyor = stubs::Surveyor { lattice: &lattice, tool: &mut tool, board: base };
    let stubs: Vec<_> = starts.keys().map(|&code| surveyor.stubs(code, &styles[style_of[&code]], &walls[style_of[&code]])).collect();
    eprintln!("MESH stubs {} at {:.1} s", stubs.iter().map(Vec::len).sum::<usize>(), clock.elapsed().as_secs_f64());
    let every: BTreeSet<i32> = base.zones.iter().filter(|zone| !zone.is_rule_area).map(|zone| zone.net).collect();
    let nets = starts.keys().zip(stubs).map(|(&code, stubs)| Net::unset(code, style_of[&code], lattice.layers.iter().enumerate().filter(|&(_, &layer)| plan.allows(code, layer)).fold(0, |mask, (index, _)| mask | 1 << index), every.contains(&code), stubs)).collect();
    let mut mesh = Mesh::new(&lattice, styles, walls, nets, layer_costs(plan, &lattice), (knob("VIAL", VIA_LENGTH as u32) / pitch as u32) * search::STEP, &Gaps::of(base, inputs.project_file()));
    let room = mesh.styles.iter().map(|style| style.width[0] / 2).max().unwrap_or(0);
    let judge = Judge::new(plan, base, inputs, job);
    openings::price_openings(base, &judge.bridged, &lattice, room, OPENING, &mut mesh.history);
    retie(&mut mesh, base, base.tracks.len());
    let mut order: Vec<usize> = (0..mesh.nets.len()).collect();
    order.sort_by_key(|&index| (mesh.nets[index].bounds(&lattice).map_or(0, |bounds| bounds.span()), index));
    let stopped = || job.cancelled();
        let mut best: Option<(usize, usize, Vec<Net>)> = None;
    for check in 0..knob("CHECKS", CHECKS as u32) as usize {
        let left = mesh.negotiate(&order, check == 0, if check == 0 { knob("FIRST", FIRST_PRESSURE) } else { 2 * REPAIR_PRESSURE * check as u32 }, &stopped);
        let dropped = mesh.prune();
        eprintln!("MESH check {check} left {left} dropped {dropped} unreachable {:?} at {:.1} s", mesh.unreachable, clock.elapsed().as_secs_f64());
        if stopped() || best.as_ref().is_some_and(|&(_, at, _)| check > at + knob("PATIENCE", PATIENCE as u32) as usize) {
            break;
        }
        let first = lay::lay(&mesh, base);
        let misplaced = judge.placed(&mut mesh, &first);
        mesh.remove(&misplaced);
        let laid = lay::lay(&mesh, base);
        let Some(board) = judge.pour(&laid) else { break };
        let (bad, unjoined) = judge.poured(&mut mesh, &laid, &board);
        retie(&mut mesh, &board, base.tracks.len());
        let open = mesh.open();
        for net in &mesh.nets { let (parts, _) = net.parts(&lattice, &net.paths); if parts.len() > 1 { for part in parts.iter().take(5) { eprintln!("MESH  part of {} root {} nodes {} grounded {} {:?}..{:?}", base.nets[net.code as usize], part.root, part.nodes.len(), part.grounded, lattice.place(part.bounds.low.0, part.bounds.low.1), lattice.place(part.bounds.high.0, part.bounds.high.1)); } for path in net.paths.iter().rev().take(5) { let e = |n: u32| (lattice.split(n).0, lattice.at(n), net.cover.as_ref().and_then(|c| c.group(&lattice, n))); eprintln!("MESH   path {:?} -> {:?} len {} vias {:?}", e(path.nodes[0]), e(*path.nodes.last().unwrap()), path.nodes.len(), path.vias(&lattice).collect::<Vec<_>>()); } } }
        for edge in ConnectivityData::build(&mut board.clone()).unconnected_edges() { eprintln!("MESH  edge {} {:?} {:?} {:?} {:?}", base.nets[edge.net as usize], edge.source, edge.source_pos, edge.target, edge.target_pos); }
        eprintln!("MESH poured: {open} open, {} bad, unjoined {unjoined} at {:.1} s", bad.len(), clock.elapsed().as_secs_f64());
        mesh.remove(&bad);
        let faults = misplaced.len() + bad.len() + usize::from(unjoined);
        if best.as_ref().is_none_or(|(least, ..)| open + faults < *least) {
            best = Some((open + faults, check, mesh.nets.clone()));
        }
        if open + faults == 0 {
            break;
        }
    }
    if let Some((_, _, nets)) = best {
        mesh.nets = nets;
    }
    for _ in 0..CHECKS {
        let laid = lay::lay(&mesh, base);
        let mut bad = judge.placed(&mut mesh, &laid);
        if bad.is_empty() && let Some(board) = judge.pour(&laid) {
            bad = judge.poured(&mut mesh, &laid, &board).0;
        }
        if bad.is_empty() {
            break;
        }
        mesh.remove(&bad);
    }
    Ok(lay::entries(&mesh, base, &plan.connections))
}
