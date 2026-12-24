use kelvin_engine::router::pns_kicad_iface::Preview;
use serde_json::json;

use super::super::super::State;
use super::super::Active;
use super::loan::{lent, send};
use super::{route, step};

pub(super) fn is_shown(s: &State) -> bool {
    matches!(&s.tools.active, Some(Active::Route(r)) if r.routing && !r.dragging && !r.ghost.items.is_empty())
}

pub(super) fn seek(s: &mut State) {
    let wanted = |r: &mut super::Route| r.routing && !r.dragging && !r.diff_pair && r.replay_at.is_none() && r.waiting.is_empty() && r.pending.is_none() && r.closing.is_none() && !r.sought && r.ghost.items.is_empty();
    if lent(s) || s.loads_wait || s.tour.is_some() || !route(s).is_some_and(wanted) {
        return;
    }
    let (Some(engine), Some(waker)) = (s.engine.as_mut(), s.waker.clone()) else { return };
    let Some(loan) = engine.lend_route_tool() else { return };
    send(s, waker, (loan, vec![("route.ghost", json!({}))]));
    if let Some(r) = route(s) {
        (r.seeking, r.sought) = (true, true);
    }
}

pub(super) fn take(s: &mut State) {
    let lends = s.waker.is_some() && !s.loads_wait && route(s).is_some_and(|r| !r.looping);
    let loan = s.engine.as_mut().filter(|_| lends).and_then(|engine| engine.lend_route_tool());
    let (Some(loan), Some(waker)) = (loan, s.waker.clone()) else {
        step(s, "route.take_ghost", json!({}));
        return;
    };
    let now = s.ui.now;
    send(s, waker, (loan, vec![("route.take_ghost", json!({}))]));
    if let Some(r) = route(s) {
        (r.closing, r.sent_at) = (Some("route.take_ghost"), now);
    }
}

pub(super) fn show_now(s: &mut State) {
    let Some(engine) = s.engine.as_mut() else { return };
    let found = engine.route_step("route.ghost", &json!({})).is_ok();
    let ghost = if found { engine.route_ghost() } else { Preview::default() };
    if let Some(r) = route(s) {
        r.ghost = ghost;
    }
}
