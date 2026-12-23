use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use kelvin_engine::core::{Call, Transaction};
use serde_json::{Value, json};

use super::*;
use crate::shell::open;
use crate::shell::sheets::SCENES_OF_HERE;

fn project(name: &str) -> PathBuf {
    let source = crate::test_ref::reference("kicad/demos/pic_programmer");
    let copy = crate::test_ref::scratch(&format!("sheet-ghost-{name}"));
    for entry in std::fs::read_dir(&source).unwrap().flatten().filter(|entry| entry.path().is_file()) {
        std::fs::copy(entry.path(), copy.join(entry.file_name())).unwrap();
    }
    copy.join("pic_programmer.kicad_pro")
}

fn opened(name: &str) -> State {
    let mut s = State::blank();
    s.install(open::open(&project(name), s.look(), None).unwrap());
    s.set_view(View::Schematic);
    s.agents.sessions.push((1, "Probe".into(), 0.0));
    s
}

fn symbols(s: &State) -> Vec<Kiid> {
    let current = s.sheets.as_ref().unwrap().current;
    s.doc.components.iter().flat_map(|component| &component.symbols).filter(|symbol| symbol.sheet == current).map(|symbol| symbol.id).collect()
}

fn moving(symbol: Kiid) -> Call {
    Call { command: "item.move".into(), args: json!({ "ids": [symbol.to_string()], "dx": 2_540_000 }) }
}

fn until(s: &mut State, what: &str, done: impl Fn(&State) -> bool, tick: impl Fn(&mut State)) {
    let started = Instant::now();
    while !done(s) {
        assert!(started.elapsed() < Duration::from_secs(60), "{what} did not happen");
        tick(s);
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn proposed(s: &mut State) -> (Call, Receiver<Result<Value, String>>) {
    let call = moving(symbols(s)[0]);
    let (reply, answer) = channel();
    s.propose(1, vec![call.clone()], None, None, reply);
    until(s, "the proposal", |s| s.agents.pending.is_some(), |s| {
        s.proposal_tick();
    });
    (call, answer)
}

fn finished(s: &State) {
    let job = s.agents.sheet_ghost.job.as_ref().expect("the sheet ghost is out");
    let started = Instant::now();
    while !job.run.is_finished() {
        assert!(started.elapsed() < Duration::from_secs(60), "the sheet ghost did not end");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn drawn(s: &State) -> Vec<u64> {
    s.canvases[SHEET].scene.digest_drawn()
}

fn ghost_built_here(s: &mut State, calls: &[Call], zoom: f64) -> Scene {
    let colors = sheet_colors(s.ui.layer_colors, &s.theme.c, s.ui.user_theme.as_deref());
    let changed = s.agents.pending.as_ref().unwrap().changed.clone();
    let mut sheets = s.sheets.as_ref().unwrap().detached();
    sheets.zoom = zoom;
    let eeschema = &s.ui.eeschema;
    let (_, built) = s.engine.as_mut().unwrap().preview_batch_with(calls, |design, _| sheets.scene_of(design.schematic.as_ref().unwrap(), colors, eeschema)).unwrap();
    let SheetScene { mut scene, items, backgrounds, .. } = built;
    scene.dim_normal = true;
    for handle in items.iter().filter(|item| changed.contains(&item.uuid)).flat_map(|item| &item.handles).filter(|handle| !backgrounds.contains(handle)) {
        scene.set_emphasis(*handle, Emphasis::Highlight);
    }
    scene
}

#[test]
fn the_sheet_ghost_is_built_beside_the_frame_and_then_left_alone() {
    let mut s = opened("beside");
    let here = SCENES_OF_HERE.get();
    let zoom = s.sheets.as_ref().unwrap().zoom;
    let (call, _answer) = proposed(&mut s);
    until(&mut s, "the ghost", State::sheet_ghost_shown, |s| {
        s.agent_events();
    });
    assert_eq!(SCENES_OF_HERE.get(), here, "no ghost scene was built on the frame's thread");
    let pending = s.agents.pending.as_ref().unwrap();
    let (Some(Some(was)), Some(now)) = (pending.was, pending.bounds) else { panic!("{:?} {:?}", pending.was, pending.bounds) };
    assert_eq!(now.0.x - was.0.x, 25_400);
    until(&mut s, "the last ghost", |s| s.agents.sheet_ghost.job.is_none(), |s| {
        s.agent_events();
    });
    let serial = s.canvases[SHEET].scene.serial();
    for _ in 0..20 {
        s.agent_events();
        assert!(!s.repaint_sheet_detail());
    }
    s.emphasize();
    assert_eq!(s.canvases[SHEET].scene.serial(), serial, "a waiting proposal builds nothing again");
    assert_eq!(SCENES_OF_HERE.get(), here);
    let shown = drawn(&s);
    let expected = ghost_built_here(&mut s, &[call], zoom).digest_drawn();
    assert_eq!(shown, expected, "the same picture as a ghost built on the frame");
}

#[test]
fn a_ghost_of_an_older_design_is_dropped() {
    let mut s = opened("older");
    let (_, _answer) = proposed(&mut s);
    finished(&s);
    let other = symbols(&s)[1];
    s.engine.as_mut().unwrap().apply(Transaction { label: "user move".into(), author: kelvin_engine::core::Author::Human, calls: vec![moving(other)] }).unwrap();
    assert!(!s.take_sheet_ghost(false), "the answer for the older revision is not taken");
    assert!(!s.sheet_ghost_shown() && s.agents.pending.as_ref().unwrap().bounds.is_none());
    assert!(s.sheet_ghost_tick(), "the design moved on, so the sheet is drawn as it is and the ghost starts again");
    let job = s.agents.sheet_ghost.job.as_ref().expect("a ghost of the new revision");
    assert_eq!(job.of.revision, s.engine.as_ref().unwrap().revision());
    assert!(!s.sheet_ghost_shown() && s.agents.pending.as_ref().unwrap().bounds.is_none());
    let normal = drawn(&s);
    s.agents.pending = None;
    s.rebuild_sheet();
    assert_eq!(normal, drawn(&s), "meanwhile the sheet is the current design, not a ghost");
}


#[test]
fn a_settled_proposal_and_another_project_leave_no_ghost_behind() {
    for leave in ["reject", "project"] {
        let mut s = opened(leave);
        let (_, _answer) = proposed(&mut s);
        assert!(s.agents.sheet_ghost.job.is_some());
        if leave == "reject" {
            s.settle_proposal(false);
        } else {
            s.install(open::open(&project("elsewhere"), s.look(), None).unwrap());
            s.set_view(View::Schematic);
            s.agent_events();
        }
        assert!(s.agents.sheet_ghost.job.is_none() && !s.sheet_ghost_shown(), "{leave}");
        let (serial, picture) = (s.canvases[SHEET].scene.serial(), drawn(&s));
        std::thread::sleep(Duration::from_millis(200));
        s.agent_events();
        assert_eq!(s.canvases[SHEET].scene.serial(), serial, "{leave}");
        assert_eq!(picture, drawn(&s), "{leave}");
    }
}

#[test]
#[ignore = "release: parked script ghost built off-frame"]
fn a_parked_script_ghost_is_built_beside_the_frame() {
    let mut s = opened("parked");
    let here = SCENES_OF_HERE.get();
    let (reply, _answer) = channel();
    let code = "const parts = kelvin.symbols('R*').slice(0, 3); kelvin.apply(parts.map((p) => ({command: 'item.move', args: {ids: [p.id], dx: 508000}}))); return 3";
    s.plugin_agent_call(1, "execute", &json!({ "code": code }), reply);
    let started = Instant::now();
    while s.native.running() {
        assert!(started.elapsed() < Duration::from_secs(60), "the script did not end");
        s.plugins_poll();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    until(&mut s, "the parked ghost", State::sheet_ghost_shown, |s| {
        s.agent_events();
    });
    assert_eq!(SCENES_OF_HERE.get(), here);
    assert!(s.agents.pending.as_ref().unwrap().bounds.is_some());
    let revision = s.engine.as_ref().unwrap().revision();
    s.settle_proposal(true);
    assert!(s.engine.as_ref().unwrap().revision() != revision, "inspecting the parked change for the ghost left it whole");
}


#[test]
#[ignore = "600 random steps, over a minute in a debug build"]
fn kux_whenever_the_sheet_is_shown_its_highlight_is_the_current_one() {
    use crate::shell::workspace::split;
    let mut s = opened("kux-fuzz");
    s.agents.sessions.clear();
    let every: Vec<(usize, Kiid)> = s.doc.components.iter().flat_map(|c| &c.symbols).map(|r| (r.sheet, r.id)).collect();
    let sheets = s.sheets.as_ref().unwrap().entries.len();
    let mut state = 7u64;
    let mut next = |n: usize| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as usize % n
    };
    let (mut shown_steps, mut stale_before_poll) = (0, Vec::new());
    for step in 0..600 {
        let op = next(9);
        match op {
            0 => s.set_view(View::Board),
            1 => s.set_view(View::Schematic),
            2 => s.set_selection((0..next(3) + 1).map(|_| every[next(every.len())].1).collect()),
            3 => s.set_selection(Default::default()),
            4 => s.go_to_sheet(next(sheets)),
            5 => split::toggle(&mut s),
            6 => s.rebuild_sheet(),
            7 => s.focus_on_items(if next(2) == 0 { Vec::new() } else { vec![every[next(every.len())].1] }),
            _ => {
                if split::showing_both(&s) {
                    s.split.full = Some(View::Board);
                } else {
                    s.split.full = None;
                }
            }
        }
        if !split::shows(&s, View::Schematic) {
            s.catch_up_sheet_emphasis();
            continue;
        }
        shown_steps += 1;
        let repaint = |s: &mut State| {
            let (selected, focus) = (s.selected.clone(), s.focus_items.clone());
            s.sheets.as_ref().unwrap().emphasize(&mut s.canvases[SHEET].scene, &selected, &focus);
            drawn(s)
        };
        let before_poll = drawn(&s);
        s.catch_up_sheet_emphasis();
        let got = drawn(&s);
        if before_poll != got {
            stale_before_poll.push(op);
        }
        assert_eq!(got, repaint(&mut s), "step {step}, op {op}: the shown sheet has an old highlight");
        let lit = |s: &State| {
            let sheets = s.sheets.as_ref().unwrap();
            let scene = &s.canvases[SHEET].scene;
            let mut lit: Vec<(String, Vec<u8>)> = sheets.items.iter().map(|item| (item.uuid.to_string(), item.handles.iter().map(|&h| scene.emphasis(h) as u8).collect())).collect();
            lit.sort();
            (sheets.current, scene.dim_normal, lit)
        };
        let kept = lit(&s);
        s.sheets.as_mut().unwrap().forget_visits();
        s.rebuild_sheet();
        assert_eq!(kept, lit(&s), "step {step}, op {op}: the highlight differs from a sheet built new");
    }
    stale_before_poll.sort_unstable();
    stale_before_poll.dedup();
    eprintln!("KUX sheet fuzz: {shown_steps} steps with the sheet shown; ops after which the sheet was stale until the next poll: {stale_before_poll:?}");
}

