use kelvin_engine::core::{Args, CommandError, Engine, find_query};
use kelvin_engine::sch::eeschema_helpers::LoadedSchematic;
use kelvin_engine::sim::simulator::queries::{WORKER_QUERIES, worker_query};
use kelvin_engine::sim::worker::{self, Limits, Request, Stop, Worker, longest_wait};
use serde_json::{Map, Value, json};

use crate::error::Failure;
use crate::host::Host;
use crate::sim::{self, SimRun, TARGET};

pub use kelvin_engine::sim::worker::ARGUMENT as SIM_WORKER;

pub(crate) const OWN_SIMULATOR: &str = "an attached agent runs only the simulator that Kelvin found";

pub fn sim_worker(words: &[String]) -> i32 {
    worker::serve(words, answer)
}

fn answer(loaded: &LoadedSchematic, name: &str, args: &Value) -> Result<Value, Value> {
    if name == TARGET {
        let args: SimRun = serde_json::from_value(args.clone()).map_err(|error| json!(sim::failure(error.to_string())))?;
        return sim::run_on(|| Ok(loaded), args, || false).map_err(|failure| json!(failure));
    }
    worker_query(loaded, name, args).map_err(|error| match error {
        CommandError::Argument { name, reason } => json!({ "argument": name, "reason": reason }),
        other => json!({ "refused": other.to_string() }),
    })
}

pub fn runs_apart(name: &str) -> bool {
    WORKER_QUERIES.contains(&name)
}

fn timed(args: &mut Value, asked: u64) -> Limits {
    let timeout = longest_wait(asked);
    if let Some(args) = args.as_object_mut() {
        args.insert("timeout".to_owned(), json!(timeout));
    }
    Limits::of(timeout)
}

fn started(engine: &Engine, name: &str, args: Value, limits: Limits, stop: &dyn Fn() -> bool) -> Result<Value, Stop> {
    let request = Request::of(engine, name, args).map_err(|error| Stop::Broken(error.to_string()))?;
    Worker::installed().map_err(Stop::Broken)?.run(&request, &engine.design().dir, limits, stop)
}

fn asked_timeout(name: &str, args: &Value) -> Result<u64, CommandError> {
    let def = find_query(name).ok_or_else(|| CommandError::UnknownCommand(name.to_owned()))?;
    Ok(Args::parse(def.args, args)?.int("timeout").max(1).unsigned_abs())
}

pub fn query(engine: &Engine, name: &str, args: &Value, stop: &dyn Fn() -> bool) -> Result<Value, CommandError> {
    if !runs_apart(name) {
        return Err(CommandError::UnknownCommand(name.to_owned()));
    }
    let mut args = if args.is_null() { json!({}) } else { args.clone() };
    if !args["ngspice"].is_null() {
        return Err(CommandError::argument("ngspice", OWN_SIMULATOR.to_owned()));
    }
    let asked = asked_timeout(name, &args)?;
    let limits = timed(&mut args, asked);
    started(engine, name, args, limits, stop).map_err(|stopped| match stopped {
        Stop::Cancelled => CommandError::Refused("the simulation was stopped".to_owned()),
        Stop::Broken(why) => CommandError::Refused(why),
        Stop::Failed(found) => match (found["argument"].as_str(), found["reason"].as_str()) {
            (Some(name), Some(reason)) => CommandError::argument(name, reason.to_owned()),
            _ => CommandError::Refused(found["refused"].as_str().unwrap_or("the simulation failed").to_owned()),
        },
    })
}

impl Host<'_> {
    pub(crate) fn simulate(&self, args: SimRun, given: Value) -> Result<Value, Failure> {
        let (clock, interrupt, job) = (self.state.clock.clone(), self.state.interrupt.clone(), self.engine.run_job());
        let stop = move || job.cancelled() || interrupt.as_ref().is_some_and(|reporter| reporter.is_cancelled()) || clock.must_interrupt();
        if self.state.confined { script(self.engine, args, given, &stop) } else { sim::run(self.engine, args, stop) }
    }
}

fn script(engine: &Engine, args: SimRun, given: Value, stop: &dyn Fn() -> bool) -> Result<Value, Failure> {
    if args.ngspice.is_some() {
        return Err(Failure::new("not allowed for an attached agent", TARGET, OWN_SIMULATOR, "leave ngspice out"));
    }
    let mut given = if given.is_null() { Value::Object(Map::new()) } else { given };
    let limits = timed(&mut given, args.timeout.unwrap_or(sim::DEFAULT_TIMEOUT));
    started(engine, TARGET, given, limits, stop).or_else(|stopped| match stopped {
        Stop::Cancelled => Ok(sim::cancelled(args.command.as_deref(), &["cancelled".to_owned()])),
        Stop::Broken(why) => Err(sim::failure(why)),
        Stop::Failed(found) => {
            let text = |key: &str| found[key].as_str().unwrap_or_default();
            Err(Failure::new(text("error"), text("target"), text("cause"), text("hint")))
        }
    })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_wrong_argument_gets_the_words_of_the_ordinary_query_and_a_timeout_stays_in_its_bounds() {
        let divider = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/sim-divider/sim-divider.kicad_sch");
        let engine = Engine::open(&divider).unwrap();
        for name in WORKER_QUERIES {
            let signal = if name == "sim.trace" { json!("V(/out)") } else { Value::Null };
            for (timeout, taken) in [(None, Some(300)), (Some(Value::Null), Some(300)), (Some(json!(-1)), Some(1)), (Some(json!(0)), Some(1)), (Some(json!(1)), Some(1)), (Some(json!(301)), Some(300)), (Some(json!("soon")), None), (Some(json!(1.5)), None), (Some(json!([1])), None)] {
                let mut args = json!({ "command": ".op" });
                if !signal.is_null() {
                    args["signal"] = signal.clone();
                }
                if let Some(timeout) = &timeout {
                    args["timeout"] = timeout.clone();
                }
                match (taken, asked_timeout(name, &args)) {
                    (Some(taken), found) => assert_eq!(found.map(longest_wait), Ok(taken), "{name} {timeout:?}"),
                    (None, found) => {
                        let ordinary = engine.query(name, &args).unwrap_err();
                        assert!(ordinary.to_string().contains("timeout"), "{ordinary}");
                        assert_eq!(found, Err(ordinary.clone()), "{name} {timeout:?}");
                        assert_eq!(query(&engine, name, &args, &|| false), Err(ordinary), "{name} {timeout:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_malformed_tuner_is_named_before_a_missing_schematic() {
        let engine = Engine::empty();
        for (name, args, argument) in [("sim.run", json!({ "tuners": ["R1"] }), "tuners"), ("sim.signals", json!({ "options": -1 }), "options"), ("sim.trace", json!({ "options": -1, "signal": "V(/out)" }), "options")] {
            let said = engine.query(name, &args).unwrap_err();
            assert!(matches!(&said, CommandError::Argument { name, .. } if name == argument), "{name}: {said:?}");
        }
    }
}
