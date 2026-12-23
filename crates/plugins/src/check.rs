use kelvin_engine::core::Engine;
use kelvin_engine::datasheet_check::{self as check, CheckError, Listed, Report, sheets};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::Failure;
use crate::host::parse;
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
pub(crate) struct Unchecked {
    items: Vec<check::Unchecked>,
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

fn report(engine: &Engine, permissions: &Permissions, args: Report) -> Result<Value, Failure> {
    permissions.require_any_read("kelvin.check.report")?;
    check::report(engine, args).map(|done| json!(done)).map_err(|error| failed("kelvin.check.report", error))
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

fn datasheets(engine: &Engine, permissions: &Permissions, args: Sheets) -> Result<Value, Failure> {
    const OP: &str = "kelvin.check.datasheets";
    permissions.require(Permission::FilesRead, OP)?;
    let project = engine.design().dir.clone();
    if let Some(urls) = args.urls {
        if permissions.level().is_none() {
            permissions.require(Permission::Network, OP)?;
        }
        if urls.len() > 8 {
            return Err(Failure::new("bad arguments", OP, "more than 8 addresses", "ask for the datasheets of one or a few chips at a time"));
        }
        return sheets::fetch(&project, &urls).map(|done| json!({ "downloaded": done })).map_err(|error| failed(OP, error));
    }
    let stored: Vec<Value> = sheets::stored(&project).into_iter().map(|sheet| json!({ "file": format!(".kelvin/datasheets/{}", sheet.file), "url": sheet.url })).collect();
    Ok(json!({ "downloads_allowed": sheets::downloads_allowed(&project), "stored": stored }))
}

pub(crate) fn call(op: &str, engine: &Engine, permissions: &Permissions, args: Value) -> Option<Result<Value, Failure>> {
    Some(match op {
        "check_design" => parse(op, args).and_then(|args| design(engine, permissions, args)),
        "check_report" => parse(op, args).and_then(|args| report(engine, permissions, args)),
        "check_findings" => parse(op, args).and_then(|args| findings(engine, permissions, args)),
        "check_unchecked" => parse(op, args).and_then(|args| unchecked(engine, permissions, args)),
        "check_datasheets" => parse(op, args).and_then(|args| datasheets(engine, permissions, args)),
        _ => return None,
    })
}
