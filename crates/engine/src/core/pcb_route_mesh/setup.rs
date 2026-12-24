use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use crate::geom::V2;
use crate::kiid::Kiid;
use crate::pcb::board::Board;
use crate::pcb::board_outline::update_board_outline;
use crate::router::pns_kicad_iface::net_handle;
use crate::router::router_tool::RouterTool;

use super::super::CommandError;
use super::super::job::Job;
use super::super::pcb_route::RouterInputs;
use super::super::pcb_route_auto::Plan;
use super::super::pcb_route_spec::Spec;
use super::lattice::{self, Lattice};
use super::negotiate::Mesh;
use super::nets::Net;
use super::style::{self, Gaps, Style};
use super::walls::{Mason, Ties};
use super::{Recipe, couples, openings, search, stubs};

const FEW_CELLS: i32 = 2;
const MOST_NODES: i64 = 10_000_000;
const FINEST: i32 = 25_000;
const COARSEST: i32 = 200_000;
const PLANE_COST: u32 = 6 * search::STEP;
const OPENING: u16 = 3_000;

#[derive(Default)]
pub(super) struct Styles {
    all: Vec<Style>,
    members: Vec<Vec<i32>>,
    of: BTreeMap<i32, usize>,
}

pub(super) struct Survey<'a> {
    pub(super) plan: &'a Plan,
    pub(super) base: &'a Board,
    pub(super) inputs: &'a RouterInputs,
    pub(super) starts: &'a BTreeMap<i32, V2>,
    pub(super) recipe: Recipe,
    pub(super) coupled: usize,
    pub(super) job: &'a Job,
}

impl Survey<'_> {
    pub(super) fn styles(&self, spec: &mut Spec) -> Result<(RouterTool, Styles), CommandError> {
        let layers = self.base.enabled_layers.cu_stack();
        let mut tool = self.inputs.build(&self.plan.world_board(self.base))?;
        tool.use_command_settings();
        let board_least = tool.board_min_track_width();
        let presets = style::preset_vias(self.base, self.inputs.project_file());
        let mut styles = Styles::default();
        for (&net, &at) in self.starts {
            let narrowest: Vec<i32> = layers.iter().map(|&layer| tool.width_rule_min(at, net_handle(net), layer).unwrap_or(0).max(board_least)).collect();
            let style = Style::of(self.plan, spec, &layers, net, at, &narrowest, &presets);
            let index = styles.all.iter().position(|known| *known == style).unwrap_or_else(|| {
                styles.all.push(style);
                styles.members.push(Vec::new());
                styles.all.len() - 1
            });
            styles.members[index].push(net);
            styles.of.insert(net, index);
        }
        Ok((tool, styles))
    }

    pub(super) fn lattice(&self, styles: &Styles) -> Lattice {
        let layers = self.base.enabled_layers.cu_stack();
        let mut area = update_board_outline(self.base).bbox(0);
        for pad in self.base.footprints.iter().flat_map(|footprint| &footprint.pads) {
            area.merge_point(pad.pos);
        }
        let common = styles.all.iter().zip(&styles.members).filter(|(_, nets)| 20 * nets.len() >= self.starts.len());
        let unit = common.map(|(style, _)| style.unit()).min().unwrap_or(COARSEST);
        let pitch_at = |cells: i32| (unit / cells.max((unit + COARSEST - 1) / COARSEST)).max(FINEST);
        let nodes = |pitch: i32| area.width() / i64::from(pitch) * (area.height() / i64::from(pitch)) * layers.len() as i64;
        let pitch = Some(pitch_at(self.recipe.cells)).filter(|&pitch| nodes(pitch) < MOST_NODES).unwrap_or(pitch_at(FEW_CELLS));
        Lattice::over(&area, pitch, lattice::phase(self.base, pitch, unit), layers)
    }

    pub(super) fn mesh<'l>(&'l self, lattice: &'l Lattice, styles: Styles, tool: &mut RouterTool, spec: &RefCell<Spec>, bridged: &BTreeSet<Kiid>) -> Mesh<'l> {
        let Survey { plan, base, inputs, starts, recipe, coupled, job } = *self;
        let mut mason = Mason { ties: Ties::of(base), lattice, tool, board: base, spec };
        let walls: Vec<_> = styles.all.iter().zip(&styles.members).map(|(style, nets)| mason.build(style, nets)).collect();
        let mut surveyor = stubs::Surveyor { lattice, tool, board: base, tips: couples::tips(base, coupled) };
        let poured: BTreeSet<i32> = base.zones.iter().filter(|zone| !zone.is_rule_area).map(|zone| zone.net).collect();
        let nets = starts.keys().map(|&code| {
            let style = styles.of[&code];
            let stubs = surveyor.stubs(code, &styles.all[style], &walls[style]);
            let allowed = lattice.layers.iter().enumerate().filter(|&(_, &layer)| plan.allows(code, layer)).fold(0, |mask, (index, _)| mask | 1 << index);
            Net::unset(code, style, allowed, poured.contains(&code), stubs)
        }).collect();
        let via_costs = [recipe.first_via_length, recipe.via_length].map(|length| (length / lattice.pitch) as u32 * search::STEP);
        let room = styles.all.iter().map(|style| style.width[0] / 2).max().unwrap_or(0);
        let mut mesh = Mesh::new(lattice, styles.all, walls, nets, self.layer_costs(lattice), via_costs, &Gaps::of(base, inputs.project_file()), job);
        openings::price_openings(base, bridged, lattice, room, OPENING, &mut mesh.history);
        mesh.calm = mesh.history.clone();
        mesh
    }

    fn layer_costs(&self, lattice: &Lattice) -> Vec<u32> {
        let outer = [0, lattice.layers.len() - 1];
        lattice.layers.iter().enumerate().map(|(index, layer)| if self.plan.planes().contains(layer) && !outer.contains(&index) { PLANE_COST } else { search::STEP }).collect()
    }
}
