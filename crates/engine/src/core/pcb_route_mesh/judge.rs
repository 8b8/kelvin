use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use crate::geom::{V2, seg::Seg};
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::drc::code::DrcCode;
use crate::libeval::drc_rule::Severity;
use crate::pcb::design_settings::BoardDesignSettings;
use crate::pcb::drc::report::{MarkerLayer, Violation};
use crate::pcb::item::Drawing;
use crate::pcb::layer::PcbLayerId;
use crate::pcb::track::BoardTrack;

use super::super::job::Job;
use super::super::pcb_route::RouterInputs;
use super::super::pcb_route_auto::{Plan, planes};
use super::super::pcb_route_limits::{apply_to_board, written};
use super::super::pcb_route_verify::{PLACEMENT, SIZES, violations};
use super::couples::Owner;
use super::lay::Laid;
use super::negotiate::Mesh;

const POURED: [DrcCode; 6] = [DrcCode::IsolatedCopper, DrcCode::DanglingTrack, DrcCode::DanglingVia, DrcCode::StarvedThermal, DrcCode::SoldermaskBridge, DrcCode::ConnectionWidth];
const ISOLATED: &str = "spokes connected to isolated island";
const NEARBY: i32 = 60;
const SCAR: u16 = 15_000;
const SCAR_REACH: i32 = 3;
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
    pub(super) unowned: usize,
}

impl Verdict {
    pub(super) fn faults(&self) -> usize {
        self.bad.len() + self.couples.len() + self.stray.len() + self.detached.len() + self.unowned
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

pub(super) struct Judge<'a> {
    plan: &'a Plan,
    base: &'a Board,
    inputs: &'a RouterInputs,
    job: &'a Job,
    design: BoardDesignSettings,
    couple_of: BTreeMap<Kiid, Owner>,
    before: BTreeSet<Issue>,
    pub(super) bridged: BTreeSet<Kiid>,
}

impl<'a> Judge<'a> {
    pub(super) fn new(plan: &'a Plan, before: &'a Board, base: &'a Board, couple_of: BTreeMap<Kiid, Owner>, inputs: &'a RouterInputs, job: &'a Job) -> Judge<'a> {
        let mut judge = Judge { plan, base: before, inputs, job, design: BoardDesignSettings::load(inputs.project_file(), before), couple_of, before: BTreeSet::new(), bridged: BTreeSet::new() };
        let zones: Vec<u32> = (0..before.zones.len() as u32).collect();
        let found = judge.pour(&[]).map(|board| judge.check(board, &POURED, &zones)).unwrap_or_default();
        judge.before = found.iter().map(issue).collect();
        let drawings = before.drawings.iter().chain(before.footprints.iter().flat_map(|footprint| &footprint.drawings));
        let shapes: BTreeSet<Kiid> = drawings.filter_map(|drawing| match drawing {
            Drawing::Shape(shape) => Some(shape.uuid),
            _ => None,
        }).collect();
        judge.bridged = found.iter().filter(|violation| violation.code == DrcCode::SoldermaskBridge).flat_map(|violation| &violation.items).filter(|id| shapes.contains(id)).copied().collect();
        judge.base = base;
        judge
    }

    pub(super) fn with_copper(&self, laid: &[Laid]) -> Board {
        let mut board = self.base.clone();
        laid.iter().for_each(|laid| apply_to_board(&mut board, &laid.changes));
        board
    }

    fn check(&self, board: Board, codes: &[DrcCode], filled: &[u32]) -> Vec<Violation> {
        let mut found = violations(&self.plan.file, self.inputs.project_file(), self.inputs.rules(), board, Some(codes), filled, self.job);
        found.retain(|violation| violation.code != DrcCode::SoldermaskBridge || !violation.items.iter().any(|id| self.bridged.contains(id)));
        found.retain(|violation| violation.code != DrcCode::ConnectionWidth || violation.severity(&self.design) == Severity::Error);
        found
    }

    pub(super) fn placed(&self, mesh: &Mesh<'_>, laid: &[Laid]) -> Verdict {
        let codes: Vec<DrcCode> = PLACEMENT.iter().chain(&SIZES).copied().collect();
        let found = self.check(self.with_copper(laid), &codes, &[]);
        let owner = self.owners(laid);
        let ours: Vec<Violation> = found.into_iter().filter(|violation| violation.items.iter().any(|id| owner.contains_key(id) || self.couple_of.contains_key(id))).collect();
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
        found.retain(|violation| violation.code != DrcCode::SoldermaskBridge || violation.items.iter().any(|id| owner.contains_key(id) || self.couple_of.contains_key(id)));
        found.retain(|violation| !self.before.contains(&issue(violation)));
        self.blame(mesh, &owner, &found)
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
                verdict.unowned += usize::from(near.is_empty());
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
                        None => verdict.unowned += 1,
                    },
                }
            }
        }
        verdict
    }
}
