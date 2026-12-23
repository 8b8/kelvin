use kelvin_engine::core::Engine;
use serde_json::{Value, json};

use crate::Mode;
use crate::tests::{error, go, value};

fn demo(name: &str) -> Engine {
    let source = std::path::PathBuf::from(std::env::var("KELVIN_REF").expect("KELVIN_REF is set")).join("kicad/demos").join(name);
    let dir = crate::testing::scratch(&format!("patch-{name}"));
    for entry in std::fs::read_dir(&source).unwrap().flatten().filter(|entry| entry.path().is_file()) {
        std::fs::copy(entry.path(), dir.join(entry.file_name())).unwrap();
    }
    Engine::open(&dir.join(format!("{name}.kicad_pro"))).unwrap()
}

fn run(engine: &mut Engine, code: &str) -> Value {
    value(go(engine, code, Mode::Apply))
}

const VALUES: &str = r#"const pick = (rows) => Object.fromEntries(rows.map(r => [r.ref, r.value]));
return {symbols: pick(kelvin.find({kind:"symbol", ref:"R*"})), parts: pick(kelvin.find({kind:"part", ref:"R*"}))};"#;

#[test]
fn every_resistor_value_changes_in_one_patch_on_the_symbol_and_the_footprint() {
    let mut engine = demo("pic_programmer");
    let before = run(&mut engine, VALUES);
    let refs: Vec<String> = before["parts"].as_object().unwrap().keys().cloned().collect();
    assert!(refs.len() > 13, "{refs:?}");
    let depth = engine.undo_depth();
    let code = format!("const refs = {}; return kelvin.patch(refs.map(ref => ({{ref, value: \"4k7\"}})));", json!(refs));
    let reply = run(&mut engine, &code);
    assert_eq!(reply["patched"], json!(2 * refs.len()), "one symbol and one footprint for each reference: {reply}");
    assert_eq!(engine.undo_depth(), depth + 1, "one undo step");
    let after = run(&mut engine, VALUES);
    for side in ["symbols", "parts"] {
        let values = after[side].as_object().unwrap();
        assert_eq!(values.len(), refs.len());
        assert!(values.values().all(|v| v == "4k7"), "{side}: {after}");
    }
    assert!(engine.undo().is_some());
    assert_eq!(run(&mut engine, VALUES), before, "undo restores every value");
}

#[test]
fn a_bad_patch_changes_nothing_and_names_every_problem() {
    let mut engine = demo("pic_programmer");
    let before = run(&mut engine, VALUES);
    let depth = engine.undo_depth();
    let message = error(go(
        &mut engine,
        r#"kelvin.patch([{ref: "R1", value: "1k"}, {ref: "R99", value: "2k"}, {ref: "R2", colour: "red"}, {ref: "R3", width: 0.3}, {value: "5k"}]);"#,
        Mode::Apply,
    ));
    for problem in [
        "4 problems, nothing was changed",
        "edits[1]: R99 matches no symbol, footprint or pad",
        "edits[2]: colour is not a patch key",
        "edits[3]: width does not apply to symbol or footprint",
        "edits[4]: give ref or id",
    ] {
        assert!(message.contains(problem), "{problem} in {message}");
    }
    assert_eq!(engine.undo_depth(), depth);
    assert_eq!(run(&mut engine, VALUES), before);
}

#[test]
fn a_call_that_fails_late_rolls_back_the_calls_before_it() {
    let mut engine = demo("pic_programmer");
    let before = run(&mut engine, VALUES);
    let reply = run(
        &mut engine,
        r#"let failed = "";
try { kelvin.patch([{ref: "R1", value: "1k"}, {ref: "R2", fields: {NoSuchField: "x"}}]); } catch (error) { failed = error.message; }
return {failed, now: kelvin.find({kind:"symbol", ref:"R1"})[0].value};"#,
    );
    assert!(!reply["failed"].as_str().unwrap().is_empty(), "{reply}");
    assert_eq!(reply["now"], before["symbols"]["R1"], "R1 kept its value although its edit came first");
}
