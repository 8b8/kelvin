use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::sim::simulator::ngspice::Ngspice;

use super::spawn::{self, Child, Pipes};
use super::{Gate, REPLY_LIMIT, Request, Tag, receive, send};

const WATCH: Duration = Duration::from_millis(20);
const LONGEST_CALL: u64 = 300;
const START_AND_REPLY: u64 = 120;
const MEMORY: u64 = 2 << 30;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    started: Instant,
    whole_call: Duration,
    memory: u64,
}

pub fn longest_wait(asked: u64) -> u64 {
    asked.clamp(1, LONGEST_CALL)
}

impl Limits {
    pub fn since(started: Instant, whole_call: Duration, memory: u64) -> Limits {
        Limits { started, whole_call, memory }
    }

    pub fn of(timeout: u64) -> Limits {
        Limits::since(Instant::now(), Duration::from_secs((longest_wait(timeout) + START_AND_REPLY).min(LONGEST_CALL)), MEMORY)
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

struct Running {
    begun: Receiver<Child>,
    child: Option<Child>,
}

impl Running {
    fn child(&mut self) -> Option<&Child> {
        if self.child.is_none() {
            self.child = self.begun.try_recv().ok();
        }
        self.child.as_ref()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(child) = self.child() {
            child.stop();
        }
        if let Some(child) = self.child.take()
            && let Err(error) = std::thread::Builder::new().name("kelvin-sim-end".into()).spawn(move || drop(child))
        {
            eprintln!("kelvin: the simulation worker was ended without its own thread: {error}");
        }
    }
}

fn text(body: &[u8]) -> String {
    String::from_utf8_lossy(body).into_owned()
}

fn exchange(pipes: Pipes, request: &[u8], gate: &mut Gate) -> Result<Value, Stop> {
    let Pipes { mut to, mut from } = pipes;
    let ended = |error: io::Error| match error.kind() {
        io::ErrorKind::InvalidData => broken("it sent an answer that Kelvin does not accept"),
        _ => broken("it ended without an answer"),
    };
    match receive(&mut from, REPLY_LIMIT).map_err(ended)? {
        (Tag::Ready, version) if version == env!("CARGO_PKG_VERSION").as_bytes() => {}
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
        let (done, answer) = channel();
        let (born, begun) = channel::<Child>();
        let (program, variables) = (self.program.clone(), variables.to_vec());
        std::thread::Builder::new()
            .name("kelvin-sim-worker".into())
            .spawn(move || {
                let result = spawn::start(&program, library.library(), &variables, limits.memory).map_err(broken).and_then(|(child, pipes)| match born.send(child) {
                    Ok(()) => exchange(pipes, &body, &mut gate),
                    Err(_) => Err(Stop::Cancelled),
                });
                drop(done.send((result, gate.note())));
            })
            .map_err(broken)?;
        let mut running = Running { begun, child: None };
        let (result, note) = loop {
            match answer.recv_timeout(WATCH) {
                Ok(answered) => break answered,
                Err(RecvTimeoutError::Disconnected) => return Err(broken("its answer could not be read")),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if cancelled() {
                return Err(Stop::Cancelled);
            }
            if running.child().is_some_and(|child| child.over(limits.memory)) {
                return Err(broken(format!("it used more than {} MB of memory", limits.memory >> 20)));
            }
            if limits.started.elapsed() > limits.whole_call {
                return Err(broken(format!("it did not finish within {} s", limits.whole_call.as_secs())));
            }
        };
        let result = match (result, running.child()) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::{Read, Write};

    #[cfg(unix)]
    type Owned = std::os::fd::OwnedFd;
    #[cfg(windows)]
    type Owned = std::os::windows::io::OwnedHandle;

    fn frames(of: &[(Tag, &[u8])]) -> Vec<u8> {
        let mut bytes = Vec::new();
        of.iter().for_each(|(tag, body)| send(&mut bytes, *tag, body).unwrap());
        bytes
    }

    fn told(worker_says: Vec<u8>, gate: &mut Gate) -> (Result<Value, Stop>, Vec<Tag>) {
        let ((from, mut worker_to), (mut worker_from, to)) = (io::pipe().unwrap(), io::pipe().unwrap());
        let saying = std::thread::spawn(move || drop(worker_to.write_all(&worker_says)));
        let heard = std::thread::spawn(move || {
            let mut all = Vec::new();
            worker_from.read_to_end(&mut all).unwrap();
            let mut left = all.as_slice();
            std::iter::from_fn(|| receive(&mut left, REPLY_LIMIT).ok()).map(|(tag, _)| tag).collect()
        });
        let pipes = Pipes { to: File::from(Owned::from(to)), from: File::from(Owned::from(from)) };
        let result = exchange(pipes, b"the request", gate);
        saying.join().unwrap();
        (result, heard.join().unwrap())
    }

    #[test]
    fn contract_a_worker_that_breaks_the_protocol_gets_no_file_and_gives_no_answer() {
        let folder = std::env::temp_dir().join(format!("kelvin-hostile-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("own.lib"), "own").unwrap();
        let own = folder.join("own.lib").display().to_string();
        let ready = || frames(&[(Tag::Ready, env!("CARGO_PKG_VERSION").as_bytes())]);
        let after = |more: &[u8]| [ready().as_slice(), more].concat();
        let too_long = |length: u32| [&[Tag::Done as u8][..], &length.to_le_bytes(), b"{}"].concat();
        let deep = "[".repeat(100_000);
        for (what, says, asked_for) in [
            ("nothing", Vec::new(), vec![]),
            ("an unknown tag", vec![99, 0, 0, 0, 0], vec![]),
            ("a question before the lock", frames(&[(Tag::Ask, own.as_bytes())]), vec![]),
            ("an answer before the lock", frames(&[(Tag::Done, b"{}")]), vec![]),
            ("another version", frames(&[(Tag::Ready, b"0.0.0"), (Tag::Done, b"{}")]), vec![]),
            ("the longest length", after(&too_long(u32::MAX)), vec![Tag::Request]),
            ("a length over the limit", after(&too_long(REPLY_LIMIT as u32 + 1)), vec![Tag::Request]),
            ("half a frame", after(&too_long(1000)), vec![Tag::Request]),
            ("half a head", after(&[Tag::Done as u8, 1]), vec![Tag::Request]),
            ("two locks", after(&ready()), vec![Tag::Request]),
            ("a frame of the editor", after(&frames(&[(Tag::Bytes, b"x"), (Tag::Done, b"{}")])), vec![Tag::Request]),
            ("an answer that is not JSON", after(&frames(&[(Tag::Done, b"\xff{")])), vec![Tag::Request]),
            ("a deep answer", after(&frames(&[(Tag::Done, deep.as_bytes())])), vec![Tag::Request]),
            ("a deep failure", after(&frames(&[(Tag::Failed, deep.as_bytes())])), vec![Tag::Request]),
        ] {
            let (said, heard) = told(says, &mut Gate::new(std::slice::from_ref(&folder), &[]));
            assert!(matches!(said, Err(Stop::Broken(_))), "{what}: {said:?}");
            assert_eq!(heard, asked_for, "{what}");
        }

        let long = "x".repeat(5000);
        let system = if cfg!(windows) { "C:\\Windows\\win.ini" } else { "/etc/hosts" };
        let asked = [system.as_bytes(), b"\xff\xfe", b"own.lib\0", long.as_bytes(), b"", own.as_bytes()].map(|name| (Tag::Ask, name));
        let (said, heard) = told(after(&[frames(&asked), frames(&[(Tag::Done, b"7")])].concat()), &mut Gate::new(std::slice::from_ref(&folder), &[]));
        assert_eq!(said, Ok(Value::from(7)));
        assert_eq!(heard, [Tag::Request, Tag::Nothing, Tag::Nothing, Tag::Nothing, Tag::Nothing, Tag::Nothing, Tag::Bytes]);
    }
}
