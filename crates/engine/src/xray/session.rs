use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::pcb::board::Board;

use super::XrayError;
use super::network::{DcResult, Factored, LayerField, Network};
use super::report::{Path, Report, chips, one_amp_into, paths_from, report_on};
use super::setup::{Load, Setup};
use super::thermal::{ThermalOptions, ThermalResult, heat_on};

const CARRYING: f64 = 1e-6;

#[derive(Debug, Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub(super) fn check(&self) -> Result<(), XrayError> {
        if self.0.load(Ordering::Relaxed) { Err(XrayError::Stopped) } else { Ok(()) }
    }
}

pub struct Xray {
    board: Board,
    pub(super) network: Network,
    pub(super) factored: Factored,
    pub(super) factor_seconds: f64,
    stop: Stop,
}

impl Xray {
    pub fn build(board: &Board, setup: &Setup, stop: &Stop) -> Result<Xray, XrayError> {
        let network = Network::build(board, setup, stop)?;
        let started = Instant::now();
        let celsius = setup.copper.temperature_c;
        let factored = network.factor(&|_, _, _| celsius, stop)?;
        Ok(Xray { board: board.clone(), network, factored, factor_seconds: started.elapsed().as_secs_f64(), stop: stop.clone() })
    }

    pub fn setup(&self) -> &Setup {
        &self.network.setup
    }

    pub fn set_loads(&mut self, loads: Vec<Load>) -> Result<(), XrayError> {
        self.network.set_loads(loads)
    }

    pub fn solve(&self) -> Result<DcResult, XrayError> {
        let celsius = self.network.setup.copper.temperature_c;
        self.network.result(&self.factored, &|_, _, _| celsius)
    }

    pub fn paths(&self) -> Vec<Path> {
        let celsius = self.network.setup.copper.temperature_c;
        let found = chips(&self.network, &self.network.setup);
        let injections: Vec<Vec<(usize, f64)>> = found.iter().map(one_amp_into).collect();
        paths_from(&found, &self.network.probe(&self.factored, &|_, _, _| celsius, &injections), &self.network.setup)
    }

    pub fn field(&self, path: &Path, amps: f64) -> Result<Vec<LayerField>, XrayError> {
        let each = amps / path.pins.len().max(1) as f64;
        let mut one = self.network.setup.clone();
        one.loads = path.pins.iter().map(|pin| Load { pin: pin.clone(), amps: each, guessed: None, source: String::new() }).collect();
        let celsius = one.copper.temperature_c;
        let injections = one
            .loads
            .iter()
            .map(|load| self.network.terminal_of(&load.pin).map(|terminal| (terminal, load.amps)).ok_or_else(|| XrayError::NewPin(load.pin.clone())))
            .collect::<Result<Vec<_>, _>>()?;
        let layers = self.network.field(&self.factored, &|_, _, _| celsius, &injections);
        let most = layers.iter().flat_map(|field| field.amps_per_mm2.iter().copied()).fold(0.0, f64::max);
        Ok(layers.into_iter().filter(|field| field.amps_per_mm2.iter().any(|&density| density > most * CARRYING)).collect())
    }

    pub fn heat(&self, options: &ThermalOptions) -> Result<ThermalResult, XrayError> {
        heat_on(&self.network, &self.board, options, &self.stop)
    }

    pub fn report(&self, heat: Option<&ThermalOptions>) -> Result<Report, XrayError> {
        report_on(self, heat)
    }
}

pub fn analyze(board: &Board, setup: &Setup, heat: Option<&ThermalOptions>) -> Result<Report, XrayError> {
    Xray::build(board, setup, &Stop::default())?.report(heat)
}
