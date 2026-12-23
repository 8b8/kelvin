use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use kelvin_engine::core::Call;
use kelvin_engine::geom::V2;
use serde_json::json;

use super::{BOARD, State, View, open};

fn connect(s: &mut State) {
    while s.connecting.is_some() {
        s.take_connected();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn jetson() -> State {
    let project = crate::test_ref::demo_for("pf-edit-counts", "jetson-agx-thor-baseboard/jetson-agx-thor-baseboard.kicad_pro");
    let mut s = State::blank();
    s.install(open::open(Path::new(project), s.look(), None).unwrap());
    s.set_view(View::Board);
    connect(&mut s);
    s.waker = Some(Arc::new(|| {}));
    s.first_frame = true;
    s
}

enum Step {
    Apply(Call),
    Undo,
    Redo,
}

fn call(command: &str, args: serde_json::Value) -> Call {
    Call { command: command.into(), args }
}

fn sent_away(s: &mut State, step: &Step) -> bool {
    s.defer_refresh = true;
    let sent = match step {
        Step::Apply(call) => s.send_call_away(call),
        Step::Undo => s.send_history_away(false),
        Step::Redo => s.send_history_away(true),
    };
    if !sent {
        s.defer_refresh = false;
        return false;
    }
    s.hand_shown_board_over();
    s.take_engine_back();
    s.finish_edit();
    true
}

fn run(s: &mut State, step: &Step) {
    if std::env::var_os("KELVIN_AWAY").is_some() && sent_away(s, step) {
        return;
    }
    match step {
        Step::Apply(call) => {
            if let Err(error) = s.engine_apply(call.clone()) {
                eprintln!("kcount refused {}: {error}", call.command);
            }
        }
        Step::Undo => drop(s.history_apply(false)),
        Step::Redo => drop(s.history_apply(true)),
    }
}

fn drawn(s: &mut State) -> (Vec<u64>, usize, usize) {
    let scene = &mut s.canvases[BOARD].scene;
    s.pcb.as_mut().unwrap().drawn_digest(scene)
}

fn settle(s: &mut State) {
    s.finish_board_rebuild();
    connect(s);
    s.finish_board_rebuild();
}

#[test]
#[ignore = "release: generator: cargo test -p kelvin-app --bin kelvin-app an_edited_jetson_scene_equals_a_scene_built_from_scratch -- --ignored: builds the jetson scene twice and compares it item for item after each edit"]
fn an_edited_jetson_scene_equals_a_scene_built_from_scratch() {
    let (mut edited, mut whole) = (jetson(), jetson());
    let (footprint, small, track, some_track, pad, other_net, via_at) = {
        let board = edited.engine.as_ref().unwrap().design().pcb();
        let footprint = board.footprints.iter().max_by_key(|f| f.pads.len()).unwrap().uuid.to_string();
        let small = board.footprints.iter().find(|f| (8..=16).contains(&f.pads.len())).unwrap_or(&board.footprints[0]).uuid.to_string();
        let track = board.tracks[board.tracks.len() / 2].uuid().to_string();
        let some_track = board.tracks[board.tracks.len() / 3].uuid().to_string();
        let pad = board.footprints.iter().flat_map(|f| &f.pads).find(|p| p.net > 0).unwrap();
        let other = board.nets.iter().enumerate().find(|&(code, name)| code as i32 != pad.net && code > 0 && !name.is_empty()).unwrap().1.clone();
        (footprint, small, track, some_track, pad.uuid.to_string(), other, pad.pos)
    };
    let steps: Vec<(&str, Step)> = vec![
        ("move-track", Step::Apply(call("item.move", json!({ "ids": [some_track], "dx": 254_000, "dy": 0 })))),
        ("move-small-footprint", Step::Apply(call("item.move", json!({ "ids": [small], "dx": 1_270_000, "dy": -635_000 })))),
        ("move-big-footprint", Step::Apply(call("item.move", json!({ "ids": [footprint], "dx": 1_270_000, "dy": -635_000 })))),
        ("undo", Step::Undo),
        ("delete-track", Step::Apply(call("item.delete", json!({ "ids": [track] })))),
        ("undo", Step::Undo),
        ("add-via", Step::Apply(call("board.add_via", json!({ "at": [via_at.x + 900_000, via_at.y + 900_000], "net": "GND", "allow_drc_violations": true })))),
        ("undo", Step::Undo),
        ("change-net", Step::Apply(call("item.set", json!({ "id": pad, "property": "Net", "value": other_net })))),
        ("undo", Step::Undo),
        ("redo", Step::Redo),
        ("rotate-small-footprint", Step::Apply(call("board_item.rotate", json!({ "ids": [small] })))),
    ];
    for (name, step) in &steps {
        run(&mut edited, step);
        settle(&mut edited);
        run(&mut whole, step);
        settle(&mut whole);
        whole.rebuild_board(super::BoardChange::Whole);
        settle(&mut whole);
        assert_eq!(drawn(&mut edited), drawn(&mut whole), "{name}: the edited scene draws what a scene built from scratch draws");
        eprintln!("kcount equal after {name}");
    }
}

fn lit(s: &mut State, code: i32) -> (usize, Vec<u64>, Option<(V2, V2)>) {
    let pcb = s.pcb.as_mut().unwrap();
    pcb.emphasize(&mut s.canvases[BOARD].scene, &HashSet::new(), &[code], true);
    let count = pcb.highlighted_count();
    let bounds = pcb.net_bounds(&s.canvases[BOARD].scene, code);
    let digest = drawn(s).0;
    s.pcb.as_mut().unwrap().emphasize(&mut s.canvases[BOARD].scene, &HashSet::new(), &[], true);
    (count, digest, bounds)
}

#[test]
#[ignore = "release: generator: cargo test -p kelvin-app --bin kelvin-app a_net_changed_in_place_keeps_the_net_tables_and_the_highlight_of_a_whole_build -- --ignored: builds the jetson scene twice: a net changed in place against a scene built whole"]
fn a_net_changed_in_place_keeps_the_net_tables_and_the_highlight_of_a_whole_build() {
    let (mut edited, mut whole) = (jetson(), jetson());
    let (far, pad, pad_net, via_net, via_code, other_net, other_code) = {
        let board = edited.engine.as_ref().unwrap().design().pcb();
        let far = board.footprints.iter().flat_map(|f| &f.pads).map(|p| p.pos).fold(V2::ZERO, |a, b| V2::new(a.x.max(b.x), a.y.max(b.y)));
        let pad = board.footprints.iter().flat_map(|f| &f.pads).find(|p| p.net > 1).unwrap();
        let mut named = board.nets.iter().enumerate().map(|(code, name)| (code as i32, name.clone())).filter(|(code, name)| *code > 1 && *code != pad.net && !name.is_empty());
        let (via_code, via_net) = named.next().unwrap();
        let (other_code, other_net) = named.next().unwrap();
        (far, pad.uuid.to_string(), pad.net, via_net, via_code, other_net, other_code)
    };
    let add = Step::Apply(call("board.add_via", json!({ "at": [far.x + 20_000_000, far.y + 20_000_000], "allow_drc_violations": true })));
    for s in [&mut edited, &mut whole] {
        run(s, &add);
        settle(s);
    }
    let via_of = |s: &State| s.engine.as_ref().unwrap().design().pcb().tracks.iter().find_map(|track| match track {
        kelvin_engine::pcb::track::BoardTrack::Via(v) if v.pos.x == far.x + 20_000_000 && v.pos.y == far.y + 20_000_000 => Some((v.uuid.to_string(), v.net)),
        _ => None,
    }).expect("the added via");
    let net_of = |s: &State, id: &str| s.engine.as_ref().unwrap().design().pcb().tracks.iter().find_map(|track| match track {
        kelvin_engine::pcb::track::BoardTrack::Via(v) if v.uuid.to_string() == id => Some(v.net),
        _ => None,
    });
    let (via, added_with) = via_of(&edited);
    let (whole_via, _) = via_of(&whole);
    assert_eq!(added_with, 0, "a via away from every zone takes no net");
    let set = |id: &str, name: &str| Step::Apply(call("item.set", json!({ "id": id, "property": "Net", "value": name })));
    let steps: Vec<(&str, Step, Step, i32)> = vec![
        ("first-via-net", set(&via, &via_net), set(&whole_via, &via_net), via_code),
        ("via-net", set(&via, &other_net), set(&whole_via, &other_net), other_code),
        ("undo-via-net", Step::Undo, Step::Undo, via_code),
        ("redo-via-net", Step::Redo, Step::Redo, other_code),
        ("pad-net", set(&pad, &other_net), set(&pad, &other_net), other_code),
        ("undo-pad-net", Step::Undo, Step::Undo, other_code),
        ("redo-pad-net", Step::Redo, Step::Redo, other_code),
    ];
    let mut bad = Vec::new();
    for (name, step, same, via_now) in &steps {
        run(&mut edited, step);
        settle(&mut edited);
        assert_eq!(net_of(&edited, &via), Some(*via_now), "{name}: the net of the via");
        run(&mut whole, same);
        settle(&mut whole);
        whole.rebuild_board(super::BoardChange::Whole);
        settle(&mut whole);
        assert_eq!(drawn(&mut edited), drawn(&mut whole), "{name}: the edited scene draws what a scene built from scratch draws");
        let ratsnest = |s: &State| s.pcb.as_ref().unwrap().ratsnest_boxes(&s.canvases[BOARD].scene);
        if ratsnest(&edited) != ratsnest(&whole) {
            bad.push(format!("{name}: the ratsnest differs"));
        }
        for code in [via_code, pad_net, other_code] {
            let (a, b) = (lit(&mut edited, code), lit(&mut whole, code));
            if a != b {
                bad.push(format!("{name} net {code}: {} lit against {}, bounds equal {}", a.0, b.0, a.2 == b.2));
            }
        }
        eprintln!("kcount nets checked after {name}");
    }
    assert!(bad.is_empty(), "stale net tables: {bad:?}");
}

#[test]
#[ignore = "release: Stale lit selection after deferred refresh is a visible wrong-state bug"]
fn a_selection_dropped_before_the_deferred_refresh_leaves_nothing_lit() {
    let project = crate::test_ref::demo_for("pf-edit-lit", "pic_programmer/pic_programmer.kicad_pro");
    let mut s = State::blank();
    s.install(open::open(Path::new(project), s.look(), None).unwrap());
    s.set_view(View::Board);
    connect(&mut s);
    s.waker = Some(Arc::new(|| {}));
    s.first_frame = true;
    settle(&mut s);
    let board = s.pcb.as_ref().unwrap().board().clone();
    let footprint = (0..board.footprints.len()).max_by_key(|&f| board.footprints[f].pads.len()).unwrap();
    let tracks: Vec<usize> = (0..board.tracks.len()).filter(|&t| matches!(board.tracks[t], kelvin_engine::pcb::track::BoardTrack::Track(_))).collect();
    let (track, warm_up) = (tracks[0], board.tracks[tracks[tracks.len() - 1]].uuid());
    for dx in [127_000, -127_000] {
        s.engine_apply(call("item.move", json!({ "ids": [warm_up.to_string()], "dx": dx, "dy": 0 }))).unwrap();
        settle(&mut s);
    }
    let cases = [
        (board.footprints[footprint].uuid, kelvin_render::pcb::footprint_items(&board, footprint).collect::<Vec<_>>(), "board_item.rotate", json!({})),
        (board.tracks[track].uuid(), vec![kelvin_render::pcb::ItemId::Track(track)], "item.move", json!({ "dx": 254_000, "dy": 0 })),
    ];
    for (id, items, command, mut args) in cases {
        let lit = |s: &State| {
            let pcb = s.pcb.as_ref().unwrap();
            items.iter().flat_map(|&item| pcb.handles(item).to_vec()).filter(|&h| s.canvases[BOARD].scene.emphasis(h) != kelvin_render::Emphasis::Normal).count()
        };
        s.set_selection(HashSet::from([id]));
        assert!(lit(&s) > 0, "{command}: the selected item is lit");
        let caught_up = s.pcb.as_ref().unwrap().catch_ups();
        args["ids"] = json!([id.to_string()]);
        s.defer_refresh = true;
        assert!(s.send_call_away(&call(command, args)), "{command} goes to the engine thread");
        s.hand_shown_board_over();
        s.take_engine_back();
        s.set_selection(HashSet::new());
        s.finish_edit();
        settle(&mut s);
        assert!(s.pcb.as_ref().unwrap().catch_ups() > caught_up, "{command}: the rebuild took the in-place path");
        assert_eq!(lit(&s), 0, "{command}: nothing stays lit");
    }
}

#[test]
#[ignore = "release: generator: cargo test -p kelvin-app --bin kelvin-app the_frame_of_an_edit_shows_the_ratsnest_that_the_rebuild_will_show -- --ignored: the ratsnest of the frame that shows an edit, on the jetson board"]
fn the_frame_of_an_edit_shows_the_ratsnest_that_the_rebuild_will_show() {
    let mut s = jetson();
    let (small, track) = {
        let board = s.engine.as_ref().unwrap().design().pcb();
        let small = board.footprints.iter().find(|f| (8..=16).contains(&f.pads.len())).unwrap_or(&board.footprints[0]).uuid.to_string();
        let track = board.tracks[board.tracks.len() / 2].uuid().to_string();
        (small, track)
    };
    let steps: Vec<(&str, Step)> = vec![
        ("delete-track", Step::Apply(call("item.delete", json!({ "ids": [track] })))),
        ("undo-delete-track", Step::Undo),
        ("move-small-footprint", Step::Apply(call("item.move", json!({ "ids": [small], "dx": 2_540_000, "dy": -1_270_000 })))),
        ("move-small-footprint-again", Step::Apply(call("item.move", json!({ "ids": [small], "dx": 2_540_000, "dy": 0 })))),
        ("undo-move", Step::Undo),
    ];
    let boxes = |s: &State| s.pcb.as_ref().map(|pcb| pcb.ratsnest_boxes(&s.canvases[BOARD].scene));
    let mut bad = Vec::new();
    for (name, step) in &steps {
        let before = boxes(&s);
        let started = Instant::now();
        assert!(sent_away(&mut s, step), "{name} must go through the engine thread");
        let frame_ms = started.elapsed().as_secs_f64() * 1000.0;
        let in_the_frame = boxes(&s);
        settle(&mut s);
        let settled_ms = started.elapsed().as_secs_f64() * 1000.0;
        let after = boxes(&s);
        eprintln!("kcount ratsnest {name}: frame at {frame_ms:.0} ms, rebuild in at {settled_ms:.0} ms; lines before {:?}, in the frame {:?}, after {:?}; changed {}", before.as_ref().map(Vec::len), in_the_frame.as_ref().map(Vec::len), after.as_ref().map(Vec::len), before != after);
        if in_the_frame.is_some() && in_the_frame != after {
            bad.push(*name);
        }
    }
    assert!(bad.is_empty(), "the frame of the edit shows an old ratsnest after {bad:?}");
}
