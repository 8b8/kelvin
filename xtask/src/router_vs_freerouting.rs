use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs};

use kelvin_engine::core::Engine;
use kelvin_engine::pcb::board::Board;
use kelvin_engine::pcb::write_board;
use kelvin_engine::project::backup::sha256_hex;
use kelvin_engine::project::project_file::ProjectFile;
use kelvin_engine::specctra::export::export_board_to_specctra_file;
use kelvin_engine::specctra::import::import_specctra_session;
use serde_json::Value;

use crate::router_bench::child;
use crate::router_bench::rows::{Row, Scope, ROWS};
use crate::router_bench::score;
use crate::router_bench::strip;

const USAGE: &str = "usage: router-vs-freerouting [--row NAME] [--board SUBSTRING] [--out-dir DIR] [--timeout SECONDS]";
const FREEROUTING_LIMIT_S: u64 = 300;
const JAR_NAME: &str = "freerouting-2.6.0.jar";

struct Options {
    row: Option<String>,
    board: Option<String>,
    out_dir: PathBuf,
    timeout: Option<u64>,
}

fn parse(args: &[&str]) -> Result<Options, String> {
    let mut options = Options { row: None, board: None, out_dir: env::temp_dir().join("router-vs-freerouting"), timeout: None };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| iter.next().map(std::string::ToString::to_string).ok_or_else(|| format!("{name} needs a value"));
        match *arg {
            "--row" => options.row = Some(value("--row")?),
            "--board" => options.board = Some(value("--board")?),
            "--out-dir" => options.out_dir = PathBuf::from(value("--out-dir")?),
            "--timeout" => options.timeout = Some(value("--timeout")?.parse().map_err(|_| "--timeout is a whole number of seconds")?),
            other => return Err(format!("unknown option {other}")),
        }
    }
    Ok(options)
}

pub(crate) fn jar_path() -> PathBuf {
    if let Ok(path) = env::var("KELVIN_FREEROUTING_JAR") {
        return PathBuf::from(path);
    }
    let home = env::var("HOME").or_else(|_| env::var("USERPROFILE")).unwrap_or_default();
    Path::new(&home).join("kelvin-build/freerouting").join(JAR_NAME)
}

pub(crate) fn java_path() -> PathBuf {
    if let Ok(home) = env::var("JAVA_HOME") {
        let exe = Path::new(&home).join("bin/java.exe");
        return if exe.is_file() { exe } else { Path::new(&home).join("bin/java") };
    }
    PathBuf::from("java")
}

fn java_major(text: &str) -> Option<u32> {
    let quoted = text.split('"').nth(1)?;
    let first = quoted.split('.').next()?;
    let major: u32 = first.parse().ok()?;
    Some(if major == 1 { quoted.split('.').nth(1)?.parse().ok()? } else { major })
}

pub(crate) fn java_version() -> Result<String, String> {
    let java = java_path();
    let output = Command::new(&java).arg("-version").output().map_err(|e| {
        format!("no Java runtime can be started at {} ({e}); install a real Java runtime (25 or newer) for the head to head, or set JAVA_HOME", java.display())
    })?;
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let line = text.lines().next().unwrap_or_default().trim().to_string();
    if !output.status.success() || text.contains("Unable to locate a Java Runtime") || line.is_empty() {
        return Err(format!(
            "the java at {} is not a working Java runtime ({}); install a real Java runtime (25 or newer) for the head to head, or set JAVA_HOME; the runner never downloads it",
            java.display(),
            if line.is_empty() { "no version output".to_string() } else { line }
        ));
    }
    if let Some(major) = java_major(&text)
        && major < 25
    {
        return Err(format!(
            "the java at {} is Java {major} ({line}); Freerouting 2.6.0 needs Java 25 or newer; set JAVA_HOME to a Java 25 or newer install; the runner never downloads it",
            java.display()
        ));
    }
    Ok(line)
}

pub(crate) fn require_jar_and_java() -> Result<(PathBuf, String), String> {
    let jar = jar_path();
    if !jar.is_file() {
        return Err(format!(
            "the Freerouting jar is not at {} (or KELVIN_FREEROUTING_JAR); ask the owner to put the jar there; the runner never downloads it",
            jar.display()
        ));
    }
    Ok((jar, java_version()?))
}

fn project_of(board: &Path) -> Option<ProjectFile> {
    let text = fs::read_to_string(board.with_extension("kicad_pro")).ok()?;
    ProjectFile::parse(&text).ok()
}

fn load_board(path: &Path) -> Result<Board, String> {
    let engine = Engine::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    Ok(engine.design().pcb().clone())
}

pub(crate) fn copy_board_with_project(from: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let target = dir.join(name);
    fs::copy(from, &target).map_err(|e| format!("copy {}: {e}", from.display()))?;
    copy_project_file(from, &target)?;
    Ok(target)
}

fn copy_project_file(board: &Path, beside: &Path) -> Result<(), String> {
    let project = board.with_extension("kicad_pro");
    if project.is_file() {
        fs::copy(&project, beside.with_extension("kicad_pro")).map_err(|e| format!("copy {}: {e}", project.display()))?;
    }
    Ok(())
}

pub(crate) struct Prepared {
    pub(crate) designer: PathBuf,
    pub(crate) stripped: PathBuf,
    seconds: f64,
}

pub(crate) fn prepare_stripped(source: &Path, dir: &Path) -> Result<Prepared, String> {
    let started = Instant::now();
    let designer = strip::snapshot(source, &dir.join("designer"));
    let trial = strip::snapshot(source, &dir.join("trial"));
    let mut engine = Engine::open(&trial).map_err(|e| format!("open {}: {e}", trial.display()))?;
    strip::strip_copper(&mut engine, None)?;
    strip::apply(&mut engine, "zone.fill", serde_json::json!({}))?;
    engine.save().map_err(|e| format!("save the stripped board: {e}"))?;
    Ok(Prepared { designer, stripped: trial, seconds: started.elapsed().as_secs_f64() })
}

pub(crate) struct Pair {
    kelvin: PathBuf,
    freerouting_board: PathBuf,
}

pub(crate) fn prepare_pair(stripped: &Path, dir: &Path) -> Result<Pair, String> {
    let kelvin = copy_board_with_project(stripped, &dir.join("kelvin"), "kelvin.kicad_pcb")?;
    let freerouting_board = copy_board_with_project(stripped, &dir.join("freerouting"), "freerouting.kicad_pcb")?;
    let board = load_board(&freerouting_board)?;
    let project = project_of(&freerouting_board);
    let exported = export_board_to_specctra_file(&board, project.as_ref(), "board.dsn");
    fs::write(dir.join("freerouting/board.dsn"), &exported.text).map_err(|e| format!("write the DSN: {e}"))?;
    Ok(Pair { kelvin, freerouting_board })
}

pub(crate) fn strip_pours(stripped: &Path, dir: &Path) -> Result<PathBuf, String> {
    let target = copy_board_with_project(stripped, dir, "stripped-no-pours.kicad_pcb")?;
    let mut engine = Engine::open(&target).map_err(|e| format!("open {}: {e}", target.display()))?;
    let ids: Vec<String> = engine.design().pcb().zones.iter().map(|zone| zone.uuid.to_string()).collect();
    if !ids.is_empty() {
        strip::apply(&mut engine, "item.delete", serde_json::json!({ "ids": ids }))?;
        engine.save().map_err(|e| format!("save the board without pours: {e}"))?;
    }
    Ok(target)
}

fn export_dsn(board_file: &Path, dsn_path: &Path) -> Result<f64, String> {
    let board = load_board(board_file)?;
    let project = project_of(board_file);
    let stem = dsn_path.file_name().expect("a DSN path has a name").to_string_lossy().into_owned();
    let started = Instant::now();
    let exported = export_board_to_specctra_file(&board, project.as_ref(), &stem);
    fs::write(dsn_path, &exported.text).map_err(|e| format!("write {}: {e}", dsn_path.display()))?;
    Ok(started.elapsed().as_secs_f64())
}

struct JavaRun {
    seconds: f64,
    code: i32,
    stderr_tail: String,
    note: Option<String>,
}

fn stderr_tail(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
    let tail = lines.iter().rev().take(3).rev().copied().collect::<Vec<_>>().join(" | ");
    let count = tail.chars().count();
    if count > 300 { tail.chars().skip(count - 300).collect() } else { tail }
}

fn java_once(jar: &Path, dsn: &Path, ses: &Path, extra: &[String], timeout: Duration, stderr_file: &Path) -> Result<JavaRun, String> {
    let _ = fs::remove_file(stderr_file);
    let stderr = fs::File::create(stderr_file).map_err(|e| format!("create {}: {e}", stderr_file.display()))?;
    let mut command = Command::new(java_path());
    command.arg("-Xmx8g").arg("-Djava.awt.headless=true");
    command.args(["-Dhttp.proxyHost=127.0.0.1", "-Dhttp.proxyPort=9", "-Dhttps.proxyHost=127.0.0.1", "-Dhttps.proxyPort=9"]);
    command.arg("-jar").arg(jar).arg("-de").arg(dsn).arg("-do").arg(ses).args(extra);
    command.arg(format!("--user_data_path={}", stderr_file.with_file_name("freerouting-data").display())).args(["--usage_and_diagnostic_data.disable_analytics=true", "--logging.file.enabled=false"]);
    command.arg("--gui.enabled=false").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::from(stderr));
    let started = Instant::now();
    let mut child = command.spawn().map_err(|e| format!("start java: {e}"))?;
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(-1),
            Ok(None) if started.elapsed() < timeout => std::thread::sleep(Duration::from_millis(100)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                break -2;
            }
            Err(e) => return Err(format!("wait for java: {e}")),
        }
    };
    let seconds = started.elapsed().as_secs_f64();
    let mut tail = stderr_tail(stderr_file);
    if code == -2 {
        tail = format!("{tail} [killed at the {} s limit]", timeout.as_secs());
    }
    Ok(JavaRun { seconds, code, stderr_tail: tail, note: None })
}

fn thread_flags(threads: Option<u32>) -> Vec<String> {
    threads.map_or_else(Vec::new, |n| vec![format!("--router.max_threads={n}")])
}

fn run_freerouting(jar: &Path, dsn: &Path, ses: &Path, threads: Option<u32>, timeout: Duration, work: &Path) -> Result<(JavaRun, String), String> {
    let stderr_file = work.join("freerouting-stderr.txt");
    let mut attempts: Vec<(Vec<String>, Option<String>)> = vec![(thread_flags(threads), None)];
    if let Some(n) = threads {
        attempts.push((vec!["-mt".to_string(), n.to_string()], Some("the documented --router.max_threads flag was rejected; used the deprecated -mt shorthand".to_string())));
    }
    let mut last: Option<JavaRun> = None;
    for (extra, note) in attempts {
        let _ = fs::remove_file(ses);
        let mut run = java_once(jar, dsn, ses, &extra, timeout, &stderr_file)?;
        let lowered = run.stderr_tail.to_lowercase();
        let rejected = run.code != 0 && run.code != -2 && ["unknown", "unrecognized", "unexpected", "max_threads", "-mt"].iter().any(|word| lowered.contains(word));
        if run.code == 0 && ses.is_file() {
            run.note = note;
            let text = fs::read_to_string(ses).map_err(|e| format!("read {}: {e}", ses.display()))?;
            return Ok((run, text));
        }
        if !rejected {
            return Err(format!("freerouting exited {}: {}", run.code, run.stderr_tail));
        }
        if let Some(hint) = &note {
            let tail = run.stderr_tail.clone();
            run.note = Some(format!("{hint}. Rejected flag output: {tail}"));
        }
        last = Some(run);
    }
    let run = last.expect("one attempt ran");
    Err(format!("freerouting exited {}: {}", run.code, run.stderr_tail))
}

fn import_ses(stripped: &Path, ses_text: &str, out_file: &Path) -> Result<f64, String> {
    let started = Instant::now();
    let mut board = load_board(stripped)?;
    let project = project_of(stripped);
    import_specctra_session(&mut board, project.as_ref(), ses_text).map_err(|e| format!("import the SES: {e}"))?;
    if let Some(dir) = out_file.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    copy_project_file(stripped, out_file)?;
    fs::write(out_file, write_board(&board)).map_err(|e| format!("write {}: {e}", out_file.display()))?;
    let mut engine = Engine::open(out_file).map_err(|e| format!("open {}: {e}", out_file.display()))?;
    strip::apply(&mut engine, "zone.fill", serde_json::json!({}))?;
    engine.save().map_err(|e| format!("save the imported board: {e}"))?;
    Ok(started.elapsed().as_secs_f64())
}

pub(crate) fn route_freerouting_board(stripped: &Path, dir: &Path, jar: &Path, timeout: Duration) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let dsn = dir.join("board.dsn");
    export_dsn(stripped, &dsn)?;
    let ses = dir.join("board.ses");
    let (_run, text) = run_freerouting(jar, &dsn, &ses, Some(1), timeout, dir)?;
    let out = dir.join("freerouting.kicad_pcb");
    import_ses(stripped, &text, &out)?;
    Ok(out)
}

#[derive(Default, Clone)]
struct Axes {
    completion: Option<f64>,
    drc_new: Option<f64>,
    via_ratio: Option<f64>,
    length_ratio: Option<f64>,
    hv_share: Option<f64>,
    acute: Option<f64>,
    dfm_median: Option<f64>,
    skew: Option<f64>,
    coupled: Option<f64>,
    plane_crossings: Option<f64>,
    wall_s: Option<f64>,
    deterministic: Option<bool>,
}

impl Axes {
    fn value(&self, axis: &str) -> Option<f64> {
        match axis {
            "completion" => self.completion,
            "drc_new" => self.drc_new,
            "via_ratio" => self.via_ratio,
            "length_ratio" => self.length_ratio,
            "hv_share" => self.hv_share,
            "acute_junctions" => self.acute,
            "dfm_margin_median" => self.dfm_median,
            "pair_skew_mm" => self.skew,
            "coupled_share" => self.coupled,
            "plane_gap_crossings" => self.plane_crossings,
            "wall_s" => self.wall_s,
            "deterministic" => self.deterministic.map(f64::from),
            _ => None,
        }
    }
}

const AXES: [(&str, bool); 12] = [
    ("completion", true),
    ("drc_new", false),
    ("via_ratio", false),
    ("length_ratio", false),
    ("hv_share", true),
    ("acute_junctions", false),
    ("dfm_margin_median", true),
    ("pair_skew_mm", false),
    ("coupled_share", true),
    ("plane_gap_crossings", false),
    ("wall_s", false),
    ("deterministic", true),
];

fn verdict(higher_wins: bool, kelvin: Option<f64>, freerouting: Option<f64>) -> &'static str {
    let (Some(k), Some(f)) = (kelvin, freerouting) else { return "-" };
    if (k - f).abs() <= 1e-9 {
        return "tie";
    }
    if (k > f) == higher_wins { "win" } else { "loss" }
}

fn format_value(axis: &str, value: Option<f64>) -> String {
    let Some(value) = value else { return "-".to_string() };
    match axis {
        "deterministic" => if value > 0.5 { "true" } else { "false" }.to_string(),
        "drc_new" | "acute_junctions" | "plane_gap_crossings" => format!("{value:.0}"),
        "wall_s" => format!("{value:.1}"),
        "dfm_margin_median" | "pair_skew_mm" => format!("{value:.2}"),
        _ => format!("{value:.3}"),
    }
}

fn print_axes(title: &str, kelvin: &Axes, kept: &Option<Axes>, removed: &Option<Axes>) {
    println!("{title}");
    println!("axis\tkelvin\tfreerouting\tfreerouting_no_pours\tverdict");
    for (axis, higher_wins) in AXES {
        let k = kelvin.value(axis);
        let f = kept.as_ref().and_then(|axes| axes.value(axis));
        let n = removed.as_ref().and_then(|axes| axes.value(axis));
        println!("{axis}\t{}\t{}\t{}\t{}", format_value(axis, k), format_value(axis, f), format_value(axis, n), verdict(higher_wins, k, f));
    }
}

fn average_axes(rows: &[Axes]) -> Axes {
    let mean = |axis: &str| {
        let values: Vec<f64> = rows.iter().filter_map(|axes| axes.value(axis)).collect();
        (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
    };
    let deterministic = {
        let marked: Vec<bool> = rows.iter().filter_map(|axes| axes.deterministic).collect();
        (!marked.is_empty()).then(|| marked.iter().all(|flag| *flag))
    };
    Axes {
        completion: mean("completion"),
        drc_new: mean("drc_new"),
        via_ratio: mean("via_ratio"),
        length_ratio: mean("length_ratio"),
        hv_share: mean("hv_share"),
        acute: mean("acute_junctions"),
        dfm_median: mean("dfm_margin_median"),
        skew: mean("pair_skew_mm"),
        coupled: mean("coupled_share"),
        plane_crossings: mean("plane_gap_crossings"),
        wall_s: mean("wall_s"),
        deterministic,
    }
}

fn axes_from_kelvin(record: &Value, prepare_s: f64) -> Axes {
    let result = &record["quality"]["result"];
    let number = |pointer: &str| record.pointer(pointer).and_then(Value::as_f64);
    Axes {
        completion: record["completion"].as_f64(),
        drc_new: record.pointer("/kicad/drc_new").and_then(Value::as_f64),
        via_ratio: record.pointer("/vias/ratio").and_then(Value::as_f64),
        length_ratio: record.pointer("/length/ratio").and_then(Value::as_f64),
        hv_share: result["hv_share"].as_f64(),
        acute: result["acute_junctions"].as_f64(),
        dfm_median: result["dfm_margin_median"].as_f64(),
        skew: result["skew_mm"].as_f64(),
        coupled: result["coupled_share"].as_f64(),
        plane_crossings: result["plane_gap_crossings"].as_f64(),
        wall_s: number("/time/seconds").map(|seconds| seconds + prepare_s),
        deterministic: record.pointer("/repeat/deterministic").and_then(Value::as_bool),
    }
}

fn axes_from_freerouting(quality: &Value, open_before: u64, after: &strip::Counts, stripped: &strip::Counts, wall_s: f64, deterministic: bool) -> Axes {
    let completion = if open_before == 0 { 1.0 } else { 1.0 - after.unconnected as f64 / open_before as f64 };
    let ratio = |part: &Value, whole: &Value| part.as_f64().zip(whole.as_f64()).filter(|(_, whole)| *whole > 0.0).map(|(part, whole)| part / whole);
    let result = &quality["result"];
    let designer = &quality["designer"];
    Axes {
        completion: Some(completion),
        drc_new: Some(strip::Counts::total(&strip::added(&stripped.all(), &after.all())) as f64),
        via_ratio: ratio(&result["via_count"], &designer["via_count"]),
        length_ratio: ratio(&result["length_mm"], &designer["length_mm"]),
        hv_share: result["hv_share"].as_f64(),
        acute: result["acute_junctions"].as_f64(),
        dfm_median: result["dfm_margin_median"].as_f64(),
        skew: result["skew_mm"].as_f64(),
        coupled: result["coupled_share"].as_f64(),
        plane_crossings: result["plane_gap_crossings"].as_f64(),
        wall_s: Some(wall_s),
        deterministic: Some(deterministic),
    }
}

struct VariantResult {
    axes: Axes,
    flag_notes: Vec<String>,
    default_thread_ses_differs: bool,
}

fn freerouting_variant(
    stripped: &Path,
    stripped_counts: &strip::Counts,
    designer: &Path,
    dir: &Path,
    jar: &Path,
    timeout: Duration,
    prepare_s: f64,
) -> Result<VariantResult, String> {
    fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let dsn = dir.join("board.dsn");
    let export_s = export_dsn(stripped, &dsn)?;
    let ses = dir.join("board.ses");
    let (first, first_text) = run_freerouting(jar, &dsn, &ses, Some(1), timeout, dir)?;
    let ses_again = dir.join("board-again.ses");
    let (second, second_text) = run_freerouting(jar, &dsn, &ses_again, Some(1), timeout, dir)?;
    let ses_default = dir.join("board-default.ses");
    let (_default, default_text) = run_freerouting(jar, &dsn, &ses_default, None, timeout, dir)?;
    let deterministic = sha256_hex(first_text.as_bytes()) == sha256_hex(second_text.as_bytes());
    let default_thread_ses_differs = sha256_hex(first_text.as_bytes()) != sha256_hex(default_text.as_bytes());
    let routed = dir.join("freerouting.kicad_pcb");
    let import_s = import_ses(stripped, &first_text, &routed)?;
    let wall_s = export_s + first.seconds + import_s + prepare_s;
    let report = dir.join("freerouting-drc.json");
    let limit = timeout.max(Duration::from_secs(900));
    let after_report = strip::drc(&routed, &report, limit)?;
    let after = strip::counts(&after_report);
    let designer_engine = Engine::open(designer).map_err(|e| format!("open {}: {e}", designer.display()))?;
    let result_engine = Engine::open(&routed).map_err(|e| format!("open {}: {e}", routed.display()))?;
    let open_nets = child::open_nets(result_engine.design().pcb(), &after_report);
    let quality = score::score(&designer_engine, &result_engine, &designer.with_extension("kicad_pro"), None, &open_nets);
    let mut flag_notes = Vec::new();
    for note in [&first.note, &second.note].into_iter().flatten() {
        if !flag_notes.contains(note) {
            flag_notes.push(note.clone());
        }
    }
    Ok(VariantResult { axes: axes_from_freerouting(&quality, stripped_counts.unconnected, &after, stripped_counts, wall_s, deterministic), flag_notes, default_thread_ses_differs })
}

fn kelvin_run(row: &Row, timeout_s: u64, out_dir: &Path) -> Result<Value, String> {
    fs::create_dir_all(out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;
    let exe = env::current_exe().map_err(|e| format!("own program: {e}"))?;
    let log = fs::File::create(out_dir.join("route-bench-stdout.txt")).map_err(|e| format!("create the bench log: {e}"))?;
    let mut command = Command::new(exe);
    command.args(["route-bench", "whole", "--row", row.name, "--determinism", "--timeout", &timeout_s.to_string(), "--out-dir"]).arg(out_dir);
    command.stdin(Stdio::null()).stdout(Stdio::from(log)).stderr(Stdio::inherit());
    let limit = Duration::from_secs(timeout_s) + Duration::from_secs(timeout_s.max(900)) * 3 + Duration::from_secs(1500);
    match crate::oracle_run::run_child(&mut command, limit) {
        Ok(_) => {}
        Err(e) => return Err(format!("the Kelvin bench run for {} ended early: {e}", row.name)),
    }
    let text = fs::read_to_string(out_dir.join("run.jsonl")).map_err(|e| format!("read the Kelvin records: {e}"))?;
    text.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|record| record["identity"]["row"].as_str() == Some(row.name))
        .ok_or_else(|| format!("the Kelvin bench run for {} wrote no record", row.name))
}

struct BoardReport {
    kelvin: Axes,
    kept: Option<Axes>,
    removed: Option<Axes>,
    flag_notes: Vec<String>,
    default_thread_differs: Vec<String>,
}

fn compare_row(row: &Row, options: &Options, jar: &Path) -> Result<BoardReport, String> {
    let corpus = PathBuf::from(env::var("KELVIN_REF").map_err(|_| "KELVIN_REF is not set")?).join("kicad/demos");
    let source = child::source_of(row, &corpus);
    if !source.exists() {
        return Err(format!("{} does not exist", source.display()));
    }
    let limit_s = options.timeout.map_or_else(|| row.timeout_s.max(FREEROUTING_LIMIT_S), |t| t.max(FREEROUTING_LIMIT_S));
    let limit = Duration::from_secs(limit_s);
    let work = options.out_dir.join(row.name);
    fs::create_dir_all(&work).map_err(|e| format!("create {}: {e}", work.display()))?;
    let prepared = prepare_stripped(&source, &work)?;
    let pair = prepare_pair(&prepared.stripped, &work.join("pair"))?;
    let record = kelvin_run(row, limit_s, &work.join("kelvin-bench"))?;
    let kelvin = axes_from_kelvin(&record, prepared.seconds);
    let kicad_limit = limit.max(Duration::from_secs(900));
    let stripped_report = work.join("stripped.json");
    let stripped_counts = strip::counts(&strip::drc(&pair.kelvin, &stripped_report, kicad_limit)?);
    let designer_engine_note = prepared.designer;
    let kept_result = freerouting_variant(&pair.freerouting_board, &stripped_counts, &designer_engine_note, &work.join("freerouting-kept"), jar, limit, prepared.seconds);
    let (kept, mut flag_notes, mut default_differs) = match &kept_result {
        Ok(result) => (Some(result.axes.clone()), result.flag_notes.clone(), result.default_thread_ses_differs),
        Err(e) => (None, vec![format!("{} with pours kept: {e}", row.name)], false),
    };
    let removed_board = strip_pours(&prepared.stripped, &work.join("nopours"))?;
    let removed_report = work.join("stripped-no-pours.json");
    let removed_counts = strip::counts(&strip::drc(&removed_board, &removed_report, kicad_limit)?);
    let removed_result = freerouting_variant(&removed_board, &removed_counts, &designer_engine_note, &work.join("freerouting-removed"), jar, limit, prepared.seconds);
    let removed = match &removed_result {
        Ok(result) => {
            for note in &result.flag_notes {
                if !flag_notes.contains(note) {
                    flag_notes.push(note.clone());
                }
            }
            default_differs |= result.default_thread_ses_differs;
            Some(result.axes.clone())
        }
        Err(e) => {
            flag_notes.push(format!("{} with pours removed: {e}", row.name));
            None
        }
    };
    if kept.is_none() && removed.is_none() {
        let reason = match (&kept_result, &removed_result) {
            (Err(e), _) => e.clone(),
            (_, Err(e)) => e.clone(),
            _ => "freerouting produced no result".to_string(),
        };
        return Err(reason);
    }
    Ok(BoardReport { kelvin, kept, removed, flag_notes, default_thread_differs: default_differs.then(|| vec![row.name.to_string()]).unwrap_or_default() })
}

pub fn run(args: &[&str]) -> ExitCode {
    let options = match parse(args) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("router-vs-freerouting: {message}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let rows: Vec<&Row> = match &options.row {
        Some(name) => match crate::router_bench::rows::named(name) {
            Some(row) => vec![row],
            None => {
                eprintln!("router-vs-freerouting: no row {name}\n{USAGE}");
                return ExitCode::FAILURE;
            }
        },
        None => ROWS.iter().filter(|row| matches!(row.scope, Scope::Whole)).filter(|row| options.board.as_ref().is_none_or(|filter| row.board.contains(filter.as_str()))).collect(),
    };
    if rows.is_empty() {
        eprintln!("router-vs-freerouting: no row matches");
        return ExitCode::FAILURE;
    }
    let (jar, java) = match require_jar_and_java() {
        Ok(pair) => pair,
        Err(message) => {
            eprintln!("router-vs-freerouting: {message}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = fs::create_dir_all(&options.out_dir) {
        eprintln!("router-vs-freerouting: create {}: {e}", options.out_dir.display());
        return ExitCode::FAILURE;
    }
    println!("freerouting-vs-kelvin\tjar {}\tjava {}", jar.display(), java);
    let mut kelvin_rows: Vec<Axes> = Vec::new();
    let mut kept_rows: Vec<Axes> = Vec::new();
    let mut removed_rows: Vec<Axes> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut default_differs: Vec<String> = Vec::new();
    for row in &rows {
        match compare_row(row, &options, &jar) {
            Ok(report) => {
                print_axes(&format!("board {} ({})", row.name, row.set), &report.kelvin, &report.kept, &report.removed);
                kelvin_rows.push(report.kelvin);
                if let Some(axes) = &report.kept {
                    kept_rows.push(axes.clone());
                }
                if let Some(axes) = &report.removed {
                    removed_rows.push(axes.clone());
                }
                for note in report.flag_notes {
                    if !notes.contains(&note) {
                        notes.push(note);
                    }
                }
                default_differs.extend(report.default_thread_differs);
                println!();
            }
            Err(e) => println!("board {}\tERROR\t{e}\n", row.name),
        }
    }
    if !kelvin_rows.is_empty() {
        print_axes(&format!("average ({} boards)", kelvin_rows.len()), &average_axes(&kelvin_rows), &(!kept_rows.is_empty()).then(|| average_axes(&kept_rows)), &(!removed_rows.is_empty()).then(|| average_axes(&removed_rows)));
        println!();
    }
    println!("both routers get the same stripped board, the same filled zones and the same wall-clock limit (the larger of the row timeout and 300 s); the Freerouting wall time includes export and import, the Kelvin wall time includes stripping and filling the board");
    for note in &notes {
        println!("freerouting: {note}");
    }
    if !default_differs.is_empty() {
        println!("the default-thread Freerouting session differs from the single-thread session on: {}", default_differs.join(", "));
    }
    println!("this is a report, not a gate; the exit status is 0");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOARD: &str = r#"(kicad_pcb (version 20240108) (generator "pcbnew")
  (general (thickness 1.6))
  (paper "A4")
  (layers (0 "F.Cu" signal) (31 "B.Cu" signal) (44 "Edge.Cuts" user))
  (net 0 "") (net 1 "A") (net 2 "B")
  (segment (start 1 1) (end 5 1) (width 0.2) (layer "F.Cu") (net 1) (uuid "00000000-0000-0000-0000-000000000001"))
  (segment (start 1 3) (end 5 3) (width 0.2) (layer "F.Cu") (net 2) (uuid "00000000-0000-0000-0000-000000000002"))
  (via (at 5 3) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 2) (uuid "00000000-0000-0000-0000-000000000003"))
  (zone (net 2) (net_name "B") (layer "B.Cu") (uuid "00000000-0000-0000-0000-000000000004") (hatch edge 0.5)
    (connect_pads (clearance 0.2)) (min_thickness 0.2) (fill yes (thermal_gap 0.3) (thermal_bridge_width 0.3))
    (polygon (pts (xy 0 0) (xy 10 0) (xy 10 10) (xy 0 10))))
)
"#;

    #[test]
    fn both_routers_get_the_same_stripped_board() {
        let dir = env::temp_dir().join(format!("router-vs-freerouting-pair-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a scratch folder");
        let source = dir.join("source.kicad_pcb");
        fs::write(&source, BOARD).expect("write the scratch board");
        let prepared = prepare_stripped(&source, &dir.join("work")).expect("prepare the stripped board");
        let pair = prepare_pair(&prepared.stripped, &dir.join("pair")).expect("prepare the pair of inputs");
        let kelvin_board = load_board(&pair.kelvin).expect("the Kelvin copy opens");
        let freerouting_board = load_board(&pair.freerouting_board).expect("the Freerouting copy opens");
        assert!(kelvin_board.tracks.is_empty(), "the Kelvin copy still has copper");
        assert!(freerouting_board.tracks.is_empty(), "the Freerouting copy still has copper");
        assert_eq!(crate::route_bench::result_hash(&kelvin_board), crate::route_bench::result_hash(&freerouting_board));
        assert_eq!(kelvin_board.zones.len(), freerouting_board.zones.len());
        assert!(!kelvin_board.zones.is_empty(), "the pair lost its zones");
        let project = project_of(&pair.kelvin);
        let kelvin_dsn = export_board_to_specctra_file(&kelvin_board, project.as_ref(), "board.dsn");
        let freerouting_dsn = fs::read_to_string(dir.join("pair/freerouting/board.dsn")).expect("the Freerouting DSN is written");
        assert_eq!(kelvin_dsn.text, freerouting_dsn, "the two copies export different rule text");
        let _ = fs::remove_dir_all(&dir);
    }
}
