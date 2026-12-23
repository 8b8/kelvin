use kelvin_engine::core::Call;
use kelvin_engine::xray::{Path as Route, PieceKind, Setup};
use serde_json::json;

use super::super::State;
use super::picture::rounded;
use super::supply::CHOSEN;

const WORTH_SHARE: f64 = 0.05;

pub(super) struct Widening {
    pub part: String,
    pub net: String,
    pub ohms: f64,
    pub done: bool,
}

pub(super) fn offered(paths: &[Route], index: usize) -> bool {
    let Some(route) = paths.get(index) else { return false };
    paths.iter().position(|other| other.part == route.part) == Some(index)
        && route.pieces.iter().any(|piece| piece.kind == PieceKind::Track && piece.share >= WORTH_SHARE && !piece.tracks.is_empty())
}

fn chosen_power(setup: &Setup) -> Vec<String> {
    setup
        .supplies
        .iter()
        .filter(|supply| supply.source == CHOSEN)
        .filter_map(|supply| Some(format!("{}={}", supply.pins.first()?, supply.volts)))
        .collect()
}

pub(super) fn said(widening: &Widening, now: &[Route]) -> Option<String> {
    let ohms = now.iter().find(|route| route.part == widening.part && route.net == widening.net)?.ohms;
    Some(format!("The tracks to {} are wider: {} m\u{3a9} on the way, from {}. Undo puts them back.", widening.part, rounded(ohms * 1e3, 0), rounded(widening.ohms * 1e3, 0)))
}

impl State {
    pub(super) fn widen_tracks(&mut self, index: usize) {
        let Some(base) = self.xray.base.as_ref() else { return };
        let Some(route) = base.report.paths.get(index) else { return };
        let call = Call { command: "board.xray_widen".into(), args: json!({ "part": route.part, "power": chosen_power(&base.setup) }) };
        self.xray.widening = Some(Widening { part: route.part.clone(), net: route.net.clone(), ohms: route.ohms, done: false });
        self.xray.widened = None;
        self.engine_send_checked(
            vec![call],
            |s| {
                if let Some(widening) = s.xray.widening.as_mut() {
                    widening.done = true;
                }
            },
            |s, error| {
                s.xray.widening = None;
                s.xray.widened = Some(error);
            },
        );
    }
}
