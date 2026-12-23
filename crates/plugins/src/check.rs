use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use kelvin_engine::core::Engine;
use kelvin_engine::datasheet_check::{self as check, CheckError, Listed, Report, sheets};
use kelvin_engine::parts::datasheet::text::{Page, pages};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::datasheet;
use crate::error::Failure;
use crate::host::{HostState, parse};
use crate::policy::{Permission, Permissions};

const LIST_BYTES: usize = 5_000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Paging {
    #[serde(default)]
    from: Option<usize>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sheets {
    #[serde(default)]
    urls: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Withdrawn {
    id: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Unchecked {
    items: Vec<check::Unchecked>,
}

pub(crate) type Downloaded = Result<Vec<sheets::Fetched>, CheckError>;
pub(crate) type Fetch = fn(&Path, &[String], &AtomicBool) -> Downloaded;

const MOST_ADDRESSES: usize = 8;
const PDF_STACK: usize = 8 << 20;

pub(crate) enum Prepared {
    Fetched(Downloaded),
    Read(PathBuf, Option<Vec<Page>>),
}

pub(crate) struct Aside {
    done: Receiver<Prepared>,
    stop: Arc<AtomicBool>,
}

impl Aside {
    fn start(work: impl FnOnce(&AtomicBool) -> Prepared + Send + 'static) -> Option<Aside> {
        let (sender, done) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let told = stop.clone();
        std::thread::Builder::new().stack_size(PDF_STACK).spawn(move || {
            let _ = sender.send(work(&told));
        }).ok()?;
        Some(Aside { done, stop })
    }

    pub(crate) fn wait(&self, patience: Duration) -> Result<Option<Prepared>, ()> {
        match self.done.recv_timeout(patience) {
            Ok(done) => Ok(Some(done)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(()),
        }
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn download_asked(engine: &Engine, permissions: &Permissions, op: &str, args: &str) -> Option<(PathBuf, Vec<String>)> {
    let urls = serde_json::from_str::<Sheets>(args).ok()?.urls?;
    let may = permissions.require(Permission::FilesRead, op).is_ok() && (permissions.level().is_some() || permissions.require(Permission::Network, op).is_ok());
    let project = engine.design().dir.clone();
    (may && urls.len() <= MOST_ADDRESSES && sheets::downloads_allowed(&project)).then_some((project, urls))
}

fn pdf_asked(engine: &Engine, state: &HostState, op: &str, args: &str) -> Option<PathBuf> {
    let args: Value = serde_json::from_str(args).ok()?;
    let path = match op {
        "check_report" => sheets::locate(&engine.design().dir, args["datasheet"].as_str()?.trim_start_matches(".kelvin/datasheets/"))?,
        "datasheet" | "datasheet_read" => datasheet::resolve(op, args["file"].as_str()?, engine, &state.reach, &state.permissions).ok()?,
        _ => return None,
    };
    (!state.datasheets.contains_key(&path)).then_some(path)
}

pub(crate) fn aside(engine: &Engine, state: &HostState, op: &str, args: &str) -> Option<Aside> {
    if op == "check_datasheets" {
        let (project, urls) = download_asked(engine, &state.permissions, op, args)?;
        let fetch = state.fetch;
        return Aside::start(move |stop| Prepared::Fetched(fetch(&project, &urls, stop)));
    }
    let path = pdf_asked(engine, state, op, args)?;
    Aside::start(move |_| {
        let read = std::fs::read(&path).ok().filter(|bytes| bytes.starts_with(b"%PDF-")).and_then(|bytes| pages(&bytes).ok());
        Prepared::Read(path, read)
    })
}

fn failed(op: &str, error: CheckError) -> Failure {
    let hint = match error {
        CheckError::Unknown(_) => "use the references and pin numbers that kelvin.check.design() lists",
        CheckError::NotAllowed(_) => "ask the user to allow datasheet downloads: the button in Kelvin's Checks panel, or `kelvin check allow PROJECT`",
        _ => "read the message and call again",
    };
    Failure::new("the datasheet check refused this", op, error.to_string(), hint)
}

fn design(engine: &Engine, permissions: &Permissions, args: Paging) -> Result<Value, Failure> {
    permissions.require_any_read("kelvin.check.design")?;
    check::design_page(engine, args.from.unwrap_or(0)).map(|page| json!(page)).map_err(|error| failed("kelvin.check.design", error))
}

fn withdraw(engine: &Engine, permissions: &Permissions, args: Withdrawn) -> Result<Value, Failure> {
    permissions.require_any_read("kelvin.check.withdraw")?;
    check::withdraw(engine, args.id).map(|()| json!({ "withdrawn": args.id })).map_err(|error| failed("kelvin.check.withdraw", error))
}

fn report(engine: &Engine, permissions: &Permissions, read: &HashMap<PathBuf, Vec<Page>>, args: Report) -> Result<Value, Failure> {
    permissions.require_any_read("kelvin.check.report")?;
    check::report_reading(engine, args, read).map(|done| json!(done)).map_err(|error| failed("kelvin.check.report", error))
}

fn row(listed: &Listed) -> Value {
    let finding = &listed.finding;
    let mut row = json!({ "id": listed.id, "parts": finding.parts, "pins": finding.pins, "claim": finding.claim });
    if listed.dismissed {
        row["dismissed"] = json!(finding.reason.clone().unwrap_or_default());
    }
    if listed.out_of_date {
        row["out_of_date"] = json!(true);
    }
    if let Some(why) = &finding.unproven {
        row["not_proven_because"] = json!(why);
    }
    row
}

fn findings(engine: &Engine, permissions: &Permissions, args: Paging) -> Result<Value, Failure> {
    permissions.require_any_read("kelvin.check.findings")?;
    let held = check::findings(engine).map_err(|error| failed("kelvin.check.findings", error))?;
    let from = args.from.unwrap_or(0).min(held.len());
    let mut rows = Vec::new();
    let mut bytes = 0;
    for listed in &held[from..] {
        let row = row(listed);
        bytes += row.to_string().len();
        if !rows.is_empty() && bytes > LIST_BYTES {
            break;
        }
        rows.push(row);
    }
    let end = from + rows.len();
    let mut reply = json!({ "findings": rows, "total": held.len() });
    if let Some(message) = check::incomplete(engine) {
        reply["incomplete"] = json!(message);
    }
    if end < held.len() {
        reply["next_from"] = json!(end);
    }
    Ok(reply)
}

fn unchecked(engine: &Engine, permissions: &Permissions, args: Unchecked) -> Result<Value, Failure> {
    permissions.require_any_read("kelvin.check.unchecked")?;
    check::set_unchecked(engine, args.items).map(|parts| json!({ "parts": parts })).map_err(|error| failed("kelvin.check.unchecked", error))
}

fn datasheets(engine: &Engine, permissions: &Permissions, fetched: Option<Downloaded>, fetch: Fetch, args: Sheets) -> Result<Value, Failure> {
    const OP: &str = "kelvin.check.datasheets";
    permissions.require(Permission::FilesRead, OP)?;
    let project = engine.design().dir.clone();
    if let Some(urls) = args.urls {
        if permissions.level().is_none() {
            permissions.require(Permission::Network, OP)?;
        }
        if urls.len() > MOST_ADDRESSES {
            return Err(Failure::new("bad arguments", OP, "more than 8 addresses", "ask for the datasheets of one or a few chips at a time"));
        }
        return fetched.unwrap_or_else(|| fetch(&project, &urls, &AtomicBool::new(false))).map(|done| json!({ "downloaded": done })).map_err(|error| failed(OP, error));
    }
    let stored: Vec<Value> = sheets::stored(&project).into_iter().map(|sheet| json!({ "file": format!(".kelvin/datasheets/{}", sheet.file), "url": sheet.url })).collect();
    Ok(json!({ "downloads_allowed": sheets::downloads_allowed(&project), "stored": stored }))
}

pub(crate) fn call(op: &str, engine: &Engine, state: &mut HostState, args: Value) -> Option<Result<Value, Failure>> {
    let (fetched, fetch) = (state.fetched.take(), state.fetch);
    let permissions = &state.permissions;
    Some(match op {
        "check_design" => parse(op, args).and_then(|args| design(engine, permissions, args)),
        "check_report" => parse(op, args).and_then(|args| report(engine, permissions, &state.datasheets, args)),
        "check_withdraw" => parse(op, args).and_then(|args| withdraw(engine, permissions, args)),
        "check_findings" => parse(op, args).and_then(|args| findings(engine, permissions, args)),
        "check_unchecked" => parse(op, args).and_then(|args| unchecked(engine, permissions, args)),
        "check_datasheets" => parse(op, args).and_then(|args| datasheets(engine, permissions, fetched, fetch, args)),
        _ => return None,
    })
}
