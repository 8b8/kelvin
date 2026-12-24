use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use kelvin_engine::project::backup::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::input::{Prepared, read};

const GRACE: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Router {
    Kelvin,
}

impl Router {
    pub(super) fn named(name: &str) -> Option<Router> {
        (name == "kelvin").then_some(Router::Kelvin)
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Router::Kelvin => "kelvin",
        }
    }
}

#[derive(Serialize, Default, Clone)]
pub(super) struct Cost {
    pub(super) wall_s: f64,
    pub(super) cpu_s: f64,
    pub(super) peak_mb: f64,
    pub(super) hit_limit: bool,
}

pub(super) struct Routed {
    pub(super) board: Result<PathBuf, String>,
    pub(super) cost: Cost,
    pub(super) said: Value,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Program {
    pub(super) file: PathBuf,
    pub(super) args: Vec<String>,
    pub(super) limit_s: Option<u64>,
}

impl Program {
    pub(super) fn sha256(&self) -> Result<String, String> {
        std::fs::read(&self.file).map(|bytes| sha256_hex(&bytes)).map_err(|e| format!("read {}: {e}", self.file.display()))
    }
}

struct Ended {
    code: Option<i32>,
    cost: Cost,
}

#[cfg(unix)]
fn run_measured(command: &mut Command, kill_after: Option<Duration>) -> Result<Ended, String> {
    let started = Instant::now();
    #[expect(clippy::zombie_processes, reason = "wait4 below reaps the child and reads its usage")]
    let child = command.spawn().map_err(|e| format!("start {command:?}: {e}"))?;
    let pid = i32::try_from(child.id()).map_err(|e| e.to_string())?;
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    let (mut status, mut killed) = (0, false);
    loop {
        match unsafe { libc::wait4(pid, &mut status, libc::WNOHANG, &mut usage) } {
            0 => std::thread::sleep(Duration::from_millis(20)),
            ended if ended == pid => break,
            _ => return Err(format!("wait for the router: {}", std::io::Error::last_os_error())),
        }
        if !killed && kill_after.is_some_and(|limit| started.elapsed() > limit) {
            unsafe { libc::kill(pid, libc::SIGKILL) };
            killed = true;
        }
    }
    let seconds = |time: libc::timeval| time.tv_sec as f64 + time.tv_usec as f64 / 1e6;
    let kilobytes = if cfg!(target_os = "macos") { usage.ru_maxrss as f64 / 1024.0 } else { usage.ru_maxrss as f64 };
    let code = libc::WIFEXITED(status).then(|| libc::WEXITSTATUS(status));
    Ok(Ended { code, cost: Cost { wall_s: started.elapsed().as_secs_f64(), cpu_s: seconds(usage.ru_utime) + seconds(usage.ru_stime), peak_mb: kilobytes / 1024.0, hit_limit: killed } })
}

#[cfg(not(unix))]
fn run_measured(_: &mut Command, _: Option<Duration>) -> Result<Ended, String> {
    Err("the arena runs on Linux".to_string())
}

fn kelvin(program: &Program, prepared: &Prepared, dir: &Path) -> Result<Routed, String> {
    let board = prepared.copy_input(dir, "board")?;
    let (result, said, log) = (dir.join("routed.kicad_pcb"), dir.join("said.json"), dir.join("log.txt"));
    let create = |file: &Path| File::create(file).map_err(|e| format!("create {}: {e}", file.display()));
    let mut command = Command::new(&program.file);
    command.args(["pcb", "autoroute"]).arg(&board).arg("-o").arg(&result).args(["--json", "--force"]);
    if let Some(limit) = program.limit_s {
        command.arg("--max-seconds").arg(limit.to_string());
    }
    command.args(&program.args).stdin(Stdio::null()).stdout(create(&said)?).stderr(create(&log)?);
    let mut ended = run_measured(&mut command, program.limit_s.map(|limit| Duration::from_secs(limit + limit / 2) + GRACE))?;
    let said: Value = serde_json::from_str(&read(&said)?).unwrap_or(Value::Null);
    ended.cost.hit_limit |= said["stopped"] == "time_limit";
    let board = if result.is_file() && !said.is_null() {
        Ok(result)
    } else {
        let log = read(&log).unwrap_or_default();
        let last = log.lines().rev().find(|line| !line.trim().is_empty()).unwrap_or("no message");
        Err(format!("the router gave no board (exit code {:?}): {last}", ended.code))
    };
    Ok(Routed { board, cost: ended.cost, said })
}

pub(super) fn route(router: Router, program: &Program, prepared: &Prepared, dir: &Path) -> Result<Routed, String> {
    match router {
        Router::Kelvin => kelvin(program, prepared, dir),
    }
}
