// Port of KiCad 10.0.8 pcbnew/router/pns_drag_algo.h.

use crate::geom::V2;
use crate::settings::layer_ids::UNDEFINED_LAYER;

use super::pns_algo_base::AlgoCtx;
use super::pns_component_dragger::ComponentDragger;
use super::pns_dragger::Dragger;
use super::pns_item::{ItemId, NetHandle};
use super::pns_itemset::ItemSet;
use super::pns_multi_dragger::MultiDragger;
use super::pns_node::NodeId;
use super::pns_router::DM_COMPONENT;
use super::part_dragger::PartDragger;

pub enum DragAlgo {
    Dragger(Dragger),
    Component(ComponentDragger),
    Multi(MultiDragger),
    Part(PartDragger),
}

impl DragAlgo {
    pub fn set_world(&mut self, world: NodeId) {
        match self {
            DragAlgo::Dragger(d) => d.set_world(world),
            DragAlgo::Component(d) => d.set_world(world),
            DragAlgo::Multi(d) => d.set_world(world),
            DragAlgo::Part(d) => d.set_world(world),
        }
    }

    pub fn start(&mut self, ctx: &mut AlgoCtx<'_, '_>, p: V2, primitives: &ItemSet) -> bool {
        match self {
            DragAlgo::Dragger(d) => d.start(ctx, p, primitives),
            DragAlgo::Component(d) => d.start(ctx.world, p, primitives),
            DragAlgo::Multi(d) => d.start(ctx, p, primitives),
            DragAlgo::Part(d) => d.start(ctx.world, p),
        }
    }

    pub fn drag(&mut self, ctx: &mut AlgoCtx<'_, '_>, p: V2) -> bool {
        match self {
            DragAlgo::Dragger(d) => d.drag(ctx, p),
            DragAlgo::Component(d) => d.drag(ctx.world, p),
            DragAlgo::Multi(d) => d.drag(ctx, p),
            DragAlgo::Part(d) => d.drag(ctx, p),
        }
    }

    pub fn fix_route(&mut self, ctx: &mut AlgoCtx<'_, '_>, force_commit: bool) -> bool {
        match self {
            DragAlgo::Dragger(d) => d.fix_route(ctx, force_commit),
            DragAlgo::Component(d) => d.fix_route(ctx, force_commit),
            DragAlgo::Multi(d) => d.fix_route(ctx, force_commit),
            DragAlgo::Part(d) => d.fix_route(ctx),
        }
    }

    pub fn current_node(&self) -> NodeId {
        match self {
            DragAlgo::Dragger(d) => d.current_node(),
            DragAlgo::Component(d) => d.current_node(),
            DragAlgo::Multi(d) => d.current_node(),
            DragAlgo::Part(d) => d.current_node(),
        }
    }

    pub fn current_nets(&self) -> Vec<NetHandle> {
        match self {
            DragAlgo::Dragger(d) => d.current_nets(),
            DragAlgo::Component(d) => d.current_nets(),
            DragAlgo::Multi(d) => d.current_nets(),
            DragAlgo::Part(_) => Vec::new(),
        }
    }

    pub fn current_layer(&self) -> i32 {
        match self {
            DragAlgo::Dragger(d) => d.current_layer(),
            DragAlgo::Component(d) => d.current_layer(),
            DragAlgo::Multi(d) => d.current_layer(),
            DragAlgo::Part(_) => UNDEFINED_LAYER,
        }
    }

    pub fn traces(&self) -> ItemSet {
        match self {
            DragAlgo::Dragger(d) => d.traces(),
            DragAlgo::Component(d) => d.traces(),
            DragAlgo::Multi(d) => d.traces(),
            DragAlgo::Part(d) => d.traces(),
        }
    }

    pub fn set_mode(&mut self, mode: i32) {
        match self {
            DragAlgo::Dragger(d) => d.set_mode(mode),
            DragAlgo::Component(_) | DragAlgo::Part(_) => {}
            DragAlgo::Multi(d) => d.set_mode(mode),
        }
    }

    pub fn mode(&self) -> i32 {
        match self {
            DragAlgo::Dragger(d) => d.mode(),
            DragAlgo::Component(d) => d.mode(),
            DragAlgo::Multi(d) => d.mode(),
            DragAlgo::Part(_) => DM_COMPONENT,
        }
    }

    pub fn get_force_mark_obstacles_mode(&self, drag_status: &mut bool) -> bool {
        match self {
            DragAlgo::Dragger(d) => d.get_force_mark_obstacles_mode(drag_status),
            DragAlgo::Component(d) => d.get_force_mark_obstacles_mode(drag_status),
            DragAlgo::Multi(d) => d.get_force_mark_obstacles_mode(drag_status),
            DragAlgo::Part(_) => false,
        }
    }

    pub fn get_last_committed_leader_segments(&self) -> Vec<ItemId> {
        match self {
            DragAlgo::Multi(d) => d.get_last_committed_leader_segments(),
            DragAlgo::Dragger(_) | DragAlgo::Component(_) | DragAlgo::Part(_) => Vec::new(),
        }
    }
}
