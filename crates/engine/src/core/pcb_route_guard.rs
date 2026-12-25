use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::geom::V2;
use crate::geom::seg::Seg;
use crate::kiid::Kiid;
use crate::libeval::drc_rule::Severity;
use crate::pcb::board::Board;
use crate::pcb::board_connected_item::{Item, ItemRef};
use crate::pcb::design_settings::BoardDesignSettings;
use crate::pcb::drc::code::DrcCode;
use crate::pcb::drc::report::{MarkerLayer, Violation};
use crate::pcb::item::Drawing;
use crate::pcb::layer::PcbLayerId;
use crate::pcb::track::BoardTrack;

use super::job::{Job, Stop};
use super::pcb_route::RouterInputs;
use super::pcb_route_auto::planes;
use super::pcb_route_check::Joins;
use super::pcb_route_verify::violations;

const ROUNDS: usize = 8;

type Fault = (DrcCode, Vec<Kiid>, Option<PcbLayerId>);

pub(super) enum Harm {
    Split { pad: ItemRef, net: i32, at: V2 },
    Rule(Violation),
}

#[derive(Default)]
pub(super) struct Openings(BTreeMap<Kiid, BTreeSet<i32>>);

struct View {
    inputs: RouterInputs,
    design: BoardDesignSettings,
    joins: Joins,
    known: BTreeMap<Fault, usize>,
    openings: Openings,
}

pub(super) struct Guard {
    file: PathBuf,
    views: Vec<View>,
}

pub(super) fn layer_of(violation: &Violation) -> Option<PcbLayerId> {
    match violation.layer {
        MarkerLayer::Board(layer) => Some(layer),
        MarkerLayer::DrawingSheet => None,
    }
}

fn fault(violation: &Violation) -> Fault {
    let mut items = violation.items.clone();
    items.sort_unstable();
    (violation.code, items, layer_of(violation))
}

fn nets_of(board: &Board) -> BTreeMap<Kiid, i32> {
    let pads = board.footprints.iter().flat_map(|footprint| &footprint.pads).map(|pad| (pad.uuid, pad.net));
    let zones = board.zones.iter().map(|zone| (zone.uuid, zone.net));
    board.tracks.iter().map(|item| (item.uuid(), item.net())).chain(pads).chain(zones).collect()
}

impl Openings {
    pub(super) fn of(before: &Board, found: &[Violation]) -> Openings {
        let drawings = before.drawings.iter().chain(before.footprints.iter().flat_map(|footprint| &footprint.drawings));
        let shapes: BTreeSet<Kiid> = drawings.filter_map(|drawing| match drawing {
            Drawing::Shape(shape) => Some(shape.uuid),
            _ => None,
        }).collect();
        let nets = nets_of(before);
        let mut bared: BTreeMap<Kiid, BTreeSet<i32>> = BTreeMap::new();
        for violation in found.iter().filter(|violation| violation.code == DrcCode::SoldermaskBridge) {
            for shape in violation.items.iter().filter(|id| shapes.contains(id)) {
                bared.entry(*shape).or_default().extend(violation.items.iter().filter_map(|id| nets.get(id)));
            }
        }
        Openings(bared)
    }

    pub(super) fn shapes(&self) -> BTreeSet<Kiid> {
        self.0.keys().copied().collect()
    }

    pub(super) fn keep_new(&self, board: &Board, found: &mut Vec<Violation>) {
        if self.0.is_empty() || !found.iter().any(|violation| violation.code == DrcCode::SoldermaskBridge) {
            return;
        }
        let nets = nets_of(board);
        found.retain(|violation| {
            let bared = violation.items.iter().find_map(|id| self.0.get(id)).filter(|_| violation.code == DrcCode::SoldermaskBridge);
            bared.is_none_or(|bared| violation.items.iter().filter_map(|id| nets.get(id)).any(|net| !bared.contains(net)))
        });
    }
}

fn errors(file: &Path, inputs: &RouterInputs, design: &BoardDesignSettings, poured: &Board, job: &Job) -> Option<Vec<Violation>> {
    let zones: Vec<u32> = (0..poured.zones.len() as u32).collect();
    let mut found = violations(file, inputs.project_file(), inputs.rules(), poured.clone(), None, &zones, job);
    found.retain(|violation| violation.code != DrcCode::UnconnectedItems && violation.severity(design) == Severity::Error);
    (job.stop() == Stop::Run).then_some(found)
}

impl View {
    fn of(file: &Path, inputs: RouterInputs, mut before: Board, job: &Job) -> Option<View> {
        planes::refill_until(&mut before, &inputs, job, false, || job.stop() != Stop::Run).ok()?;
        let design = BoardDesignSettings::load(inputs.project_file(), &before);
        let mut known = BTreeMap::new();
        let found = errors(file, &inputs, &design, &before, job)?;
        found.iter().for_each(|violation| *known.entry(fault(violation)).or_default() += 1);
        Some(View { joins: Joins::new(&before), openings: Openings::of(&before, &found), inputs, design, known })
    }

    fn harms(&self, file: &Path, poured: &Board, now: &Joins, job: &Job) -> Option<Vec<Harm>> {
        let split = self.joins.split_off(now).into_iter().filter_map(|pad| match poured.item(pad) {
            Item::Pad(item) => Some(Harm::Split { pad, net: item.net, at: item.pos }),
            _ => None,
        });
        let mut harms: Vec<Harm> = split.collect();
        if !harms.is_empty() {
            return Some(harms);
        }
        let mut known = self.known.clone();
        let mut found = errors(file, &self.inputs, &self.design, poured, job)?;
        self.openings.keep_new(poured, &mut found);
        let added = found.into_iter().filter(|violation| match known.get_mut(&fault(violation)).filter(|left| **left > 0) {
            Some(left) => {
                *left -= 1;
                false
            }
            None => true,
        });
        harms.extend(added.map(Harm::Rule));
        Some(harms)
    }
}

impl Guard {
    pub(super) fn new(file: &Path, inputs: &RouterInputs, before: &Board, job: &Job) -> Option<Guard> {
        let own = inputs.original_rules.is_some().then(|| inputs.with_board_rules());
        let views = std::iter::once(inputs.clone()).chain(own).map(|inputs| View::of(file, inputs, before.clone(), job)).collect::<Option<Vec<_>>>()?;
        Some(Guard { file: file.to_path_buf(), views })
    }

    pub(super) fn joins(&self) -> &Joins {
        &self.views[0].joins
    }

    pub(super) fn harms(&self, after: &Board, job: &Job) -> Option<Vec<Harm>> {
        let mut poured = after.clone();
        planes::refill_until(&mut poured, &self.views[0].inputs, job, false, || job.stop() != Stop::Run).ok()?;
        self.harms_poured(&poured, &Joins::new(&poured), job)
    }

    pub(super) fn harms_poured(&self, poured: &Board, now: &Joins, job: &Job) -> Option<Vec<Harm>> {
        let harms = self.views[0].harms(&self.file, poured, now, job)?;
        let Some(own) = self.views.get(1).filter(|_| harms.is_empty()) else { return Some(harms) };
        let mut board = poured.clone();
        planes::refill_until(&mut board, &own.inputs, job, false, || job.stop() != Stop::Run).ok()?;
        own.harms(&self.file, &board, &Joins::new(&board), job)
    }

    pub(super) fn passes(&self, after: &Board, job: &Job) -> bool {
        self.harms(after, job).is_some_and(|harms| harms.is_empty())
    }

    pub(super) fn keep<T>(&self, mut parts: Vec<T>, board: impl Fn(&[T]) -> Board, copper: impl Fn(&T) -> Vec<BoardTrack>, job: &Job) -> Option<Vec<T>> {
        for _ in 0..ROUNDS {
            if parts.is_empty() {
                return Some(parts);
            }
            let harms = self.harms(&board(&parts), job)?;
            if harms.is_empty() {
                return Some(parts);
            }
            let laid: Vec<Vec<BoardTrack>> = parts.iter().map(&copper).collect();
            let gone = blamed(&harms, &laid);
            if gone.is_empty() {
                return None;
            }
            let mut index = 0;
            parts.retain(|_| {
                index += 1;
                !gone.contains(&(index - 1))
            });
        }
        None
    }
}

pub(super) fn blamed(harms: &[Harm], laid: &[Vec<BoardTrack>]) -> BTreeSet<usize> {
    let nearest = |harm: &Harm| laid.iter().enumerate().filter_map(|(index, copper)| Some((copper.iter().filter_map(|item| harm.away(item)).min()?, index))).min();
    harms.iter().filter_map(nearest).map(|(_, index)| index).collect()
}

impl Harm {
    fn away(&self, item: &BoardTrack) -> Option<i64> {
        let (at, layer) = match self {
            Harm::Split { net, .. } if item.net() == *net => return None,
            Harm::Split { at, .. } => (*at, None),
            Harm::Rule(violation) if violation.items.contains(&item.uuid()) => return Some(-1),
            Harm::Rule(violation) => (violation.position, layer_of(violation)),
        };
        match item {
            BoardTrack::Track(track) => layer.is_none_or(|layer| layer == track.layer).then(|| Seg::new(track.start, track.end).squared_distance(at)),
            BoardTrack::Via(via) => Some(Seg::new(via.pos, via.pos).squared_distance(at)),
        }
    }
}
