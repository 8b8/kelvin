use std::path::Path;

use kelvin_engine::core::Engine;
use kelvin_engine::vcs::diff::{DiffError, DocKind, Side, Version, absent_sides, brief_boards, brief_cross, brief_schematics, diff_boards, diff_schematics, json_report, named_design, resolve_pair};
use kelvin_engine::xray::{Power, Schematic, ThermalOptions, analyze, guess_setup_with};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::error::Failure;
use crate::outputs;

const DIFF: &str = "kelvin.diff";
const XRAY: &str = "kelvin.xray";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DiffArgs {
    from: String,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    detail: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct XrayArgs {
    #[serde(default)]
    power: Map<String, Value>,
    #[serde(default)]
    heat: bool,
}

fn source(engine: &Engine, root: &Path, given: &str) -> Result<String, Failure> {
    let refused = |cause: &str| Failure::new("bad version", DIFF, format!("{given:?} {cause}"), "name a file or folder of the project, or a commit, branch or tag: kelvin.diff(\"v1/board.kicad_pcb\", \"v2/board.kicad_pcb\") or kelvin.diff(\"HEAD~1\")");
    if given.is_empty() || given.starts_with('-') {
        return Err(refused("is not a version"));
    }
    match named_design(given, root) {
        None => Ok(given.to_owned()),
        Some(_) => match given.split_once(':').filter(|(revision, file)| revision.len() > 1 && !file.starts_with(['/', '\\'])) {
            Some((_, file)) if crate::policy::inside_project(root, &root.join(file)) => Ok(given.to_owned()),
            None if crate::policy::inside_project(root, &root.join(given)) => crate::outside::in_project(engine, DIFF, given),
            _ => Err(refused("is outside the project folder")),
        },
    }
}

fn cross(root: &Path, sources: &[String]) -> Result<Option<Value>, DiffError> {
    let [first, second] = sources else { return Ok(None) };
    let is = |source: &str, extension: &str| source.ends_with(extension) && root.join(source).is_file();
    let (schematic, board) = match (first, second) {
        (schematic, board) | (board, schematic) if is(schematic, ".kicad_sch") && is(board, ".kicad_pcb") => (schematic, board),
        _ => return Ok(None),
    };
    let side = |file: &str| Side::on_disk(root.join(file), Version::File);
    brief_cross(&side(schematic)?.schematic()?, &side(board)?.board()?).map(Some)
}

pub(crate) fn diff(engine: &Engine, args: DiffArgs) -> Result<Value, Failure> {
    let root = outputs::project_dir(engine, DIFF)?;
    let mut sources = vec![source(engine, &root, &args.from)?];
    if let Some(to) = &args.to {
        sources.push(source(engine, &root, to)?);
    }
    let failed = |error: DiffError| Failure::new("cannot compare", DIFF, error.to_string(), "kelvin.files() lists the project's files; a commit, branch or tag needs a git repository");
    if let Some(cross) = cross(&root, &sources).map_err(failed)? {
        return Ok(json!({ "schematic_against_board": cross }));
    }
    let mut named: Vec<String> = sources.iter().filter(|source| named_design(source, &root).is_some()).cloned().collect();
    if named.is_empty() {
        let has_project = std::fs::read_dir(&root).is_ok_and(|entries| entries.flatten().any(|entry| entry.path().extension().is_some_and(|extension| extension == "kicad_pro")));
        let open = engine.design().board.as_ref().and_then(|(path, _)| path.file_name()).filter(|_| !has_project).map(|name| name.to_string_lossy().into_owned());
        named.extend(open.clone());
        sources.push(open.unwrap_or_else(|| ".".into()));
    }
    let wants = |extension: &str| named.is_empty() || named.iter().any(|source| source.ends_with(extension) || !source.contains(".kicad_"));
    let kinds: Vec<DocKind> = [(DocKind::Board, ".kicad_pcb"), (DocKind::Schematic, ".kicad_sch")].into_iter().filter(|(_, extension)| wants(extension)).map(|(kind, _)| kind).collect();
    let mut out = Map::new();
    for kind in kinds {
        let name = if kind == DocKind::Board { "board" } else { "schematic" };
        if let [Some(_), _] | [_, Some(_)] = absent_sides(kind, &sources, &root).map_err(failed)? {
            out.insert(name.into(), json!("not in both versions"));
            continue;
        }
        let pair = resolve_pair(kind, &sources, &root).map_err(failed)?;
        if !args.detail {
            let brief = match kind {
                DocKind::Board => {
                    let projects = [pair.before.project(), pair.after.project()];
                    let (before, after) = std::thread::scope(|scope| {
                        let before = scope.spawn(|| pair.before.board());
                        let after = pair.after.board();
                        (before.join().expect("reading a board does not panic"), after)
                    });
                    brief_boards(&before.map_err(failed)?, &after.map_err(failed)?, projects.each_ref().map(Option::as_ref))
                }
                DocKind::Schematic => brief_schematics(&pair.before.schematic().map_err(failed)?, &pair.after.schematic().map_err(failed)?).map_err(failed)?,
            };
            out.insert("compared".into(), json!(format!("{} \u{2192} {}", pair.before.label(), pair.after.label())));
            out.insert(name.into(), brief);
            continue;
        }
        let diff = match kind {
            DocKind::Board => diff_boards(&pair.before.board().map_err(failed)?, &pair.after.board().map_err(failed)?),
            DocKind::Schematic => diff_schematics(&pair.before.schematic().map_err(failed)?, &pair.after.schematic().map_err(failed)?).map_err(failed)?,
        };
        let mut report = json_report(&diff, &pair.title(), usize::MAX);
        for name in ["shown", "title"] {
            report.as_object_mut().expect("a report is an object").remove(name);
        }
        out.insert(name.into(), report);
    }
    Ok(Value::Object(out))
}

pub(crate) fn xray(engine: &Engine, args: XrayArgs) -> Result<Value, Failure> {
    let failed = |cause: String| Failure::new("cannot run the X-ray", XRAY, cause, "kelvin.xray({power: {J1: 12}}) names the part or pad where power comes in, with its volts");
    let Some((path, board)) = engine.design().board.as_ref() else { return Err(failed("no board is open".into())) };
    let power = args.power.iter().map(|(place, volts)| if volts.is_null() { place.parse() } else { format!("{place}={volts}").parse() }).collect::<Result<Vec<Power>, String>>().map_err(failed)?;
    let (schematic, unread) = Schematic::beside(path);
    let setup = guess_setup_with(board, &schematic, &power).map_err(failed)?;
    let mut report = analyze(board, &setup, args.heat.then(ThermalOptions::default).as_ref()).map_err(|error| failed(error.to_string()))?;
    report.notes.extend(unread);
    Ok(json!({ "text": report.text(), "report": report }))
}
