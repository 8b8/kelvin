use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use crate::geom::{V2, seg::Seg, shape_line_chain::ShapeLineChain};
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::board_connected_item::ItemRef;
use crate::pcb::drc::code::DrcCode;
use crate::libeval::drc_rule::Severity;
use crate::pcb::design_settings::BoardDesignSettings;
use crate::pcb::drc::report::{MarkerLayer, Violation};
use crate::pcb::item::Drawing;
use crate::pcb::layer::PcbLayerId;
use crate::pcb::track::BoardTrack;

use super::super::job::Job;
use super::super::pcb_route::RouterInputs;
use super::super::pcb_route_auto::{Checked, Entry, Plan, planes};
use super::super::pcb_route_check::Joins;
use super::super::pcb_route_limits::{apply_to_board, written};
use super::super::pcb_route_verify::{MEASURED, PAIRED, PLACEMENT, SIZES, violations};
use super::couples::{self, Couple, Owner};
use super::lay::{self, Laid};
use super::negotiate::Mesh;

const POURED: [DrcCode; 6] = [DrcCode::IsolatedCopper, DrcCode::DanglingTrack, DrcCode::DanglingVia, DrcCode::StarvedThermal, DrcCode::SoldermaskBridge, DrcCode::ConnectionWidth];
const ISOLATED: &str = "spokes connected to isolated island";
const NEARBY: i32 = 60;
pub(super) const SCAR: u16 = 15_000;
pub(super) const SCAR_REACH: i32 = 3;
const SPOKE_SCAR: u16 = 500;

type Issue = (DrcCode, Vec<Kiid>, Option<PcbLayerId>, Option<V2>);

pub(super) struct Scar {
    pub(super) layers: Range<usize>,
    pub(super) at: (i32, i32),
    pub(super) reach: i32,
    pub(super) depth: u16,
}

#[derive(Default)]
pub(super) struct Verdict {
    pub(super) bad: BTreeSet<(usize, usize)>,
    pub(super) couples: BTreeSet<usize>,
    pub(super) stray: BTreeSet<Kiid>,
    pub(super) scars: Vec<Scar>,
    pub(super) detached: Vec<(i32, PcbLayerId, V2)>,
    pub(super) lost: Vec<(i32, V2)>,
    pub(super) unowned: usize,
}

impl Verdict {
    pub(super) fn faults(&self) -> usize {
        self.bad.len() + self.couples.len() + self.stray.len() + self.detached.len() + self.lost.len() + self.unowned
    }
}

fn layer_of(violation: &Violation) -> Option<PcbLayerId> {
    match violation.layer {
        MarkerLayer::Board(layer) => Some(layer),
        MarkerLayer::DrawingSheet => None,
    }
}

fn issue(violation: &Violation) -> Issue {
    let mut items = violation.items.clone();
    items.sort_unstable();
    let at = matches!(violation.code, DrcCode::ConnectionWidth | DrcCode::IsolatedCopper).then_some(violation.position);
    (violation.code, items, layer_of(violation), at)
}

fn credit(log: &mut [Entry], joined: &[bool], net_of: impl Fn(usize) -> i32) {
    let mut credited = BTreeSet::new();
    for entry in log.iter_mut() {
        entry.of.retain(|&index| joined[index] && credited.insert(index));
    }
    for index in (0..joined.len()).filter(|&index| joined[index] && !credited.contains(&index)) {
        let on_net = log.iter().position(|entry| entry.changes.iter().filter_map(written).any(|item| item.net() == net_of(index)));
        if let Some(entry) = log.get_mut(on_net.unwrap_or(0)) {
            entry.of.push(index);
        }
    }
}

pub(super) struct Judge<'a> {
    plan: &'a Plan,
    base: &'a Board,
    inputs: &'a RouterInputs,
    job: &'a Job,
    design: BoardDesignSettings,
    couple_of: BTreeMap<Kiid, Owner>,
    before: Arc<BTreeMap<Issue, usize>>,
    joins: Arc<Joins>,
    bare: Arc<Board>,
    pub(super) bridged: Arc<BTreeSet<Kiid>>,
}

impl<'a> Judge<'a> {
    pub(super) fn new(plan: &'a Plan, before: &'a Board, base: &'a Board, couple_of: BTreeMap<Kiid, Owner>, inputs: &'a RouterInputs, job: &'a Job) -> Judge<'a> {
        let mut judge = Judge { plan, base: before, inputs, job, design: BoardDesignSettings::load(inputs.project_file(), before), couple_of, before: Arc::default(), joins: Arc::new(Joins::new(before)), bare: Arc::default(), bridged: Arc::default() };
        let zones: Vec<u32> = (0..before.zones.len() as u32).collect();
        let mut found = Vec::new();
        if let Some(poured) = judge.pour(&[]) {
            judge.joins = Arc::new(Joins::new(&poured));
            found = judge.check(poured.clone(), &POURED, &zones);
            judge.bare = Arc::new(poured);
        }
        let mut known = BTreeMap::new();
        found.iter().map(issue).for_each(|issue| *known.entry(issue).or_default() += 1);
        judge.before = Arc::new(known);
        let drawings = before.drawings.iter().chain(before.footprints.iter().flat_map(|footprint| &footprint.drawings));
        let shapes: BTreeSet<Kiid> = drawings.filter_map(|drawing| match drawing {
            Drawing::Shape(shape) => Some(shape.uuid),
            _ => None,
        }).collect();
        let bridged = found.iter().filter(|violation| violation.code == DrcCode::SoldermaskBridge).flat_map(|violation| &violation.items).filter(|id| shapes.contains(id)).copied().collect();
        judge.bridged = Arc::new(bridged);
        judge.base = base;
        judge
    }

    pub(super) fn over<'b>(&'b self, base: &'b Board, couple_of: BTreeMap<Kiid, Owner>) -> Judge<'b> {
        Judge { base, couple_of, design: self.design.clone(), before: self.before.clone(), joins: self.joins.clone(), bare: self.bare.clone(), bridged: self.bridged.clone(), ..*self }
    }

    pub(super) fn with_copper(&self, laid: &[Laid]) -> Board {
        let mut board = self.base.clone();
        laid.iter().for_each(|laid| apply_to_board(&mut board, &laid.changes));
        board
    }

    fn check(&self, board: Board, codes: &[DrcCode], filled: &[u32]) -> Vec<Violation> {
        let mut found = violations(&self.plan.file, self.inputs.project_file(), self.inputs.rules(), board, Some(codes), filled, self.job);
        found.retain(|violation| violation.code != DrcCode::ConnectionWidth || violation.severity(&self.design) == Severity::Error);
        found
    }

    pub(super) fn cuts(&self, net: i32, layer: PcbLayerId, at: V2) -> bool {
        let fills = self.bare.zones.iter().filter(|zone| zone.net == net).filter_map(|zone| zone.fills.get(&layer));
        fills.into_iter().flat_map(|fill| &fill.outlines).any(|edge| ShapeLineChain::from_points(&edge.points, true).point_inside(at, 0, false))
    }

    fn is_ours(&self, owner: &BTreeMap<Kiid, (usize, usize)>, violation: &Violation) -> bool {
        violation.items.iter().any(|id| owner.contains_key(id) || self.couple_of.contains_key(id))
    }

    pub(super) fn placed(&self, mesh: &Mesh<'_>, laid: &[Laid]) -> Verdict {
        let codes: Vec<DrcCode> = PLACEMENT.iter().chain(&PAIRED).chain(&SIZES).copied().collect();
        let found = self.check(self.with_copper(laid), &codes, &[]);
        let owner = self.owners(laid);
        let ours: Vec<Violation> = found.into_iter().filter(|violation| self.is_ours(&owner, violation)).collect();
        self.blame(mesh, &owner, &ours)
    }

    pub(super) fn pour(&self, laid: &[Laid]) -> Option<Board> {
        let mut board = self.with_copper(laid);
        planes::refill(&mut board, self.inputs, self.job, false).ok()?;
        Some(board)
    }

    pub(super) fn poured(&self, mesh: &Mesh<'_>, laid: &[Laid], board: &Board) -> Verdict {
        let zones: Vec<u32> = (0..board.zones.len() as u32).collect();
        let mut found = self.check(board.clone(), &POURED, &zones);
        let owner = self.owners(laid);
        found.retain(|violation| violation.code != DrcCode::SoldermaskBridge || self.is_ours(&owner, violation));
        let mut known = (*self.before).clone();
        found.retain(|violation| match known.get_mut(&issue(violation)).filter(|left| **left > 0) {
            Some(left) => {
                *left -= 1;
                false
            }
            None => true,
        });
        self.blame(mesh, &owner, &found)
    }

    pub(super) fn checked(&self, laid: &[Laid], couples: &[&Couple], poured: &Board, mesh: &Mesh<'_>) -> Result<Checked, Verdict> {
        let now = Joins::new(poured);
        let lost = self.joins.split_off(&now);
        if !lost.is_empty() {
            let pads = lost.into_iter().filter_map(|item| match item {
                ItemRef::Pad { footprint, pad } => Some(&self.base.footprints[footprint as usize].pads[pad as usize]),
                _ => None,
            });
            return Err(Verdict { lost: pads.map(|pad| (pad.net, pad.pos)).collect(), ..Verdict::default() });
        }
        let owner = self.owners(laid);
        let measured = self.check(poured.clone(), &MEASURED, &[]);
        let ours: Vec<Violation> = measured.into_iter().filter(|violation| self.is_ours(&owner, violation)).collect();
        if !ours.is_empty() {
            return Err(self.blame(mesh, &owner, &ours));
        }
        let connections = &self.plan.connections;
        let meshed: BTreeSet<i32> = mesh.nets.iter().map(|net| net.code).collect();
        let joined: Vec<bool> = connections.iter().map(|connection| now.joined(connection.source, connection.target)).collect();
        let open = (0..joined.len()).filter(|&index| !joined[index] && meshed.contains(&connections[index].net)).count();
        let mut log = lay::entries(mesh, laid, connections);
        log.extend(couples::entries(couples, connections));
        credit(&mut log, &joined, |index| connections[index].net);
        let tried = mesh.nets.iter().filter(|net| net.tries > 0).map(|net| net.code).collect();
        Ok(Checked { open, pairs: couples.len(), log, tried })
    }

    fn owners(&self, laid: &[Laid]) -> BTreeMap<Kiid, (usize, usize)> {
        laid.iter().flat_map(|laid| laid.changes.iter().filter_map(written).map(move |item| (item.uuid(), (laid.net, laid.path)))).collect()
    }

    fn closest_couple(&self, layer: Option<PcbLayerId>, at: V2) -> Option<(i32, usize)> {
        let away = |item: &BoardTrack| match item {
            BoardTrack::Via(via) => Some(Seg::new(via.pos, via.pos)),
            BoardTrack::Track(track) => layer.is_none_or(|layer| track.layer == layer).then(|| Seg::new(track.start, track.end)),
        };
        let couples = self.base.tracks.iter().filter_map(|item| Some((item, self.couple_of.get(&item.uuid())?.couple)));
        let nearest = couples.filter_map(|(item, couple)| Some((away(item)?.squared_distance(at), couple))).min()?;
        Some(((nearest.0 as f64).sqrt() as i32, nearest.1))
    }

    fn blame(&self, mesh: &Mesh<'_>, owner: &BTreeMap<Kiid, (usize, usize)>, found: &[Violation]) -> Verdict {
        let mut verdict = Verdict::default();
        for violation in found {
            let index = layer_of(violation).and_then(|layer| mesh.lattice.layer_index(layer));
            let every = mesh.lattice.layers.len();
            let layers = index.map_or(0..every + 1, |index| index..index + 1);
            let at = mesh.lattice.nearest(violation.position);
            let ends_open = matches!(violation.code, DrcCode::DanglingTrack | DrcCode::DanglingVia) && self.base.tracks.iter().any(|item| self.couple_of.contains_key(&item.uuid()) && violation.items.contains(&item.uuid()) && mesh.is_open(item.net()));
            if ends_open {
                continue;
            }
            if let Some(&own) = violation.items.iter().filter_map(|id| owner.get(id)).max() {
                verdict.bad.insert(own);
                verdict.scars.push(Scar { layers, at, reach: SCAR_REACH, depth: SCAR });
            } else if let Some(id) = violation.items.iter().find(|id| violation.code == DrcCode::DanglingVia && self.couple_of.get(id).is_some_and(|owner| owner.is_return)) {
                verdict.stray.insert(*id);
            } else if let Some(owner) = violation.items.iter().find_map(|id| self.couple_of.get(id)) {
                verdict.couples.insert(owner.couple);
            } else if violation.code == DrcCode::StarvedThermal
                && let Some(pad) = self.base.footprints.iter().flat_map(|footprint| &footprint.pads).find(|pad| violation.items.contains(&pad.uuid))
            {
                if let Some(layer) = layer_of(violation).filter(|_| violation.message.contains(ISOLATED)) {
                    verdict.detached.push((pad.net, layer, violation.position));
                    continue;
                }
                let room = self.base.zones.iter().filter(|zone| zone.net == pad.net).map(|zone| zone.thermal_gap + zone.min_thickness + zone.clearance).max().unwrap_or(0);
                let reach = (pad.bounding_radius(self.base.design.max_error) + room + mesh.styles[0].width[0] / 2) / mesh.lattice.pitch + 1;
                let at = mesh.lattice.nearest(pad.pos);
                let mut near = mesh.passing(pad.net, layers.clone(), at, reach);
                if near.is_empty() {
                    near.extend(mesh.closest(pad.net, layers.clone(), at, NEARBY));
                }
                if near.is_empty() {
                    verdict.lost.push((pad.net, pad.pos));
                }
                verdict.bad.extend(near);
                verdict.scars.extend([layers, every..every + 1].map(|layers| Scar { layers, at, reach, depth: SPOKE_SCAR }));
            } else {
                let net = self.base.zones.iter().find(|zone| violation.items.contains(&zone.uuid)).map_or(0, |zone| zone.net);
                let couple = self.closest_couple(layer_of(violation), violation.position).filter(|_| violation.code == DrcCode::IsolatedCopper);
                let reach = couple.map_or(if violation.code == DrcCode::IsolatedCopper { i32::MAX } else { NEARBY }, |(away, _)| away / mesh.lattice.pitch);
                match mesh.closest(net, layers.clone(), at, reach) {
                    Some(path) => {
                        verdict.bad.insert(path);
                        verdict.scars.push(Scar { layers, at, reach: SCAR_REACH, depth: SCAR });
                    }
                    None => match couple {
                        Some((_, couple)) => _ = verdict.couples.insert(couple),
                        None => verdict.lost.push((net, violation.position)),
                    },
                }
            }
        }
        verdict
    }
}
