use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::geom::V2;
use crate::geom::box2::Box2I;
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::board_connected_item::ItemRef;
use crate::pcb::design_settings::BoardDesignSettings;
use crate::pcb::drc::code::DrcCode;
use crate::pcb::layer::{B_CU, F_CU, PcbLayerId};
use crate::pcb::track::{BoardTrack, Track, Via};

use super::super::CommandError;
use super::super::job::Job;
use super::super::pcb_route::RouterInputs;
use super::super::pcb_route_spec::{Sizes, Spec};
use super::super::pcb_route_verify::window::Window;
use super::super::pcb_route_verify::{PLACEMENT, SIZES};
use super::chip::{Joins, Planes, pitch, signal_layers, surface_pads};
use super::copper;
use super::frame::Frame;
use super::lattice::{Block, SHUT};
use super::outline::Outline;
use super::problem::{Pin, Problem, Rules, SURFACE, Wall, Want};
use super::sites::{assign, is_crowded};
use super::solve::{Full, Solution, Way, solve};
use super::walls::{Walls, pad_outline};

const REPAIRS: usize = 3;
/// Half widths that a rule may ask for before a pin no longer fits among the others.
const WIDER: i32 = 4;
const ROOMY: i32 = 3;
/// Half steps of vias between the pads and the edge of the escape area.
const ROOM_OUTSIDE: i32 = 5;
const NARROWEST: i32 = 90_000;

/// How one pin leaves: copper from the pad to `at` on `layer`. A pin that ends on a plane has the via as `at`.
#[derive(Clone, Debug)]
pub(in crate::core) struct Exit {
    pub(in crate::core) layer: PcbLayerId,
    pub(in crate::core) at: V2,
    pub(in crate::core) to_plane: bool,
    pub(in crate::core) copper: Vec<BoardTrack>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::core) enum Stuck {
    NoViaSite,
    Shut,
    OwnRules,
    Refused,
}

impl Stuck {
    pub(in crate::core) fn why(self) -> &'static str {
        match self {
            Stuck::NoViaSite => "no place for a via of this size beside the pad",
            Stuck::Shut => "every way out is taken by the pins around it",
            Stuck::OwnRules => "its net needs more clearance than the other pins of the chip",
            Stuck::Refused => "the board's rules refuse the copper that was planned",
        }
    }
}

pub(in crate::core) struct PinPlan {
    pub(in crate::core) pad: ItemRef,
    pub(in crate::core) net: i32,
    pub(in crate::core) end: Result<Exit, Stuck>,
}

pub(in crate::core) struct ChipPlan {
    pub(in crate::core) footprint: usize,
    pub(in crate::core) layers: Vec<PcbLayerId>,
    pub(in crate::core) rules: Rules,
    pub(in crate::core) pins: Vec<PinPlan>,
    pub(in crate::core) full: Option<Full>,
    pub(in crate::core) crossings: usize,
    pub(in crate::core) pairs: (usize, usize),
}

impl ChipPlan {
    pub(in crate::core) fn copper(&self) -> impl Iterator<Item = &BoardTrack> {
        self.pins.iter().filter_map(|pin| pin.end.as_ref().ok()).flat_map(|exit| &exit.copper)
    }

    fn lost(&self) -> usize {
        self.pins.iter().filter(|pin| pin.end.is_err()).count()
    }
}

/// One footprint of the board as the solver sees it.
struct Chip {
    footprint: usize,
    frame: Frame,
    layers: Vec<PcbLayerId>,
    pads: Vec<u32>,
    /// The clearance of the net of each pin that wants to leave.
    gaps: Vec<i32>,
    /// The least width that a rule asks of each pin on each layer.
    least: Vec<Vec<i32>>,
}

impl Chip {
    fn fits(&self, pin: usize, rules: &Rules) -> bool {
        self.gaps[pin] <= rules.clearance + rules.width / 4 && self.least[pin].iter().all(|&least| 2 * least <= WIDER * rules.width)
    }

    fn width(&self, pin: usize, layer: usize, rules: &Rules) -> i32 {
        self.least[pin][layer].max(rules.width)
    }
}

pub(in crate::core) struct Planner<'a> {
    inputs: &'a RouterInputs,
    job: &'a Job,
    board: Board,
    design: BoardDesignSettings,
    spec: Spec,
    joins: Joins,
}

fn most_common(values: impl Iterator<Item = Sizes>) -> Option<Sizes> {
    let mut counts: Vec<(Sizes, usize)> = Vec::new();
    for sizes in values {
        match counts.iter_mut().find(|(known, _)| *known == sizes) {
            Some((_, count)) => *count += 1,
            None => counts.push((sizes, 1)),
        }
    }
    let most = counts.iter().map(|&(_, count)| count).max()?;
    counts.into_iter().find(|&(_, count)| count == most).map(|(sizes, _)| sizes)
}

impl<'a> Planner<'a> {
    pub(in crate::core) fn new(board: &Board, inputs: &'a RouterInputs, chips: &[usize], job: &'a Job) -> Planner<'a> {
        let nets: BTreeSet<i32> = chips.iter().flat_map(|&chip| board.footprints[chip].pads.iter().map(|pad| pad.net)).filter(|&net| net > 0).collect();
        let spec = Spec::read(board, inputs.board_file(), inputs.project_file(), inputs.rules(), &nets, Some(job));
        let design = BoardDesignSettings::load(inputs.project_file(), board);
        Planner { inputs, job, board: board.clone(), design, spec, joins: Joins::of(board) }
    }

    /// Plans one chip and keeps its copper, so that the next chip goes around it.
    pub(in crate::core) fn plan(&mut self, footprint: usize) -> Result<Option<ChipPlan>, CommandError> {
        let Some((chip, sizes, pins)) = self.read(footprint) else { return Ok(None) };
        let mut best: Option<ChipPlan> = None;
        let ladder = self.ladder(&chip, &sizes);
        for (step, &rules) in ladder.iter().enumerate() {
            let Some(plan) = self.attempt(&chip, rules, &pins, step + 1 == ladder.len())? else { continue };
            let done = plan.lost() == 0;
            if best.as_ref().is_none_or(|best| plan.lost() < best.lost()) {
                best = Some(plan);
            }
            if done {
                break;
            }
        }
        if let Some(plan) = &best {
            self.board.tracks.extend(plan.copper().cloned());
        }
        Ok(best)
    }

    fn read(&mut self, footprint: usize) -> Option<(Chip, Sizes, Vec<Pin>)> {
        let owner = &self.board.footprints[footprint];
        let frame = Frame::of(owner);
        let layers = signal_layers(&self.board, owner);
        let planes = Planes::new(&self.board, owner);
        let mut pads = Vec::new();
        let mut pins = Vec::new();
        for index in surface_pads(&self.board, owner) {
            let pad = &owner.pads[index as usize];
            let Some(outline) = pad_outline(pad, layers[SURFACE], &frame) else { continue };
            let want = self.want(footprint as u32, pad.net, pad.pos, &planes, &frame);
            pads.push(index);
            pins.push(Pin { at: frame.local(pad.pos), net: if pad.net > 0 { pad.net } else { SHUT }, outline, want, gap: 0, mate: None, open: false });
        }
        if pins.is_empty() {
            return None;
        }
        let by_net: BTreeMap<i32, usize> = pins.iter().enumerate().filter(|(_, pin)| matches!(pin.want, Want::Leave { .. })).map(|(index, pin)| (pin.net, index)).collect();
        for pin in &mut pins {
            pin.mate = self.spec.net(pin.net).and_then(|spec| spec.partner).and_then(|partner| by_net.get(&partner).copied());
        }
        let wanting: Vec<(i32, V2)> = pins.iter().filter(|pin| pin.want != Want::Nothing).map(|pin| (pin.net, frame.board(pin.at))).collect();
        let sizes: Vec<Sizes> = wanting.iter().map(|&(net, at)| self.spec.sizes(net, layers[SURFACE], at)).collect();
        let common = most_common(sizes.into_iter())?;
        let gaps = pins.iter().map(|pin| if pin.net > 0 { self.spec.sizes(pin.net, layers[SURFACE], frame.board(pin.at)).clearance } else { 0 }).collect();
        let mut least = Vec::new();
        for pin in &pins {
            let wants = pin.want != Want::Nothing;
            least.push(layers.iter().map(|&layer| if wants { self.spec.least_width(pin.net, layer, frame.board(pin.at)).unwrap_or(0) } else { 0 }).collect());
        }
        Some((Chip { footprint, frame, layers, pads, gaps, least }, common, pins))
    }

    fn want(&self, footprint: u32, net: i32, at: V2, planes: &Planes, frame: &Frame) -> Want {
        if net <= 0 || !self.joins.is_open(footprint, net, at) {
            Want::Nothing
        } else if planes.below(net, at) {
            Want::Plane
        } else {
            self.joins.target(footprint, net, at).map_or(Want::Nothing, |to| Want::Leave { toward: frame.local(to) })
        }
    }

    /// The sizes to try, from the net class down to the least that the board allows.
    fn ladder(&self, chip: &Chip, sizes: &Sizes) -> Vec<Rules> {
        let design = &self.design;
        let widest_gap = chip.gaps.iter().copied().max().unwrap_or_default();
        let rules = |clearance: i32, width: i32, via: i32, drill: i32| Rules { width, clearance, via, drill, hole_gap: design.hole_to_hole_min, hole_clearance: design.hole_clearance };
        let least_width = if sizes.explicit_width { sizes.width } else { design.track_min_width.max(NARROWEST).min(sizes.width) };
        let least_drill = if design.min_through_drill > 0 { design.min_through_drill.min(sizes.via_drill) } else { sizes.via_drill };
        let least_via = if design.vias_min_size > 0 { design.vias_min_size.max(least_drill + 2 * design.vias_min_annular_width).min(sizes.via_diameter) } else { sizes.via_diameter };
        let mut steps: Vec<Rules> = [widest_gap.max(sizes.clearance), sizes.clearance]
            .into_iter()
            .flat_map(|gap| [rules(gap, sizes.width, sizes.via_diameter, sizes.via_drill), rules(gap, least_width, sizes.via_diameter, sizes.via_drill), rules(gap, least_width, least_via, least_drill)])
            .collect();
        steps.dedup();
        steps
    }

    fn problem(&mut self, chip: &Chip, rules: Rules, pins: &[Pin]) -> Problem {
        let places: Vec<V2> = pins.iter().map(|pin| pin.at).collect();
        let pitch = pitch(&places).unwrap_or(rules.via_step());
        let mut pins = pins.to_vec();
        for (index, pin) in pins.iter_mut().enumerate() {
            let bounds = pin.outline.bounds();
            pin.open = (bounds.high.x - bounds.low.x).min(bounds.high.y - bounds.low.y) >= ROOMY * rules.via;
            pin.gap = chip.gaps[index];
            if !chip.fits(index, &rules) {
                pin.want = Want::Nothing;
            }
        }
        let widest = |layer: usize| (0..pins.len()).filter(|&pin| pins[pin].want != Want::Nothing).map(|pin| chip.width(pin, layer, &rules)).max().unwrap_or(rules.width);
        let widths = (0..chip.layers.len()).map(widest).collect();
        let mut problem = Problem { rules, widths, pitch, margin: 0, pins, walls: Vec::new() };
        let (centres, edges) = (problem.pads(), problem.outlines());
        let beyond = [centres.low.x - edges.low.x, centres.low.y - edges.low.y, edges.high.x - centres.high.x, edges.high.y - centres.high.y];
        problem.margin = beyond.into_iter().max().unwrap_or_default() + ROOM_OUTSIDE * rules.via_step() / 2;
        let area = problem.pads().grown(problem.margin + pitch);
        let (spec, frame, surface) = (&mut self.spec, chip.frame, chip.layers[SURFACE]);
        let middle = frame.board(problem.middle());
        let gap = |net: i32| if net > 0 { spec.sizes(net, surface, middle).clearance.max(rules.clearance) } else { rules.clearance };
        let walls = Walls::new(&self.board, &self.design, frame, area, &chip.layers, rules);
        let own: HashSet<u32> = chip.pads.iter().copied().collect();
        problem.walls = walls.collect(|footprint, pad| footprint == chip.footprint && own.contains(&(pad as u32)), gap);
        problem
    }

    /// Solves the chip, and solves it again around each place that the board's own rules refuse. None when most pins have no place for a via of this size and a smaller one can follow.
    fn attempt(&mut self, chip: &Chip, rules: Rules, pins: &[Pin], last: bool) -> Result<Option<ChipPlan>, CommandError> {
        let mut problem = self.problem(chip, rules, pins);
        let mut round = 0;
        let mut seats = assign(&problem);
        if !last && problem.is_array() && is_crowded(&problem, &seats) {
            return Ok(None);
        }
        loop {
            if self.job.cancelled() {
                return Err(CommandError::Refused("the escape was stopped: nothing changed".to_string()));
            }
            let solution = solve(&problem, &seats);
            let lines = copper::lines(&problem, &solution.ways);
            let mut plan = self.lay(chip, &problem, solution, lines);
            let refused = self.refused(&plan)?;
            if refused.is_empty() {
                return Ok(Some(plan));
            }
            for &(pin, _) in &refused {
                plan.pins[pin].end = Err(Stuck::Refused);
            }
            round += 1;
            if round > REPAIRS {
                return Ok(Some(plan));
            }
            problem.walls.extend(refused.into_iter().map(|(_, item)| wall_at(chip, &item, rules)));
            seats = assign(&problem);
        }
    }

    fn lay(&self, chip: &Chip, problem: &Problem, solution: Solution, lines: Vec<Option<Vec<V2>>>) -> ChipPlan {
        let Solution { ways, full, crossings, pairs } = solution;
        let mut pins = Vec::new();
        for (index, ((way, line), pin)) in ways.iter().zip(lines).zip(&problem.pins).enumerate() {
            let end = match way {
                Way::Rest if !chip.fits(index, &problem.rules) => Err(Stuck::OwnRules),
                Way::Rest => continue,
                Way::NoSite => Err(Stuck::NoViaSite),
                Way::Shut => Err(Stuck::Shut),
                Way::Plane { via } => Ok(exit(chip, problem, index, SURFACE, Some(*via), &[])),
                Way::Out { layer, via, .. } => Ok(exit(chip, problem, index, *layer, *via, &line.expect("a pin that leaves has a line"))),
            };
            pins.push(PinPlan { pad: ItemRef::Pad { footprint: chip.footprint as u32, pad: chip.pads[index] }, net: pin.net, end });
        }
        ChipPlan { footprint: chip.footprint, layers: chip.layers.clone(), rules: problem.rules, pins, full, crossings, pairs }
    }

    /// The copper of the plan that the design rules check of the board refuses.
    fn refused(&self, plan: &ChipPlan) -> Result<Vec<(usize, BoardTrack)>, CommandError> {
        let mut trial = self.board.clone();
        trial.zones.retain(|zone| zone.is_rule_area);
        trial.tracks.extend(plan.copper().cloned());
        let owner: BTreeMap<Kiid, (usize, &BoardTrack)> =
            plan.pins.iter().enumerate().flat_map(|(pin, data)| data.end.iter().flat_map(move |exit| exit.copper.iter().map(move |item| (item.uuid(), (pin, item))))).collect();
        let points = plan.copper().flat_map(|item| match item {
            BoardTrack::Track(track) => [track.start, track.end],
            BoardTrack::Via(via) => [via.pos, via.pos],
        });
        let Some(rect) = points.map(|at| Box2I::by_corners(at, at)).reduce(|mut all, next| {
            all.merge(&next);
            all
        }) else {
            return Ok(Vec::new());
        };
        let codes: Vec<DrcCode> = PLACEMENT.into_iter().chain(SIZES).filter(|&code| code != DrcCode::SoldermaskBridge).collect();
        let found = Window::new(&trial, self.inputs).check_edit(rect.inflated_by(plan.rules.via), &codes, self.job).map_err(CommandError::Refused)?;
        let mut seen = HashSet::new();
        let blamed = found.iter().filter_map(|violation| violation.items.iter().find_map(|id| owner.get(id).map(|found| (*id, *found))));
        Ok(blamed.filter(|(id, _)| seen.insert(*id)).map(|(_, (pin, item))| (pin, item.clone())).collect())
    }
}

/// Keeps the next solution away from a place that a rule refused.
fn wall_at(chip: &Chip, item: &BoardTrack, rules: Rules) -> Wall {
    match item {
        BoardTrack::Track(track) => {
            let (a, b) = (chip.frame.local(track.start), chip.frame.local(track.end));
            let layer = chip.layers.iter().position(|&layer| layer == track.layer).unwrap_or(SURFACE);
            Wall { layers: 1 << layer, vias: false, block: Block { outline: Outline::Capsule { a, b, radius: 0 }, net: SHUT, gap: 1 - rules.width / 2 } }
        }
        BoardTrack::Via(via) => Wall { layers: 0, vias: true, block: Block { outline: Outline::Disc { at: chip.frame.local(via.pos), radius: 0 }, net: SHUT, gap: rules.via / 4 - rules.via / 2 } },
    }
}

fn exit(chip: &Chip, problem: &Problem, index: usize, layer: usize, via: Option<V2>, line: &[V2]) -> Exit {
    let rules = &problem.rules;
    let pin = &problem.pins[index];
    let from = chip.frame.board(pin.at);
    let mut copper = Vec::new();
    let mut here = from;
    if let Some(at) = via {
        let at = chip.frame.board(at);
        push_track(&mut copper, here, at, chip.layers[SURFACE], chip.width(index, SURFACE, rules), pin.net);
        copper.push(BoardTrack::Via(through_via(at, pin.net, rules)));
        here = at;
    }
    for &at in line {
        let at = chip.frame.board(at);
        push_track(&mut copper, here, at, chip.layers[layer], chip.width(index, layer, rules), pin.net);
        here = at;
    }
    Exit { layer: chip.layers[layer], at: here, to_plane: line.is_empty(), copper }
}

fn push_track(copper: &mut Vec<BoardTrack>, start: V2, end: V2, layer: PcbLayerId, width: i32, net: i32) {
    if start != end {
        copper.push(BoardTrack::Track(Track { start, mid: None, end, width, layer, has_solder_mask: false, local_solder_mask_margin: None, net, locked: false, uuid: Kiid::random() }));
    }
}

fn through_via(at: V2, net: i32, rules: &Rules) -> Via {
    let mut via = Via { pos: at, net, ..Via::new() };
    via.padstack.copper_layer_mut(F_CU).shape.size = V2::new(rules.via, rules.via);
    via.padstack.drill.start = F_CU;
    via.padstack.drill.end = B_CU;
    via.padstack.drill.size = V2::new(rules.drill, rules.drill);
    via
}
