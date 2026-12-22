use std::sync::Arc;

use kelvin_engine::pcb::board::Board;
use kelvin_engine::pcb::layer::PcbLayerId;
use kelvin_engine::xray::{DcResult, Path as Route, Report, Setup, Stop, ThermalOptions, Xray, XrayError, from_file, guess_setup};

use super::supply;
use super::picture::{Picture, board_picture, chip_picture, heat_picture};

const TEST_AMPS: f64 = 0.1;

pub(super) struct Base {
    pub xray: Arc<Xray>,
    pub setup: Setup,
    pub report: Report,
    pub volts: Option<Arc<Picture>>,
    pub heat: Option<Arc<Picture>>,
    pub first: Option<Arc<Picture>>,
    pub order: Vec<usize>,
    pub by_design: usize,
    pub rejected: Option<String>,
}

pub(super) enum Failure {
    NoSupply,
    Other(String),
}

impl Failure {
    fn from(error: XrayError) -> Failure {
        match error {
            XrayError::NoSupply => Failure::NoSupply,
            other => Failure::Other(other.to_string()),
        }
    }
}

pub(super) fn measured(setup: &Setup) -> bool {
    !setup.loads.is_empty() && setup.loads.iter().all(|load| load.guessed.is_none()) && setup.links.iter().all(|link| link.guessed.is_none())
}

const FILTER_OHMS: f64 = 1.0;

pub(super) fn through_a_resistor_on_purpose(route: &Route) -> bool {
    route.through.first().is_some_and(|part| {
        !part.guessed && part.part.trim_end_matches(|c: char| c.is_ascii_digit()) == "R" && part.ohms >= FILTER_OHMS && part.ohms > route.ohms * 0.5
    })
}

fn drop_of(report: &Report, route: &Route) -> f64 {
    report.pins.iter().filter(|pin| route.pins.contains(&pin.pin)).filter_map(|pin| pin.drop).map(f64::abs).fold(0.0, f64::max)
}

pub(super) fn ranked(report: &Report) -> (Vec<usize>, usize) {
    let mut order: Vec<usize> = (0..report.paths.len()).collect();
    if report.measured {
        order.sort_by(|&a, &b| drop_of(report, &report.paths[b]).total_cmp(&drop_of(report, &report.paths[a])));
        return (order, 0);
    }
    order.sort_by_key(|&at| through_a_resistor_on_purpose(&report.paths[at]));
    let by_design = report.paths.iter().filter(|route| through_a_resistor_on_purpose(route)).count();
    (order, by_design)
}

pub(super) fn base(board: &Board, stored: Option<&str>, stop: &Stop) -> Result<Base, Failure> {
    let (setup, rejected) = match stored.map(|text| from_file(text, board)) {
        Some(Ok(setup)) => (setup, None),
        Some(Err(reason)) => (guess_setup(board), Some(reason)),
        None => (guess_setup(board), None),
    };
    let mut setup = setup;
    supply::add_loads(board, &mut setup);
    let known = measured(&setup);
    let options = ThermalOptions::default();
    let xray = Arc::new(Xray::build(board, &setup, stop).map_err(Failure::from)?);
    let report = xray.report(known.then_some(&options)).map_err(Failure::from)?;
    let volts = known.then(|| Arc::new(board_picture(&report.dc, &setup)));
    let layer_of = |name: &str| report.dc.layers.iter().find(|field| field.layer == name).map_or(PcbLayerId(0), |field| field.layer_id);
    let heat = report.thermal.as_ref().map(|thermal| Arc::new(heat_picture(thermal, layer_of)));
    let (order, by_design) = ranked(&report);
    let first = order.first().map(|&at| &report.paths[at]).filter(|_| !known).map(|path| chip(&xray, path)).transpose()?;
    Ok(Base { xray, setup, report, volts, heat, first, order, by_design, rejected })
}

pub(super) fn chip(xray: &Xray, path: &Route) -> Result<Arc<Picture>, Failure> {
    let layers = xray.field(path, TEST_AMPS).map_err(Failure::from)?;
    let picture = chip_picture(&DcResult { layers, ..DcResult::default() });
    if picture.patches.is_empty() {
        return Err(Failure::Other(format!("No current can reach {} on {}: nothing joins it to a supply.", path.part, path.net)));
    }
    Ok(Arc::new(picture))
}
