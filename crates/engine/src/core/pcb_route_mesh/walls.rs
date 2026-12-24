use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::geom::V2;
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::drc::item_props::map_pad_numbers_to_net_tie_groups;
use crate::pcb::item::Drawing;
use crate::router::pns_kicad_iface::net_handle;
use crate::router::router_tool::{FieldProbe, RouterTool};

use super::super::job::Job;
use super::super::pcb_route_field::{CAP, TILE, stamp};
use super::super::pcb_route_limits::ViaBan;
use super::super::pcb_route_spec::Spec;
use super::crew::Crew;
use super::lattice::{Lattice, SIDE};
use super::setup::Styles;
use super::style::Style;

pub(super) const OPEN: u16 = 0;
pub(super) const SHUT: u16 = u16::MAX;

pub(super) struct Walls {
    pub(super) track: Vec<u16>,
    pub(super) neck: Option<Vec<u16>>,
    pub(super) via: Vec<u16>,
    pub(super) small: Option<Vec<u16>>,
}

pub(super) fn block(cell: &mut u16, owner: u16) {
    *cell = if *cell == OPEN || *cell == owner { owner } else { SHUT };
}

struct Tie {
    pads: Vec<(V2, u16)>,
}

impl Tie {
    fn owner(&self, at: V2) -> u16 {
        let away = |pad: V2| i64::from(pad.x - at.x).pow(2) + i64::from(pad.y - at.y).pow(2);
        self.pads.iter().min_by_key(|&&(pad, net)| (away(pad), net)).map_or(SHUT, |&(_, net)| net)
    }
}

pub(super) struct Ties(BTreeMap<Kiid, Tie>);

impl Ties {
    pub(super) fn of(board: &Board) -> Ties {
        let mut ties = BTreeMap::new();
        for footprint in board.footprints.iter().filter(|footprint| footprint.is_net_tie()) {
            let groups = map_pad_numbers_to_net_tie_groups(footprint);
            let tied = footprint.pads.iter().filter(|pad| pad.net > 0 && groups.get(&pad.number).is_some_and(|&group| group >= 0));
            let pads: Vec<(V2, u16)> = tied.map(|pad| (pad.pos, u16::try_from(pad.net).unwrap_or(SHUT))).collect();
            for drawing in &footprint.drawings {
                if let Drawing::Shape(shape) = drawing {
                    ties.insert(shape.uuid, Tie { pads: pads.clone() });
                }
            }
        }
        Ties(ties)
    }
}

impl Walls {
    pub(super) fn narrowest(&self) -> &[u16] {
        self.neck.as_ref().unwrap_or(&self.track)
    }
}

pub(super) struct Mason<'a> {
    pub(super) ties: Ties,
    pub(super) lattice: &'a Lattice,
    pub(super) board: &'a Board,
    pub(super) styles: &'a Styles,
    pub(super) job: &'a Job,
}

#[derive(Clone, Copy)]
enum Course {
    Track(usize),
    Via((i32, i32)),
}

type Laid = [Vec<u16>; 2];

impl Mason<'_> {
    pub(super) fn build(&self, crew: &mut Crew, spec: &RefCell<Spec>) -> Vec<Walls> {
        let mut courses: Vec<(usize, Course)> = Vec::new();
        for (index, style) in self.styles.all.iter().enumerate() {
            let vias = std::iter::once(style.via).chain((style.small != style.via).then_some(style.small));
            courses.extend((0..self.lattice.layers.len()).map(Course::Track).chain(vias.map(Course::Via)).map(|course| (index, course)));
        }
        let mut laid = crew.each(courses.len(), |tool, at| self.course(tool, courses[at].0, courses[at].1)).into_iter();
        let mut walls = Vec::new();
        for (style, nets) in self.styles.all.iter().zip(&self.styles.members) {
            let sheets: Vec<Laid> = laid.by_ref().take(self.lattice.layers.len()).collect();
            let [track, neck] = [0, 1].map(|side| sheets.iter().flat_map(|sheet| sheet[side].iter().copied()).collect::<Vec<u16>>());
            let mut via = laid.next().map(|[via, _]| via).unwrap_or_default();
            let mut small = (style.small != style.via).then(|| laid.next().map(|[small, _]| small).unwrap_or_default());
            let (mut track, mut neck) = (track, style.necks().then_some(neck));
            if spec.borrow().has_disallows() && !self.job.cancelled() {
                self.disallow(&mut spec.borrow_mut(), style, nets[0], &mut track, neck.as_deref_mut(), &mut via, small.as_deref_mut());
            }
            walls.push(Walls { track, neck, via, small });
        }
        walls
    }

    fn course(&self, tool: &mut RouterTool, style: usize, course: Course) -> Laid {
        let nets = &self.styles.members[style];
        let style = &self.styles.all[style];
        let mut out = [vec![OPEN; self.lattice.flat], Vec::new()];
        let (probe, reach, thinner) = match course {
            Course::Track(index) => {
                if style.necks() {
                    out[1] = vec![OPEN; self.lattice.flat];
                }
                (FieldProbe::Track { layer: self.lattice.layers[index], width: style.width[index] }, style.width[index] / 2, style.width[index] / 2 - style.neck[index] / 2)
            }
            Course::Via((diameter, drill)) => (FieldProbe::Via { diameter, drill }, diameter / 2, 0),
        };
        self.shapes_seen_by(tool, probe, (reach, thinner), nets[0], None, &mut out);
        if let Some(&second) = nets.get(1) {
            self.shapes_seen_by(tool, probe, (reach, thinner), second, Some(nets[0]), &mut out);
        }
        if let Course::Via(size) = course {
            self.ban(tool, size, &mut out[0]);
        }
        out
    }

    fn shapes_seen_by(&self, tool: &mut RouterTool, probe: FieldProbe, (reach, thinner): (i32, i32), net: i32, only: Option<i32>, out: &mut Laid) {
        let Lattice { pitch, nx, ny, .. } = *self.lattice;
        let half = TILE * pitch / 2;
        let radius = (f64::from(half) * std::f64::consts::SQRT_2).ceil() as i32 + reach + CAP;
        let tracks = matches!(probe, FieldProbe::Track { .. });
        let mut cells = [CAP; SIDE * SIDE];
        for ty in 0..ny / SIDE {
            if self.job.cancelled() {
                return;
            }
            for tx in 0..nx / SIDE {
                let corner = self.lattice.place((tx * SIDE) as i32, (ty * SIDE) as i32);
                let centre = V2::new(corner.x + half, corner.y + half);
                tool.visit_obstacle_items(net_handle(net), None, only.map(net_handle), None, probe, centre, radius, &mut |shape, reach, owner, id| {
                    let owner = u16::try_from(owner).ok().filter(|&owner| owner != OPEN).unwrap_or(SHUT);
                    let tie = id.and_then(|id| self.ties.0.get(&id));
                    for (out, reach) in out.iter_mut().zip([reach, reach - thinner]).filter(|(out, _)| !out.is_empty()) {
                        cells.fill(CAP);
                        if stamp(&mut cells, corner, pitch, &shape, reach) == 0 {
                            continue;
                        }
                        let sag = if tracks { (i64::from(pitch).pow(2) / (4 * i64::from(reach.max(pitch)))) as i32 } else { 0 };
                        for (row, slack) in cells.chunks_exact(SIDE).enumerate() {
                            let start = (ty * (nx / SIDE) + tx) * SIDE * SIDE + row * SIDE;
                            for (at, (cell, &slack)) in out[start..start + SIDE].iter_mut().zip(slack).enumerate() {
                                if slack < sag {
                                    block(cell, tie.map_or(owner, |tie| tie.owner(V2::new(corner.x + at as i32 * pitch, corner.y + row as i32 * pitch))));
                                }
                            }
                        }
                    }
                });
            }
        }
    }

    fn ban(&self, tool: &mut RouterTool, (diameter, drill): (i32, i32), via: &mut [u16]) {
        let ban = ViaBan::of(self.board, &[], diameter, drill, tool.hole_to_hole_min());
        for (index, cell) in via.iter_mut().enumerate().filter(|(_, cell)| **cell != SHUT) {
            if !ban.clear(self.lattice.at(index as u32)) {
                *cell = SHUT;
            }
        }
    }

    fn disallow(&self, spec: &mut Spec, style: &Style, net: i32, track: &mut [u16], mut neck: Option<&mut [u16]>, via: &mut [u16], small: Option<&mut [u16]>) {
        let lattice = self.lattice;
        let shut = |cells: &mut [&mut [u16]], base: usize, allows: &mut dyn FnMut(V2) -> bool| {
            for ty in (0..lattice.ny as i32).step_by(SIDE) {
                for tx in (0..lattice.nx as i32).step_by(SIDE) {
                    let last = SIDE as i32 - 1;
                    let probes = [(0, 0), (last, 0), (0, last), (last, last), (last / 2, last / 2)].map(|(x, y)| allows(lattice.place(tx + x, ty + y)));
                    if probes == [true; 5] {
                        continue;
                    }
                    let none = probes == [false; 5];
                    for y in ty..=ty + last {
                        for x in tx..=tx + last {
                            if none || !allows(lattice.place(x, y)) {
                                for map in cells.iter_mut() {
                                    map[base + lattice.spot(x, y)] = SHUT;
                                }
                            }
                        }
                    }
                }
            }
        };
        for (index, &layer) in lattice.layers.iter().enumerate() {
            let mut cells: Vec<&mut [u16]> = std::iter::once(&mut *track).chain(neck.as_deref_mut()).collect();
            shut(&mut cells, index * lattice.flat, &mut |at| spec.permits_track(net, layer, at, style.width[index]));
        }
        let mut cells: Vec<&mut [u16]> = std::iter::once(via).chain(small).collect();
        shut(&mut cells, 0, &mut |at| spec.permits_via(net, at, style.via.0, style.via.1));
    }
}
