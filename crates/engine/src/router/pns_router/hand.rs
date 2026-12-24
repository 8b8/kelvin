use crate::geom::V2;

use super::super::maze::Patience;
use super::super::bundle_dragger::BundleDragger;
use super::super::part_dragger::{Blocked, PartDragger};
use super::super::ribbon::RibbonPlacer;
use super::super::pns_itemset::ItemSet;
use super::super::pns_line::Line;
use super::super::pns_node::World;
use super::super::pns_routing_settings::PnsMode;
use super::super::time_limit::{deterministic, while_patient};
use super::{AlgoCtx, DragAlgo, Placer, Router, RouterState, PNS_HEAD_TRACE};

const SHOVE_IN_HAND: i32 = 20;

macro_rules! algo_ctx {
    ($router:expr) => {
        AlgoCtx {
            world: &mut $router.world,
            settings: &$router.settings,
            visible_view_area: $router.visible_view_area,
            failure_reason: &mut $router.failure_reason,
        }
    };
}

impl<'r> Router<'r> {
    pub(in crate::router) fn algo_ctx(&mut self) -> AlgoCtx<'_, 'r> {
        algo_ctx!(self)
    }

    pub(in crate::router) fn current_line(&mut self) -> Option<Line> {
        let traces = self.placer.as_mut()?.traces();
        (traces.size() != 0).then(|| traces.get(&self.world, 0).as_line().cloned())?
    }

    pub(super) fn show_placing(&mut self) {
        let placer = self.placer.as_mut().expect("a placer while routing");
        let current = placer.traces();
        let node = placer.current_node(true);

        let resolver = self.iface.get_rule_resolver().expect("the router needs a rule resolver");

        for entry in &current.items {
            let item = entry.get(&self.world);
            let Some(l) = item.as_line() else { continue };
            let mut clearance = resolver.clearance(item, None, true);

            self.iface.display_item(item, clearance, false, PNS_HEAD_TRACE);

            if l.ends_with_via() {
                let via = l.via_item();
                clearance = resolver.clearance(via, None, true);

                if let Some(hole) = via.hole() {
                    let hole_clearance = resolver.clearance(hole, None, true);
                    let annular_width = 0.max(l.via().diameter(item.layer()) - l.via().drill) / 2;
                    let excess_hole_clearance = hole_clearance - annular_width;

                    if excess_hole_clearance > clearance {
                        clearance = excess_hole_clearance;
                    }
                }

                self.iface.display_item(via, clearance, false, PNS_HEAD_TRACE);
            }
        }

        if let Some(node) = node {
            self.update_view(node, &current, false);
        }
    }

    pub fn start_ribbon(&mut self, mut ribbon: RibbonPlacer) -> bool {
        self.failure_reason.clear();
        if let Some(resolver) = self.iface.get_rule_resolver() {
            resolver.clear_caches();
        }
        ribbon.update_sizes(&self.sizes);
        if !ribbon.start(&mut algo_ctx!(self)) {
            return false;
        }
        self.placer = Some(Placer::Ribbon(ribbon));
        self.state = RouterState::RouteTrack;
        true
    }

    pub fn finish_ribbon(&mut self) -> bool {
        match &mut self.placer {
            Some(Placer::Ribbon(ribbon)) => ribbon.finish(&mut algo_ctx!(self)),
            _ => false,
        }
    }

    pub(in crate::router) fn ghost_of_ribbon(&mut self, patience: &Patience) {
        if let Some(Placer::Ribbon(ribbon)) = &mut self.placer {
            ribbon.find_ghost(&mut algo_ctx!(self), patience);
        }
    }

    pub(in crate::router) fn take_ribbon_ghost(&mut self) -> bool {
        let Some(Placer::Ribbon(ribbon)) = &mut self.placer else { return false };
        ribbon.take_ghost(&mut algo_ctx!(self))
    }

    pub fn start_dragging_parts(&mut self, p: V2, dragger: PartDragger) -> bool {
        self.leader_segments.clear();
        self.failure_reason.clear();
        if let Some(resolver) = self.iface.get_rule_resolver() {
            resolver.clear_caches();
        }
        let mut dragger = DragAlgo::Part(dragger);
        let started = dragger.start(&mut algo_ctx!(self), p, &ItemSet::new());
        if started {
            self.dragger = Some(dragger);
            self.state = RouterState::DragComponent;
        }
        started
    }

    pub fn start_dragging_bundle(&mut self, p: V2, items: &ItemSet) -> bool {
        self.leader_segments.clear();
        self.failure_reason.clear();
        if let Some(resolver) = self.iface.get_rule_resolver() {
            resolver.clear_caches();
        }
        let Some(dragger) = BundleDragger::new(&mut self.world, p, items) else { return false };
        self.dragger = Some(DragAlgo::Bundle(dragger));
        self.state = RouterState::DragSegment;
        true
    }

    pub(in crate::router) fn follow_a_hand(&mut self) {
        self.in_hand = true;
    }

    pub(super) fn move_dragging(&mut self, p: V2) -> bool {
        self.drag_waits = None;
        let brief = self.in_hand && self.settings.mode() == PnsMode::Shove && matches!(&self.dragger, Some(DragAlgo::Dragger(dragger)) if dragger.current_node() != World::ROOT);
        if !brief {
            return self.drag_on(p);
        }
        let limit = std::mem::replace(&mut self.settings.shove_time_limit, SHOVE_IN_HAND);
        let ret = {
            let _counted = deterministic();
            self.drag_on(p)
        };
        self.settings.shove_time_limit = limit;
        self.drag_waits = matches!(&self.dragger, Some(DragAlgo::Dragger(dragger)) if !dragger.has_reached(p)).then_some(p);
        ret
    }

    fn drag_on(&mut self, p: V2) -> bool {
        self.iface.erase_view();

        let dragger = self.dragger.as_mut().expect("a dragger while dragging");
        let ret = dragger.drag(&mut algo_ctx!(self), p);
        let dragged = dragger.traces();

        self.leader_segments = dragger.get_last_committed_leader_segments();

        let node = dragger.current_node();
        self.update_view(node, &dragged, true);
        ret
    }

    pub fn drag_blocked(&self) -> Option<Blocked> {
        match &self.dragger {
            Some(DragAlgo::Part(dragger)) if !dragger.is_unfinished() => dragger.blocked(),
            Some(DragAlgo::Bundle(dragger)) if dragger.is_blocked() => Some(Blocked::NoRoom),
            _ => None,
        }
    }

    pub fn settle(&mut self, patience: &Patience) {
        if let Some(Placer::Ribbon(ribbon)) = &mut self.placer {
            if ribbon.is_unfinished() {
                ribbon.settle(&mut algo_ctx!(self), patience);
                self.iface.erase_view();
                self.show_placing();
            }
            return;
        }
        if let Some(p) = self.drag_waits.take() {
            while_patient(patience, || self.drag_on(p));
            self.drag_waits = patience.is_out().then_some(p);
            return;
        }
        let dragger = self.dragger.as_mut();
        let Some(dragger) = dragger.filter(|dragger| dragger.is_unfinished()) else { return };
        dragger.settle(&mut algo_ctx!(self), patience);
        let (node, dragged) = (dragger.current_node(), dragger.traces());
        self.iface.erase_view();
        self.update_view(node, &dragged, true);
    }

    pub fn is_unfinished(&self) -> bool {
        match &self.placer {
            Some(Placer::Ribbon(ribbon)) => ribbon.is_unfinished(),
            _ => self.drag_waits.is_some() || self.dragger.as_ref().is_some_and(DragAlgo::is_unfinished),
        }
    }

    pub fn part_dragger_mut(&mut self) -> Option<&mut PartDragger> {
        match &mut self.dragger {
            Some(DragAlgo::Part(dragger)) => Some(dragger),
            _ => None,
        }
    }
}
