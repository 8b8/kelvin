use crate::geom::V2;

use super::super::maze::Patience;
use super::super::bundle_dragger::BundleDragger;
use super::super::part_dragger::{Blocked, PartDragger};
use super::super::ribbon::RibbonPlacer;
use super::super::pns_itemset::ItemSet;
use super::super::pns_line::Line;
use super::{AlgoCtx, DragAlgo, Placer, Router, RouterState};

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
                let (node, traces) = (ribbon.current_node(), ribbon.traces());
                self.iface.erase_view();
                self.update_view(node, &traces, false);
            }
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
            _ => self.dragger.as_ref().is_some_and(DragAlgo::is_unfinished),
        }
    }

    pub fn part_dragger_mut(&mut self) -> Option<&mut PartDragger> {
        match &mut self.dragger {
            Some(DragAlgo::Part(dragger)) => Some(dragger),
            _ => None,
        }
    }
}
