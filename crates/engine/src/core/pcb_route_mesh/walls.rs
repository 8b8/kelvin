use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::geom::V2;
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::drc::item_props::map_pad_numbers_to_net_tie_groups;
use crate::pcb::item::Drawing;
use crate::router::pns_kicad_iface::net_handle;
use crate::router::router_tool::{FieldProbe, RouterTool};

use super::super::pcb_route_field::{CAP, TILE, stamp};
use super::super::pcb_route_limits::ViaBan;
use super::super::pcb_route_spec::Spec;
use super::lattice::{Lattice, SIDE};
use super::style::Style;

pub(super) const OPEN: u16 = 0;
pub(super) const SHUT: u16 = u16::MAX;

pub(super) struct Walls {
    pub(super) track: Vec<u16>,
    pub(super) neck: Option<Vec<u16>>,
    pub(super) via: Vec<u16>,
    pub(super) small: Option<Vec<u16>>,
}

fn block(cell: &mut u16, owner: u16) {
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
    pub(super) tool: &'a mut RouterTool,
    pub(super) board: &'a Board,
    pub(super) spec: &'a RefCell<Spec>,
}

impl Mason<'_> {
    pub(super) fn build(&mut self, style: &Style, nets: &[i32]) -> Walls {
        let mut track = vec![OPEN; self.lattice.nodes()];
        let mut neck = style.necks().then(|| vec![OPEN; self.lattice.nodes()]);
        for (index, &layer) in self.lattice.layers.iter().enumerate() {
            let range = index * self.lattice.flat..(index + 1) * self.lattice.flat;
            self.shapes(FieldProbe::Track { layer, width: style.width[index] }, style.width[index] / 2, nets, &mut track[range.clone()]);
            if let Some(neck) = &mut neck {
                self.shapes(FieldProbe::Track { layer, width: style.neck[index] }, style.neck[index] / 2, nets, &mut neck[range]);
            }
        }
        let mut via = self.holes(style.via, nets);
        let mut small = (style.small != style.via).then(|| self.holes(style.small, nets));
        if self.spec.borrow().has_disallows() {
            self.disallow(nets[0], &mut track, neck.as_deref_mut(), &mut via, small.as_deref_mut());
        }
        Walls { track, neck, via, small }
    }

    fn holes(&mut self, size: (i32, i32), nets: &[i32]) -> Vec<u16> {
        let mut via = vec![OPEN; self.lattice.flat];
        self.shapes(FieldProbe::Via { diameter: size.0, drill: size.1 }, size.0 / 2, nets, &mut via);
        self.ban(size, &mut via);
        via
    }

    fn shapes(&mut self, probe: FieldProbe, reach: i32, nets: &[i32], out: &mut [u16]) {
        self.shapes_seen_by(probe, reach, nets[0], None, out);
        if let Some(&second) = nets.get(1) {
            self.shapes_seen_by(probe, reach, second, Some(nets[0]), out);
        }
    }

    fn shapes_seen_by(&mut self, probe: FieldProbe, reach: i32, net: i32, only: Option<i32>, out: &mut [u16]) {
        let Lattice { pitch, nx, ny, .. } = *self.lattice;
        let half = TILE * pitch / 2;
        let radius = (f64::from(half) * std::f64::consts::SQRT_2).ceil() as i32 + reach + CAP;
        let tracks = matches!(probe, FieldProbe::Track { .. });
        let mut cells = [CAP; SIDE * SIDE];
        for ty in 0..ny / SIDE {
            for tx in 0..nx / SIDE {
                let corner = self.lattice.place((tx * SIDE) as i32, (ty * SIDE) as i32);
                let centre = V2::new(corner.x + half, corner.y + half);
                self.tool.visit_obstacle_items(net_handle(net), None, None, probe, centre, radius, &mut |shape, reach, owner, id| {
                    if only.is_some_and(|only| only != owner) {
                        return;
                    }
                    cells.fill(CAP);
                    if stamp(&mut cells, corner, pitch, &shape, reach) == 0 {
                        return;
                    }
                    let sag = if tracks { (i64::from(pitch).pow(2) / (4 * i64::from(reach.max(pitch)))) as i32 } else { 0 };
                    let owner = u16::try_from(owner).ok().filter(|&owner| owner != OPEN).unwrap_or(SHUT);
                    let tie = id.and_then(|id| self.ties.0.get(&id));
                    for (row, slack) in cells.chunks_exact(SIDE).enumerate() {
                        let start = (ty * (nx / SIDE) + tx) * SIDE * SIDE + row * SIDE;
                        for (at, (cell, &slack)) in out[start..start + SIDE].iter_mut().zip(slack).enumerate() {
                            if slack < sag {
                                block(cell, tie.map_or(owner, |tie| tie.owner(V2::new(corner.x + at as i32 * pitch, corner.y + row as i32 * pitch))));
                            }
                        }
                    }
                });
            }
        }
    }

    fn ban(&mut self, (diameter, drill): (i32, i32), via: &mut [u16]) {
        let ban = ViaBan::of(self.board, &[], diameter, drill, self.tool.hole_to_hole_min());
        for (index, cell) in via.iter_mut().enumerate().filter(|(_, cell)| **cell != SHUT) {
            if !ban.clear(self.lattice.at(index as u32)) {
                *cell = SHUT;
            }
        }
    }

    fn disallow(&mut self, net: i32, track: &mut [u16], mut neck: Option<&mut [u16]>, via: &mut [u16], small: Option<&mut [u16]>) {
        let lattice = self.lattice;
        let mut spec = self.spec.borrow_mut();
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
            shut(&mut cells, index * lattice.flat, &mut |at| spec.allows_track(net, layer, at));
        }
        let mut cells: Vec<&mut [u16]> = std::iter::once(via).chain(small).collect();
        shut(&mut cells, 0, &mut |at| spec.allows_via(net, at));
    }
}
