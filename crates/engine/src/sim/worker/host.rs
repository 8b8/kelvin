use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, TryRecvError, channel};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::sim::simulator::ngspice::Ngspice;

use super::spawn::{self, Child, Pipes};
use super::{Gate, REPLY_LIMIT, Request, Tag, receive, send};

const WATCH: Duration = Duration::from_millis(20);
const START_LIMIT: Duration = Duration::from_secs(120);
const LONGEST_RUN: u64 = 300;
const GRACE: Duration = Duration::from_secs(15);
const MEMORY: u64 = 2 << 30;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub wall: Duration,
    pub memory: u64,
}

pub fn longest_wait(asked: Option<u64>) -> u64 {
    asked.unwrap_or(LONGEST_RUN).clamp(1, LONGEST_RUN)
}

impl Limits {
    pub fn of(timeout: u64) -> Limits {
        Limits { wall: Duration::from_secs(longest_wait(Some(timeout))) + GRACE, memory: MEMORY }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    Cancelled,
    Failed(Value),
    Broken(String),
}

#[derive(Debug, Clone)]
pub struct Worker {
    pub program: PathBuf,
}

fn beside(program: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "kelvin.exe" } else { "kelvin" };
    program.ancestors().skip(1).take(2).map(|folder| folder.join(name)).find(|path| path.is_file())
}

fn broken(what: impl std::fmt::Display) -> Stop {
    Stop::Broken(format!("The simulation worker stopped: {what}"))
}

struct Ending(Option<Child>);

impl Drop for Ending {
    fn drop(&mut self) {
        if let Some(child) = self.0.take()
            && let Err(error) = std::thread::Builder::new().name("kelvin-sim-end".into()).spawn(move || drop(child))
        {
            eprintln!("kelvin: the simulation worker was ended without its own thread: {error}");
        }
    }
}

fn text(body: &[u8]) -> String {
    String::from_utf8_lossy(body).into_owned()
}

fn exchange(pipes: Pipes, request: &[u8], gate: &mut Gate, ready: impl FnOnce()) -> Result<Value, Stop> {
    let Pipes { mut to, mut from } = pipes;
    let ended = |error: io::Error| match error.kind() {
        io::ErrorKind::InvalidData => broken("it sent an answer that Kelvin does not accept"),
        _ => broken("it ended without an answer"),
    };
    match receive(&mut from, REPLY_LIMIT).map_err(ended)? {
        (Tag::Ready, version) if version == env!("CARGO_PKG_VERSION").as_bytes() => ready(),
        (Tag::Ready, version) => return Err(broken(format!("it is of version {}; restart Kelvin", text(&version)))),
        (Tag::Broken, why) => return Err(Stop::Broken(text(&why))),
        _ => return Err(broken("it did not lock itself")),
    }
    send(&mut to, Tag::Request, request).map_err(ended)?;
    loop {
        let (tag, body) = receive(&mut from, REPLY_LIMIT).map_err(ended)?;
        match tag {
            Tag::Ask => match gate.answer(&body) {
                Some(bytes) => send(&mut to, Tag::Bytes, &bytes).map_err(ended)?,
                None => send(&mut to, Tag::Nothing, &[]).map_err(ended)?,
            },
            Tag::Done => return serde_json::from_slice(&body).map_err(broken),
            Tag::Failed => return Err(Stop::Failed(serde_json::from_slice(&body).map_err(broken)?)),
            Tag::Broken => return Err(Stop::Broken(text(&body))),
            _ => return Err(broken("it sent an answer that Kelvin does not accept")),
        }
    }
}

impl Worker {
    pub fn installed() -> Result<Worker, String> {
        let here = std::env::current_exe().map_err(|error| error.to_string())?;
        beside(&here).map(|program| Worker { program }).ok_or_else(|| format!("The program kelvin is not beside {}, so an agent cannot run a simulation. Install Kelvin again.", here.display()))
    }

    pub fn run(&self, request: &Request, project: &Path, limits: Limits, cancelled: &dyn Fn() -> bool) -> Result<Value, Stop> {
        let (gate, variables) = Gate::of_project(project);
        self.run_with(request, gate, &variables, limits, cancelled)
    }

    pub fn run_with(&self, request: &Request, mut gate: Gate, variables: &[(String, String)], limits: Limits, cancelled: &dyn Fn() -> bool) -> Result<Value, Stop> {
        let body = serde_json::to_vec(request).map_err(broken)?;
        let library = Ngspice::locate_with(None).map_err(|error| Stop::Broken(error.0))?;
        let started = Instant::now();
        let (done, answer) = channel();
        let (locked, ready) = channel::<()>();
        let (born, begun) = channel::<Child>();
        let (program, variables) = (self.program.clone(), variables.to_vec());
        std::thread::Builder::new()
            .name("kelvin-sim-worker".into())
            .spawn(move || {
                let result = spawn::start(&program, library.library(), &variables, limits.memory).map_err(broken).and_then(|(child, pipes)| match born.send(child) {
                    Ok(()) => exchange(pipes, &body, &mut gate, || drop(locked)),
                    Err(_) => Err(Stop::Cancelled),
                });
                drop(done.send((result, gate.note())));
            })
            .map_err(broken)?;
        let mut running_since = None;
        let mut child = Ending(None);
        let (result, note) = loop {
            child.0 = child.0.take().or_else(|| begun.try_recv().ok());
            match answer.recv_timeout(WATCH) {
                Ok(answered) => break answered,
                Err(RecvTimeoutError::Disconnected) => return Err(broken("its answer could not be read")),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if running_since.is_none() && ready.try_recv() == Err(TryRecvError::Disconnected) {
                running_since = Some(Instant::now());
            }
            if cancelled() {
                return Err(Stop::Cancelled);
            }
            if child.0.as_ref().is_some_and(|child| child.over(limits.memory)) {
                return Err(broken(format!("it used more than {} MB of memory", limits.memory >> 20)));
            }
            let (since, most) = running_since.map_or((started, START_LIMIT), |since| (since, limits.wall));
            if since.elapsed() > most {
                return Err(broken(format!("it did not finish within {} s", most.as_secs())));
            }
        };
        child.0 = child.0.take().or_else(|| begun.try_recv().ok());
        let result = match (result, &child.0) {
            (Err(Stop::Broken(why)), Some(child)) => {
                child.kill();
                Err(if child.hit_memory(limits.memory) { broken(format!("it used more than {} MB of memory", limits.memory >> 20)) } else { Stop::Broken(why) })
            }
            (other, _) => other,
        };
        match result {
            Err(Stop::Failed(Value::Object(mut fields))) => {
                for key in ["refused", "cause"] {
                    if let Some(Value::String(said)) = fields.get_mut(key) {
                        said.push_str(&note);
                    }
                }
                Err(Stop::Failed(Value::Object(fields)))
            }
            other => other,
        }
    }
}
