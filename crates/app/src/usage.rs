use std::path::Path;

use kelvin_engine::usage::{Counter, Seen, Timed, report, today};
use serde_json::json;

use crate::shell::State;
use crate::shell::keymap::Action;

#[derive(Default)]
pub struct Usage {
    day: Option<u64>,
}

pub fn choices(dir: &Path) -> (bool, bool) {
    crate::kelvin_json::try_read(dir).map_or((false, false), |settings| (settings["usage"]["share"] != false, settings["usage"]["improve"] != false))
}

pub fn save(dir: &Path, key: &str, on: bool) {
    crate::update_notice::remember_in(dir, "usage", key, json!(on));
    if !on {
        report(Seen::App(None));
    }
}

pub fn save_choices(dir: &Path, now: (bool, bool), before: (bool, bool)) {
    if now.0 != before.0 {
        save(dir, "share", now.0);
    }
    if now.1 != before.1 {
        save(dir, "improve", now.1);
    }
}

pub fn start(usage: &mut Usage) {
    if !crate::dialogs::session_only() {
        usage.day = Some(today());
        report(Seen::App(None));
    }
}

pub fn seen(s: &State, seen: Seen) {
    if s.usage.day.is_some() && !crate::dialogs::practice() {
        report(seen);
    }
}

pub fn took(s: &State, what: Timed, ms: u64) {
    let parts = s.engine.as_ref().and_then(|engine| engine.design().board.as_ref()).map_or(0, |(_, board)| board.footprints.len());
    seen(s, Seen::Took { what, ms, parts });
}

pub fn note(s: &mut State, action: Action) {
    let Some(day) = s.usage.day else { return };
    let counter = match action {
        Action::Save | Action::SaveAll | Action::SaveAs | Action::SaveCopy => Some(Counter::Saves),
        Action::RunDrc | Action::RunErc => Some(Counter::Checks),
        _ => None,
    };
    let now = today();
    if (counter.is_some() || now != day) && !crate::dialogs::practice() {
        s.usage.day = Some(now);
        report(Seen::App(counter));
    }
}
