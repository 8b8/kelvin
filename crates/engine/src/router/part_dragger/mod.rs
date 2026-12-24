use std::collections::{BTreeMap, BTreeSet};

use crate::geom::shape_line_chain::ShapeLineChain;
use crate::geom::V2;
use crate::kiid::Kiid;

use super::pns_algo_base::AlgoCtx;
use super::pns_item::{ItemId, ItemRef, NetHandle, ANY_T, ARC_T, HOLE_T, MK_LOCKED, SEGMENT_T, SOLID_T, VIA_T};
use super::pns_itemset::ItemSet;
use super::pns_joint::Joint;
use super::pns_line::Line;
use super::pns_link_holder::LinkHolder;
use super::pns_node::{CollisionSearchOptions, NodeId, Obstacle, World};
use super::pns_optimizer::{Optimizer, KEEP_TOPOLOGY, MERGE_SEGMENTS};
use super::pns_router::commit_routing;
use super::pns_routing_settings::PnsMode;
use super::pns_shove::{Shove, ShoveStatus, SHP_SHOVE};
use super::pns_via::ViaHandle;
use super::pns_walkaround::{WalkPolicy, Walkaround, WalkaroundStatus};

mod push;
mod tether;

pub use push::PartBody;

const WAYS_TRIED: usize = 14;
const VIA_PUSHES: usize = 4;
const TIDIED_BESIDE: usize = 3;
const WALK_STRETCH: f64 = 2.0;
const WALK_ROOM: f64 = 4e6;
const VIA_ESCAPES: [(i32, i32); 8] = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)];

#[derive(Clone)]
struct Tether {
    line: Line,
    ends: [Option<usize>; 2],
    held: [bool; 2],
}

struct Rider {
    item: ItemId,
    body: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    ByPart(Kiid),
    ByCopper(Option<Kiid>),
    NoRoom,
}

struct Placed {
    top: NodeId,
    node: NodeId,
    moved: ItemSet,
    offsets: Vec<V2>,
}

struct Attempt {
    node: NodeId,
    moved: Vec<ItemId>,
    rigid: Vec<Line>,
    waiting: Vec<Line>,
}

impl Attempt {
    fn wait_with(&mut self, world: &mut World<'_>, line: Line) {
        hold_ends(world, self.node, &line, true);
        self.waiting.push(line);
    }
}

fn hold_ends(world: &mut World<'_>, node: NodeId, line: &Line, hold: bool) {
    for end in [line.cpoint(0), line.clast_point()] {
        world.lock_joint(node, end, &ItemRef::from(line), hold);
    }
}

pub struct PartDragger {
    world: NodeId,
    start: V2,
    bodies: Vec<PartBody>,
    dragged: usize,
    push_parts: bool,
    active: BTreeSet<usize>,
    riders: Vec<Rider>,
    tethers: Vec<Tether>,
    known: BTreeSet<ItemId>,
    legal: Option<Placed>,
    blocked: Option<Blocked>,
}

impl PartDragger {
    pub fn new(world: NodeId, bodies: Vec<PartBody>, dragged: usize) -> PartDragger {
        PartDragger {
            world,
            start: V2::ZERO,
            bodies,
            dragged,
            push_parts: false,
            active: BTreeSet::new(),
            riders: Vec::new(),
            tethers: Vec::new(),
            known: BTreeSet::new(),
            legal: None,
            blocked: None,
        }
    }

    pub fn set_world(&mut self, world: NodeId) {
        self.world = world;
    }

    pub fn set_push_parts(&mut self, push_parts: bool, neighbours: Option<Vec<PartBody>>) {
        self.push_parts = push_parts;
        self.bodies.extend(neighbours.into_iter().flatten());
    }

    pub fn knows_neighbours(&self) -> bool {
        self.bodies.len() > self.dragged
    }

    pub fn dragged_parts(&self) -> Vec<Kiid> {
        self.bodies[..self.dragged].iter().map(|body| body.uuid).collect()
    }

    pub fn start(&mut self, world: &World<'_>, p: V2) -> bool {
        self.start = p;
        self.prepare(world, 0..self.dragged);
        !self.riders.is_empty()
    }

    fn prepare(&mut self, world: &World<'_>, moving: impl Iterator<Item = usize>) {
        let known = self.active.len();
        self.active.extend(moving);
        if self.active.len() == known {
            return;
        }
        self.riders.clear();
        self.tethers.clear();

        let mut anchors: BTreeMap<(V2, NetHandle), usize> = BTreeMap::new();
        let mut on_anchor: Vec<(usize, ItemId)> = Vec::new();
        let mut riding = BTreeSet::new();
        for &body in &self.active {
            for &solid in &self.bodies[body].solids {
                self.riders.push(Rider { item: solid, body });
                riding.insert(solid);
                let item = world.item(solid);
                if !item.is_routable() {
                    continue;
                }
                let pad = item.as_solid().expect("a part moves its pads as solids");
                let own = world.find_joint_for(self.world, pad.pos, &item).into_iter();
                let near = world.query_joints(self.world, &pad.hull(0, 0).bbox(0), pad.base.layers, SEGMENT_T | ARC_T | VIA_T);
                let ends_inside = |joint: &Joint| {
                    let ends = joint.via(world).is_some() || joint.link_count(world, ANY_T) == 1;
                    ends && joint.net() == item.net() && joint.pos() != pad.pos && item.shape(item.layer()).is_some_and(|shape| shape.collide_point(joint.pos(), 0, None, None))
                };
                for joint in own.chain(near.into_iter().filter(|joint| ends_inside(joint))) {
                    anchors.entry((joint.pos(), joint.net())).or_insert(body);
                    on_anchor.extend(joint.link_list().iter().map(|link| (body, *link)));
                }
            }
        }

        let mut tied = BTreeSet::new();
        for (body, link) in on_anchor {
            let item = world.item(link);
            if item.of_kind(VIA_T) {
                if !item.is_virtual() && item.base().marker & MK_LOCKED == 0 && riding.insert(link) {
                    self.riders.push(Rider { item: link, body });
                }
            } else if item.of_kind(SEGMENT_T | ARC_T) && !tied.contains(&link) {
                let line = world.assemble_line(self.world, link);
                tied.extend(line.links().iter().copied());
                let ends = [line.cpoint(0), line.clast_point()].map(|end| anchors.get(&(end, line.base.net)).copied());
                let locked = |link: Option<&ItemId>| link.is_some_and(|link| world.item(*link).base().marker & MK_LOCKED != 0);
                let held = [locked(line.links().first()), locked(line.links().last())];
                if ends.iter().any(Option::is_some) {
                    self.tethers.push(Tether { line, ends, held });
                }
            }
        }

        let mut known = BTreeSet::new();
        let riders = self.riders.iter().map(|rider| world.item(rider.item));
        for item in riders.chain(self.tethers.iter().map(|tether| ItemRef::from(&tether.line))) {
            let mut found = BTreeSet::new();
            world.query_colliding(self.world, item, &mut found, &CollisionSearchOptions::default());
            known.extend(found.iter().filter_map(|obstacle| obstacle.item.stored()));
        }
        self.known = known;
    }

    fn collisions(&self, world: &World<'_>, node: NodeId, item: ItemRef<'_>) -> BTreeSet<Obstacle> {
        let fresh = |item: ItemRef<'_>| item.id.is_none_or(|id| !self.known.contains(&id));
        let options = CollisionSearchOptions { filter: (!self.known.is_empty()).then_some(&fresh), ..CollisionSearchOptions::default() };
        let mut found = BTreeSet::new();
        world.query_colliding(node, item, &mut found, &options);
        found
    }

    fn free(&self, world: &World<'_>, node: NodeId, line: &Line, kinds: i32) -> bool {
        let fresh = |item: ItemRef<'_>| item.id.is_none_or(|id| !self.known.contains(&id));
        let options = CollisionSearchOptions { kind_mask: kinds, limit_count: 1, filter: (!self.known.is_empty()).then_some(&fresh), ..CollisionSearchOptions::default() };
        world.check_colliding_opts(node, ItemRef::from(line), &options).is_none()
    }

    fn best_way(&self, world: &World<'_>, node: NodeId, tether: &Tether, ways: Vec<ShapeLineChain>) -> Result<Line, Line> {
        let shaped = |chain: ShapeLineChain| {
            let mut line = tether.line.clone();
            line.clear_links();
            line.set_shape(chain);
            line
        };
        let mut past_solids = None;
        let mut tidiest = None;
        for line in ways.into_iter().map(shaped).filter(|line| !line.has_loops()).take(WAYS_TRIED) {
            if self.free(world, node, &line, ANY_T) {
                return Ok(line);
            }
            if past_solids.is_none() && self.free(world, node, &line, SOLID_T) {
                past_solids = Some(line);
            } else if tidiest.is_none() {
                tidiest = Some(line);
            }
        }
        match past_solids.or(tidiest) {
            Some(line) => Err(line),
            None => Ok(shaped(ShapeLineChain::new())),
        }
    }

    fn reroute(&self, world: &World<'_>, node: NodeId, tether: &Tether, shift: [Option<V2>; 2]) -> Result<Line, Line> {
        let width = tether.line.width();
        let first = &tether.line.line;
        let to = |chain: &ShapeLineChain, end: usize| chain.cpoint(0) + shift[end].unwrap_or_default();
        let backward = |chain: ShapeLineChain| tether::rerouted(&chain.reverse(), to(&chain.reverse(), 1), width, tether.held[1]);
        let ways = match shift {
            [Some(_), None] => tether::rerouted(first, to(first, 0), width, tether.held[0]),
            [Some(_), Some(_)] => tether::rerouted(first, to(first, 0), width, tether.held[0]).into_iter().next().map(backward).unwrap_or_default(),
            _ => backward(first.clone()),
        };
        self.best_way(world, node, tether, ways)
    }

    fn ride(&self, world: &mut World<'_>, node: NodeId, offsets: &[V2]) -> Vec<ItemId> {
        let mut moved = Vec::with_capacity(self.riders.len());
        let moving = || self.riders.iter().filter(|rider| offsets[rider.body] != V2::ZERO);
        for rider in moving() {
            world.remove(node, rider.item);
        }
        for rider in moving() {
            let offset = offsets[rider.body];
            let marker = world.item(rider.item).base().marker;
            let id = if let Some(solid) = world.item(rider.item).as_solid() {
                let mut copy = solid.clone();
                copy.set_pos(solid.pos + offset);
                world.add_solid(node, copy)
            } else {
                let mut copy = world.item(rider.item).as_via().expect("a rider is a pad or a via").clone_item();
                copy.set_pos(copy.pos + offset);
                world.add_via(node, copy)
            };
            world.base_mut(id).mark(marker);
            moved.push(id);
        }
        moved
    }

    fn place(&self, ctx: &mut AlgoCtx<'_, '_>, top: NodeId, offsets: &[V2]) -> Result<(NodeId, ItemSet), Blocked> {
        let world = &mut *ctx.world;
        let moved = self.ride(world, top, offsets);
        let mut attempt = Attempt { node: top, moved, rigid: Vec::new(), waiting: Vec::new() };
        let shift = |tether: &Tether| tether.ends.map(|end| end.map(|body| offsets[body]).filter(|offset| *offset != V2::ZERO));
        let moving = || self.tethers.iter().map(|tether| (tether, shift(tether))).filter(|(_, shift)| shift.iter().any(Option::is_some));
        for (tether, _) in moving() {
            world.remove_line(top, &mut tether.line.clone());
        }
        for (tether, shift) in moving() {
            if let Some(offset) = shift[0].filter(|_| shift[0] == shift[1]) {
                let mut line = tether.line.clone();
                line.clear_links();
                line.line.move_by(offset);
                world.add_line(top, &mut line, false);
                attempt.rigid.push(line);
                continue;
            }
            match self.reroute(world, top, tether, shift) {
                Ok(line) if line.segment_count() == 0 => {}
                Ok(mut line) => world.add_line(top, &mut line, false),
                Err(line) => attempt.wait_with(world, line),
            }
        }

        let pressed = self.pressed(world, &attempt)?;
        self.push_vias(ctx, &mut attempt, pressed)?;
        self.lift_traces(ctx.world, &mut attempt)?;
        self.make_way(ctx, &mut attempt, top)?;
        let mut moved = ItemSet::new();
        attempt.moved.iter().for_each(|id| moved.add(*id));
        Ok((attempt.node, moved))
    }

    fn pressed(&self, world: &World<'_>, attempt: &Attempt) -> Result<BTreeSet<ItemId>, Blocked> {
        let mut pressed = BTreeSet::new();
        let solids = attempt.moved.iter().map(|id| world.item(*id));
        for item in solids.chain(attempt.rigid.iter().map(ItemRef::from)) {
            for hit in self.collisions(world, attempt.node, item).iter().filter_map(|obstacle| obstacle.item.stored()) {
                let hit = if world.item(hit).of_kind(HOLE_T) { ItemId(hit.0 - 1) } else { hit };
                let item = world.item(hit);
                let fixed = item.base().marker & MK_LOCKED != 0 || !item.of_kind(SEGMENT_T | ARC_T | VIA_T);
                if fixed || attempt.moved.contains(&hit) {
                    let owner = item.parent().map(|parent| Blocked::ByPart(parent.uuid));
                    return Err(owner.unwrap_or(Blocked::ByCopper(item.board_item().map(|on_board| on_board.uuid))));
                }
                pressed.insert(hit);
            }
        }
        Ok(pressed)
    }

    fn push_vias(&self, ctx: &mut AlgoCtx<'_, '_>, attempt: &mut Attempt, pressed: BTreeSet<ItemId>) -> Result<(), Blocked> {
        for id in pressed {
            let Some(via) = ctx.world.item(id).as_via() else { continue };
            let handle = ViaHandle::new(via.pos, via.base.layers, via.base.net);
            if ctx.world.find_via_by_handle(attempt.node, &handle) != Some(id) {
                continue;
            }
            let pushed = self.via_escapes(ctx.world, attempt.node, via).into_iter().find_map(|to| {
                let mut shove = Shove::new(attempt.node);
                shove.add_heads_via(handle, to, SHP_SHOVE);
                (shove.run(ctx) == ShoveStatus::Ok).then(|| shove.current_node())
            });
            attempt.node = pushed.ok_or(Blocked::NoRoom)?;
        }
        Ok(())
    }

    fn lift_traces(&self, world: &mut World<'_>, attempt: &mut Attempt) -> Result<(), Blocked> {
        let mut lifted = BTreeSet::new();
        for id in self.pressed(world, attempt)? {
            if world.item(id).of_kind(VIA_T) {
                return Err(Blocked::NoRoom);
            }
            if lifted.contains(&id) {
                continue;
            }
            let mut line = world.assemble_line(attempt.node, id);
            if line.has_locked_segments(world) {
                return Err(Blocked::ByCopper(None));
            }
            lifted.extend(line.links().iter().copied());
            world.remove_line(attempt.node, &mut line);
            line.clear_links();
            attempt.wait_with(world, line);
        }
        Ok(())
    }

    fn via_escapes(&self, world: &World<'_>, node: NodeId, via: &super::pns_via::Via) -> Vec<V2> {
        let step = via.diameter(via.base.layers.start()) / 4;
        let around = (1..=16).flat_map(|ring| VIA_ESCAPES.map(|(x, y)| V2::new(x * ring * step, y * ring * step)));
        let mut pushing = Vec::new();
        for offset in around {
            let mut moved = via.clone_item();
            moved.set_pos(via.pos + offset);
            if world.check_colliding(node, ItemRef::from(&moved), SOLID_T).is_some() {
                continue;
            }
            if world.check_colliding(node, ItemRef::from(&moved), ANY_T).is_none() {
                pushing.insert(0, moved.pos);
                break;
            }
            pushing.push(moved.pos);
        }
        pushing.truncate(VIA_PUSHES);
        pushing
    }

    fn make_way(&self, ctx: &mut AlgoCtx<'_, '_>, attempt: &mut Attempt, top: NodeId) -> Result<(), Blocked> {
        let mut waiting = std::mem::take(&mut attempt.waiting);
        while !waiting.is_empty() {
            let before = waiting.len();
            waiting.retain(|line| match self.fit(ctx, attempt.node, line) {
                Some(settled) => {
                    attempt.node = settled;
                    hold_ends(ctx.world, settled, line, false);
                    false
                }
                None => true,
            });
            if waiting.len() == before {
                return Err(Blocked::NoRoom);
            }
        }
        if attempt.node != top {
            let (_, added) = ctx.world.get_updated_items(attempt.node);
            if added.iter().any(|id| !self.collisions(ctx.world, attempt.node, ctx.world.item(*id)).is_empty()) {
                return Err(Blocked::NoRoom);
            }
        }
        Ok(())
    }

    fn fit(&self, ctx: &mut AlgoCtx<'_, '_>, node: NodeId, line: &Line) -> Option<NodeId> {
        if ctx.settings.mode() == PnsMode::Shove {
            self.shove(ctx, node, line).or_else(|| self.walk(ctx, node, line))
        } else {
            self.walk(ctx, node, line).or_else(|| self.shove(ctx, node, line))
        }
    }

    fn walked(&self, ctx: &AlgoCtx<'_, '_>, node: NodeId, line: &Line, solids_only: bool) -> Option<Line> {
        if self.free(ctx.world, node, line, if solids_only { SOLID_T } else { ANY_T }) {
            return Some(line.clone());
        }
        [&[WalkPolicy::Shortest][..], &[WalkPolicy::Cw, WalkPolicy::Ccw]].into_iter().find_map(|policies| {
            let mut walkaround = Walkaround::new(node, ctx.settings);
            walkaround.set_allowed_policies(policies);
            walkaround.set_solids_only(solids_only);
            walkaround.set_length_limit(true, WALK_STRETCH + WALK_ROOM / (line.line.length() as f64).max(1.0));
            let result = walkaround.route(ctx.world, ctx.settings, line);
            let done = policies.iter().map(|policy| *policy as usize).filter(|policy| result.status[*policy] == WalkaroundStatus::Done);
            done.map(|policy| result.lines[policy].clone()).min_by_key(|line| line.line.length())
        })
    }

    fn walk(&self, ctx: &mut AlgoCtx<'_, '_>, node: NodeId, line: &Line) -> Option<NodeId> {
        let walked = self.walked(ctx, node, line, false)?;
        self.lay(ctx, node, line, walked).then_some(node)
    }

    fn shove(&self, ctx: &mut AlgoCtx<'_, '_>, node: NodeId, line: &Line) -> Option<NodeId> {
        let head = self.walked(ctx, node, line, true)?;
        let mut shove = Shove::new(node);
        shove.add_heads_line(ctx.world, &head, SHP_SHOVE);
        if shove.run(ctx) != ShoveStatus::Ok {
            return None;
        }
        let settled = shove.current_node();
        let head = if shove.heads_modified(0) { shove.get_modified_head(0) } else { head };
        self.lay(ctx, settled, line, head).then_some(settled)
    }

    fn tidied(&self, ctx: &AlgoCtx<'_, '_>, node: NodeId, before: &Line, line: &Line) -> Line {
        let (old, new) = (before.line.cpoints(), line.line.cpoints());
        let kept = old.iter().zip(new).take_while(|(old, new)| old == new).count();
        let kept_after = old.iter().rev().zip(new.iter().rev()).take_while(|(old, new)| old == new).count();
        let from = kept.saturating_sub(TIDIED_BESIDE) as i32;
        let to = (new.len() + TIDIED_BESIDE).saturating_sub(kept_after).min(new.len() - 1) as i32;
        let mut tidy = line.clone();
        if to - from < 2 || line.arc_count() > 0 {
            return tidy;
        }
        tidy.set_shape(line.line.slice(from, to));
        Optimizer::optimize_line(&mut tidy, MERGE_SEGMENTS | KEEP_TOPOLOGY, ctx.world, node, ctx.settings.get_corner_mode(), V2::ZERO);
        let mut chain = line.line.slice(0, from);
        chain.append_chain(&tidy.line);
        chain.append_chain(&line.line.slice(to, -1));
        chain.simplify2(true);
        tidy.set_shape(chain);
        tidy.clear_links();
        tidy
    }

    fn lay(&self, ctx: &mut AlgoCtx<'_, '_>, node: NodeId, before: &Line, mut line: Line) -> bool {
        line.clear_links();
        line.remove_via();
        let tidy = self.tidied(ctx, node, before, &line);
        let Some(mut laid) = [tidy, line].into_iter().find(|line| self.free(ctx.world, node, line, ANY_T)) else { return false };
        ctx.world.add_line(node, &mut laid, false);
        true
    }

    fn together(&self, delta: V2) -> Vec<V2> {
        let mut offsets = vec![V2::ZERO; self.bodies.len()];
        offsets[..self.dragged].fill(delta);
        offsets
    }

    pub fn drag(&mut self, ctx: &mut AlgoCtx<'_, '_>, p: V2) -> bool {
        let delta = p - self.start;
        let offsets = if self.push_parts { push::make_room(&self.bodies, self.dragged, delta) } else { Ok(self.together(delta)) };
        let offsets = match offsets {
            Ok(offsets) => offsets,
            Err(part) => {
                self.blocked = Some(Blocked::ByPart(part));
                return false;
            }
        };
        self.prepare(ctx.world, offsets.iter().enumerate().filter(|(_, offset)| **offset != V2::ZERO).map(|(body, _)| body));

        let top = ctx.world.branch(self.world);
        match self.place(ctx, top, &offsets) {
            Ok((node, moved)) => {
                if let Some(old) = self.legal.replace(Placed { top, node, moved, offsets }) {
                    ctx.world.kill_children(old.top);
                    ctx.world.delete_node(old.top);
                }
                self.blocked = None;
                true
            }
            Err(blocked) => {
                ctx.world.kill_children(top);
                ctx.world.delete_node(top);
                self.blocked = Some(blocked);
                false
            }
        }
    }

    pub fn fix_route(&mut self, ctx: &mut AlgoCtx<'_, '_>) -> bool {
        let Some(placed) = self.legal.take() else { return false };
        commit_routing(ctx.world, placed.node);
        true
    }

    pub fn offsets(&self) -> Vec<(Kiid, V2)> {
        let Some(placed) = &self.legal else { return Vec::new() };
        self.bodies.iter().zip(&placed.offsets).filter(|(_, offset)| **offset != V2::ZERO).map(|(body, offset)| (body.uuid, *offset)).collect()
    }

    pub fn blocked(&self) -> Option<Blocked> {
        self.blocked
    }

    pub fn current_node(&self) -> NodeId {
        self.legal.as_ref().map_or(self.world, |placed| placed.node)
    }

    pub fn traces(&self) -> ItemSet {
        self.legal.as_ref().map(|placed| placed.moved.clone()).unwrap_or_default()
    }
}
