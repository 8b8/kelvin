use std::collections::{BTreeMap, BTreeSet};

use kelvin_engine::pcb::board::Board;
use kelvin_engine::pcb::footprint::Footprint;
use kelvin_engine::xray::{Load, PinRef, Setup, Supply, guess_setup};

pub(super) const CHOSEN: &str = "chosen in X-ray";
const GUESSED_AMPS: f64 = 0.01;
const SMALL_CONNECTOR: usize = 4;
const MOST_CANDIDATES: usize = 12;

#[derive(Clone)]
pub(super) struct Candidate {
    pub part: String,
    pub pins: Vec<PinRef>,
    pub net: String,
    pub volts: Option<f64>,
    pub at: [i32; 2],
    pub likely: bool,
}

fn short(net: &str) -> String {
    net.rsplit('/').next().unwrap_or(net).to_ascii_uppercase()
}

fn ground_or_nothing(net: &str) -> bool {
    let name = short(net);
    name.is_empty() || name.contains("GND") || name == "VSS" || name == "0V" || net.starts_with("unconnected-")
}

pub(super) fn volts_named(net: &str) -> Option<f64> {
    let name = short(net);
    let text = name.trim_start_matches(['+', '-']);
    let digits = |from: &str| from.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect::<String>();
    let whole = digits(text);
    if let Some(rest) = text[whole.len()..].strip_prefix('V')
        && !whole.is_empty()
    {
        let tail = digits(rest);
        let joined = if tail.is_empty() { whole } else { format!("{whole}.{tail}") };
        return joined.parse().ok().filter(|&volts| volts > 0.0 && volts <= 60.0);
    }
    name.contains("VBUS").then_some(5.0)
}

fn looks_like_power(net: &str) -> bool {
    let name = short(net);
    volts_named(net).is_some() || name.starts_with('+') || ["VCC", "VDD", "VIN", "VBUS", "VBAT", "PWR", "POWER"].iter().any(|word| name.contains(word))
}

fn letters(footprint: &Footprint) -> String {
    footprint.reference().chars().take_while(char::is_ascii_alphabetic).collect()
}

pub(super) fn names_a_connector(reference: &str) -> bool {
    matches!(reference.trim_end_matches(|c: char| c.is_ascii_digit()), "J" | "P" | "CN" | "USB" | "X" | "BT" | "CON")
}

fn connector(footprint: &Footprint) -> bool {
    names_a_connector(footprint.reference())
}

fn pads_by_net<'a>(board: &'a Board, footprint: &'a Footprint) -> BTreeMap<&'a str, Vec<(&'a str, [i32; 2])>> {
    let mut found: BTreeMap<&str, Vec<(&str, [i32; 2])>> = BTreeMap::new();
    for pad in footprint.pads.iter().filter(|pad| !pad.number.is_empty()) {
        let Some(net) = usize::try_from(pad.net).ok().and_then(|code| board.nets.get(code)).filter(|net| !ground_or_nothing(net)) else { continue };
        found.entry(net).or_default().push((&pad.number, [pad.pos.x, pad.pos.y]));
    }
    found
}

pub(super) fn candidate(board: &Board, footprint: &Footprint, net: &str) -> Option<Candidate> {
    let pads = pads_by_net(board, footprint).remove(net)?;
    let at = pads.first()?.1;
    let part = footprint.reference().to_string();
    let numbers: BTreeSet<&str> = pads.iter().map(|(number, _)| *number).collect();
    let pins = numbers.into_iter().map(|number| PinRef::new(&part, number)).collect();
    let likely = looks_like_power(net) || footprint.pads.len() <= SMALL_CONNECTOR;
    Some(Candidate { part, pins, net: net.to_string(), volts: volts_named(net), at, likely })
}

pub(super) fn candidates(board: &Board) -> Vec<Candidate> {
    let mut found: Vec<(bool, bool, usize, Candidate)> = board
        .footprints
        .iter()
        .filter(|footprint| connector(footprint))
        .flat_map(|footprint| {
            pads_by_net(board, footprint).keys().filter_map(|net| candidate(board, footprint, net)).map(|found| (looks_like_power(&found.net), found.likely, footprint.pads.len(), found)).collect::<Vec<_>>()
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)).then_with(|| a.3.part.cmp(&b.3.part)).then_with(|| a.3.net.cmp(&b.3.net)));
    found.into_iter().map(|(_, _, _, candidate)| candidate).take(MOST_CANDIDATES).collect()
}

fn chosen_nets(board: &Board, setup: &Setup) -> BTreeSet<String> {
    setup
        .supplies
        .iter()
        .filter(|supply| supply.source == CHOSEN)
        .filter_map(|supply| supply.pins.first())
        .filter_map(|pin| {
            let footprint = board.footprints.iter().find(|footprint| footprint.reference() == pin.reference)?;
            let pad = footprint.pads.iter().find(|pad| pad.number == pin.pad)?;
            board.nets.get(usize::try_from(pad.net).ok()?).cloned()
        })
        .collect()
}

pub(super) fn add_loads(board: &Board, setup: &mut Setup) {
    let nets = chosen_nets(board, setup);
    for footprint in &board.footprints {
        if connector(footprint) || matches!(letters(footprint).as_str(), "R" | "C" | "L" | "FB" | "F" | "TP" | "H") {
            continue;
        }
        let part = footprint.reference();
        for (net, pads) in pads_by_net(board, footprint).into_iter().filter(|(net, _)| nets.contains(*net)) {
            let pins: BTreeSet<PinRef> = pads.iter().map(|(number, _)| PinRef::new(part, number)).collect();
            if setup.loads.iter().any(|load| pins.contains(&load.pin)) {
                continue;
            }
            let amps = GUESSED_AMPS / pins.len() as f64;
            let reason = format!("no current is stated on {net}");
            setup.loads.extend(pins.into_iter().map(|pin| Load { pin, amps, guessed: Some(reason.clone()), source: String::new() }));
        }
    }
}

pub(super) fn without_added_loads(board: &Board, setup: &Setup) -> Setup {
    let guess = guess_setup(board);
    let mut out = setup.clone();
    out.loads.retain(|load| load.guessed.is_none() || guess.loads.iter().any(|known| known.pin == load.pin));
    out
}

pub(super) fn with_supply(setup: &mut Setup, candidate: &Candidate, volts: f64) {
    setup.supplies.retain(|supply| !supply.pins.iter().any(|pin| candidate.pins.contains(pin)));
    setup.supplies.push(Supply { pins: candidate.pins.clone(), volts, return_pins: Vec::new(), sense: None, guessed: None, source: CHOSEN.to_string() });
}
