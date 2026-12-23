use std::path::Path;

use super::super::frame::Frame;
use super::super::{BOARD, SHEET, State, View, dock, open};
use super::align::{screen_of, union_extent};
use super::facts::{Link, NET, link_of};
use kelvin_engine::geom::V2;
use serde_json::json;
use crate::test_ref::pic_project;

pub(super) fn wakes_of(s: &mut State, start: impl FnOnce(&mut State)) -> std::sync::mpsc::Receiver<()> {
    let (send, wakes) = std::sync::mpsc::channel();
    let send = std::sync::Mutex::new(send);
    s.waker = Some(std::sync::Arc::new(move || {
        let _ = send.lock().map(|send| send.send(()));
    }));
    start(s);
    s.waker = Some(std::sync::Arc::new(|| {}));
    wakes
}

pub(super) fn await_wakes(wakes: &std::sync::mpsc::Receiver<()>, count: usize) {
    for _ in 0..count {
        wakes.recv_timeout(std::time::Duration::from_secs(60)).expect("the background work finished and woke the window");
    }
}

fn touring(window: [f32; 2]) -> State {
    let mut s = State::blank();
    s.ui.window_size = window;
    s.install(open::open(Path::new(pic_project()), s.look(), None).unwrap());
    s.begin_tour().expect("the practice board opens");
    s
}

fn seat(s: &mut State, scale: f64, docked: bool) {
    let (closed, open) = s.tour_slots();
    let [width, height] = if docked { open } else { closed };
    for index in [BOARD, SHEET] {
        s.canvases[index].pixels_per_point = scale;
        s.canvases[index].set_viewport([width, height]);
    }
}

#[test]
fn the_wire_ends_and_the_pads_share_one_screen_position_within_a_physical_pixel_at_every_scale() {
    for window in [[1440.0, 900.0], [960.0, 640.0]] {
        let mut s = touring(window);
        for scale in [1.0, 1.5, 2.0] {
            for docked in [false, true] {
                seat(&mut s, scale, docked);
                let [r1, d1] = s.tour_drift().unwrap();
                assert!(r1 <= 1.0 && d1 <= 1.0, "window {window:?} scale {scale} docked {docked}: drift {r1} and {d1} physical pixels");
            }
        }
    }
}

fn settle(s: &mut State) {
    if s.split.on {
        crate::shell::workspace::split::pane_viewports(s);
        return;
    }
    let [_, _, width, height] = Frame::of(s, s.ui.window_size).free();
    for index in [BOARD, SHEET] {
        s.canvases[index].set_viewport([f64::from(width), f64::from(height)]);
    }
}

fn on_window(s: &State, at: [f64; 2]) -> [f64; 2] {
    let [x, y, ..] = Frame::of(s, s.ui.window_size).free();
    let on_board = screen_of(&s.canvases[BOARD], at);
    [on_board[0] + f64::from(x), on_board[1] + f64::from(y)]
}

#[test]
fn opening_checks_through_the_dock_keeps_the_extent_in_the_free_slot_and_at_1440_the_pads_in_place() {
    for window in [[1440.0, 900.0], [960.0, 640.0]] {
        let mut s = touring(window);
        settle(&mut s);
        s.set_view(View::Board);
        settle(&mut s);
        let anchors = s.tour.as_ref().unwrap().anchors.clone();
        let before = [on_window(&s, anchors.board[0]), on_window(&s, anchors.board[1])];
        let free_x = Frame::of(&s, window).free()[0];
        dock::toggle_checks(&mut s);
        let [x, y, width, height] = Frame::of(&s, window).free();
        assert_eq!(x, free_x, "window {window:?}: the free slot's left edge moved when Checks opened");
        let (board, sheet) = s.tour_extents().unwrap();
        let extent = union_extent(&anchors, board, sheet);
        let from = on_window(&s, [extent[0], extent[1]]);
        let to = on_window(&s, [extent[2], extent[3]]);
        assert!(
            from[0] >= f64::from(x) && from[1] >= f64::from(y) && to[0] <= f64::from(x + width) && to[1] <= f64::from(y + height),
            "window {window:?}: extent {from:?} {to:?} leaves the free slot {:?}",
            [x, y, width, height]
        );
        let after = [on_window(&s, anchors.board[0]), on_window(&s, anchors.board[1])];
        {
            for (a, b) in before.iter().zip(after.iter()) {
                assert!((a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01, "a pad moved from {a:?} to {b:?} at {window:?}");
            }
        }
    }
}

#[test]
fn leaving_the_tour_gives_back_the_board_the_view_and_the_docks_that_were_open() {
    let mut s = State::blank();
    s.ui.window_size = [1440.0, 900.0];
    s.install(open::open(Path::new(pic_project()), s.look(), None).unwrap());
    s.set_view(View::Schematic);
    let project = s.doc.project.clone();
    assert!(!dock::checks_open(&s));
    s.begin_tour().expect("the practice board opens");
    assert_ne!(s.doc.project, project);
    dock::toggle_checks(&mut s);
    s.set_view(View::Board);
    s.leave_tour();
    assert!(s.tour.is_none());
    assert_eq!(s.doc.project, project);
    assert_eq!(s.ui.view, View::Schematic);
    assert!(!dock::checks_open(&s));
}

fn witness(s: &State) -> String {
    let canvases: Vec<String> = [BOARD, SHEET]
        .iter()
        .map(|&index| {
            let canvas = &s.canvases[index];
            format!("{:?} {} {} {:?} {} {}", canvas.center, canvas.points_per_nm, canvas.pixels_per_point, canvas.viewport(), canvas.fitted, canvas.pinned())
        })
        .collect();
    let mut selected: Vec<String> = s.selected.iter().map(|id| format!("{id:?}")).collect();
    selected.sort();
    format!(
        "{:?}|{:?}|{:?}|{canvases:?}|{selected:?}|{:?}|{}|{}|{}|{}|{}",
        s.ui.view,
        *s.ui.docks,
        s.ui.dock_offsets,
        s.ui.hover,
        s.manager.shown,
        s.ui.panels,
        s.workspace.active(),
        s.workspace.count(),
        s.split.on
    )
}

#[test]
fn leaving_the_tour_after_practice_restores_the_camera_docks_offsets_and_selection_exactly() {
    for window in [[1440.0, 900.0], [960.0, 640.0]] {
        let mut s = State::blank();
        s.ui.window_size = window;
        s.install(open::open(Path::new(pic_project()), s.look(), None).unwrap());
        s.set_view(View::Board);
        settle(&mut s);
        crate::shell::workspace::split::toggle(&mut s);
        assert!(s.split.on);
        dock::toggle_checks(&mut s);
        settle(&mut s);
        let center = s.canvases[BOARD].center;
        s.canvases[BOARD].center = [center[0] + 3_100_000.0, center[1] - 1_700_000.0];
        s.canvases[BOARD].pixels_per_point = 2.0;
        let before = witness(&s);
        s.begin_tour().expect("the practice board opens");
        settle(&mut s);
        dock::toggle_checks(&mut s);
        s.set_view(View::Board);
        settle(&mut s);
        s.leave_tour();
        assert_eq!(witness(&s), before, "window {window:?}");
        let [_, _, width, _] = Frame::of(&s, window).free();
        assert!(!crate::shell::workspace::split::showing_both(&s) || s.canvases[BOARD].viewport()[0] < f64::from(width) * 0.75, "window {window:?}: the board pane is a half of the free slot, not the whole slot of the practice board");
    }
}

#[test]
fn the_link_is_open_only_for_an_edge_between_both_practice_pads_and_joined_only_when_the_net_reports_it_whole() {
    let ids = ["pad-r1".to_owned(), "pad-d1".to_owned()];
    let edge = |a: &str, b: &str| json!({ "edges": [{ "source": { "id": a }, "target": { "id": b } }] });
    let net = |pads: u64, unconnected: u64| Some(json!({ "nets": [{ "name": NET, "pads": pads, "unconnected": unconnected }] }));
    assert_eq!(link_of(&ids, Some(&edge("pad-d1", "pad-r1")), || None), Link::Open);
    assert_eq!(link_of(&ids, Some(&edge("pad-r1", "pad-j1")), || net(2, 0)), Link::Unknown);
    assert_eq!(link_of(&ids, Some(&json!({ "edges": [] })), || net(2, 0)), Link::Joined);
    assert_eq!(link_of(&ids, Some(&json!({ "edges": [] })), || net(2, 1)), Link::Unknown);
    assert_eq!(link_of(&ids, Some(&json!({ "edges": [] })), || net(1, 0)), Link::Unknown);
    assert_eq!(link_of(&ids, Some(&json!({ "edges": [] })), || None), Link::Unknown);
    assert_eq!(link_of(&ids, None, || net(2, 0)), Link::Unknown);
}

#[test]
fn starting_the_tour_is_refused_while_a_tool_runs_and_leaves_the_board_untouched() {
    let mut s = State::blank();
    s.ui.window_size = [1440.0, 900.0];
    s.install(open::open(Path::new(pic_project()), s.look(), None).unwrap());
    let project = s.doc.project.clone();
    s.tools.active = Some(crate::shell::tools::Active::Delete);
    let refused = s.begin_tour().expect_err("a running tool refuses the tour");
    assert!(refused.contains("tool"), "{refused}");
    assert!(s.tour.is_none());
    assert_eq!(s.doc.project, project);
    assert!(s.tools.active.is_some());
}

#[test]
fn the_reveal_plays_for_a_pointer_start_and_is_cut_for_reduced_motion_and_for_a_keyboard_start() {
    let mut s = touring([1440.0, 900.0]);
    let shown = |s: &mut State, by_keys: bool| {
        s.set_view(View::Schematic);
        s.tour_show_board(by_keys);
        s.tour.as_mut().unwrap().reveal.take().is_some()
    };
    s.canvases[BOARD].drawn_whole = false;
    assert!(!shown(&mut s, false), "a surface that is not warm cuts");
    s.canvases[BOARD].drawn_whole = true;
    s.ui.habits.smooth_motion = false;
    assert!(!shown(&mut s, false), "disabled smooth navigation cuts");
    s.ui.habits.smooth_motion = true;
    crate::theme::motion::set_reduced(true);
    assert!(!shown(&mut s, false), "reduced motion cuts");
    crate::theme::motion::set_reduced(false);
    assert!(!shown(&mut s, true), "a keyboard start cuts");
    assert!(shown(&mut s, false), "a pointer start on a warm surface plays");
    assert!(!shown(&mut s, false), "the reveal plays once per run");
}

#[test]
fn the_dock_opens_in_the_poll_that_ends_the_reveal_and_not_while_it_plays() {
    let mut s = touring([1440.0, 900.0]);
    s.ui.panels = true;
    s.canvases[BOARD].drawn_whole = true;
    s.set_view(View::Schematic);
    s.tour_show_board(false);
    assert!(s.tour_revealing(), "the reveal plays");
    let tx = &mut rune::Tx::default();
    let start = 10.0;
    for step in 0..6 {
        super::poll(&mut s, start + 0.05 * f64::from(step), tx);
        assert!(!dock::checks_open(&s), "the dock waits for the reveal");
    }
    super::poll(&mut s, start + f64::from(crate::theme::motion::TOUR_REVEAL_SECS), tx);
    assert!(dock::checks_open(&s), "the poll that ends the reveal opens the dock without another event");
    assert!(!s.tour_revealing(), "the reveal is over");
}

fn checked(s: &mut State) {
    s.run_drc();
    s.wait_for_check();
    s.tour_observe();
}

fn repaired(s: &mut State) {
    s.tour_route_from_r1(true);
    s.tour_preview_to_d1();
    assert!(s.tour_preview_ready(), "the head reached D1, pad 2");
    s.tour_connect_to_d1();
    super::poll(s, 2.0, &mut rune::Tx::default());
}

fn lamp_board(window: [f32; 2]) -> State {
    let mut s = touring(window);
    s.set_view(View::Board);
    s
}

#[test]
fn the_tour_is_done_only_after_the_expected_finding_a_repair_at_a_newer_revision_joined_copper_and_a_fresh_zero_check() {
    use super::facts::{Check, Note};
    use super::view::{Phase, phase};
    let mut s = lamp_board([1440.0, 900.0]);
    assert_eq!(s.tour_route_refusal(), Some(Note::CheckFirst));
    let pads = s.tour.as_ref().unwrap().anchors.pads;
    assert!(!super::facts::copper_joins(s.engine.as_ref().unwrap(), &pads), "no copper joins the pads before the repair");
    checked(&mut s);
    let facts = s.tour_facts().unwrap();
    assert!(facts.expected && matches!(facts.check, Check::Fresh { errors: 1, .. }), "the finding between R1 pad 2 and D1 pad 2 is the one that was expected: {facts:?}");
    assert_eq!(phase(&s), Phase::Locate);
    assert_eq!(s.tour_route_refusal(), None);
    repaired(&mut s);
    let facts = s.tour_facts().unwrap();
    assert_eq!((facts.link, facts.seen), (Link::Joined, true), "the repair is at a newer revision than the finding");
    assert!(super::facts::copper_joins(s.engine.as_ref().unwrap(), &pads));
    assert_eq!(phase(&s), Phase::Prove, "the old result is stale");
    checked(&mut s);
    assert_eq!(phase(&s), Phase::Done);
    s.tour.as_mut().unwrap().found = None;
    assert_eq!(phase(&s), Phase::Unexpected, "a joined net whose gap was never seen is not done");
}

#[test]
fn a_net_the_engine_calls_joined_is_not_the_repair_unless_the_copper_ends_on_the_two_expected_pad_centres() {
    use super::view::{Phase, phase};
    let mut s = lamp_board([1440.0, 900.0]);
    checked(&mut s);
    let pads = s.tour.as_ref().unwrap().anchors.pads;
    let (from, to) = {
        let design = s.engine.as_ref().unwrap().design();
        let pad = |id| design.pcb().footprints.iter().flat_map(|footprint| footprint.pads.iter()).find(|pad| pad.uuid == id).unwrap().pos;
        (pad(pads[0]), pad(pads[1]))
    };
    s.engine_call(kelvin_engine::core::Call { command: "board.add_track".into(), args: json!({ "layer": "F.Cu", "start": [from.x, from.y], "end": [to.x + 100_000, to.y] }) });
    let engine = s.engine.as_ref().unwrap();
    let nets = engine.query("board.nets", &json!({})).unwrap();
    let net = nets["nets"].as_array().unwrap().iter().find(|net| net["name"] == NET).unwrap();
    assert_eq!(net["unconnected"].as_u64(), Some(0), "the engine counts a track that ends inside D1 pad 2 as joined: {net}");
    assert!(!super::facts::copper_joins(engine, &pads));
    assert_eq!(s.tour_facts().unwrap().link, Link::Unknown);
    assert_ne!(phase(&s), Phase::Prove);
}

#[test]
fn the_practice_board_has_its_own_display_preferences_and_writes_none_of_them_back() {
    let folder = crate::test_ref::scratch("tour-prefs");
    let mut s = State::blank();
    s.ui.window_size = [1440.0, 900.0];
    s.ui.pcbnew.pcb_display_ratsnest_global = false;
    s.ui.pcbnew.pcb_display_pad_numbers = false;
    s.install(open::open(Path::new(pic_project()), s.look(), None).unwrap());
    s.begin_tour().expect("the practice board opens");
    assert!(s.ui.pcbnew.pcb_display_ratsnest_global, "the thin line the lesson is about is shown whatever the person chose");
    assert!(crate::dialogs::practice());
    s.toggle_ratsnest();
    assert!(s.ui.pcbnew.pcb_display_ratsnest_global, "the sidebar cannot hide the teaching geometry");
    crate::kelvin_json::update(&folder, |settings| settings["practice"] = json!(true)).unwrap();
    assert!(!folder.join("kelvin.json").exists(), "nothing is saved while the practice board is open");
    s.leave_tour();
    assert!(!crate::dialogs::practice());
    assert!(!s.ui.pcbnew.pcb_display_ratsnest_global && !s.ui.pcbnew.pcb_display_pad_numbers, "the person's own preferences are back");
    crate::kelvin_json::update(&folder, |settings| settings["practice"] = json!(true)).unwrap();
    assert!(folder.join("kelvin.json").exists(), "saving works again after the tour");
    let _ = std::fs::remove_dir_all(&folder);
}

fn files_below(folder: &Path) -> usize {
    std::fs::read_dir(folder).map_or(0, |entries| entries.flatten().map(|entry| if entry.path().is_dir() { files_below(&entry.path()) } else { 1 }).sum())
}

#[test]
fn the_sidebar_cannot_write_a_colour_theme_while_the_practice_board_is_open() {
    const CHILD: &str = "KELVIN_TOUR_THEME_FOLDER";
    if let Some(config) = std::env::var_os(CHILD).map(std::path::PathBuf::from) {
        let mut s = touring([1440.0, 900.0]);
        s.new_color_theme();
        assert_eq!(files_below(&config), 0, "no theme file is written in the practice");
        s.leave_tour();
        s.new_color_theme();
        assert!(files_below(&config) > 0, "the same call writes the theme after the tour");
        return;
    }
    let config = crate::test_ref::scratch("tour-theme");
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "shell::tour::tests::the_sidebar_cannot_write_a_colour_theme_while_the_practice_board_is_open"])
        .env(CHILD, &config)
        .env("KICAD_CONFIG_HOME", &config)
        .output()
        .expect("the child test run starts");
    let report = String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr);
    let _ = std::fs::remove_dir_all(&config);
    assert!(output.status.success() && report.contains("1 passed"), "the child run proves it: {report}");
}

#[test]
fn the_sidebar_cannot_hide_the_teaching_line_or_save_a_preference_and_every_disclosure_comes_back_after_the_tour() {
    const CHILD: &str = "KELVIN_TOUR_SIDEBAR_FOLDER";
    if let Some(config) = std::env::var_os(CHILD).map(std::path::PathBuf::from) {
        crate::dialogs::persist_in_tests();
        let mut s = State::blank();
        s.ui.window_size = [1440.0, 900.0];
        s.install(open::open(Path::new(pic_project()), s.look(), None).unwrap());
        let before_tour = s.disclosures();
        s.begin_tour().expect("the practice board opens");
        s.set_view(View::Board);
        let written = files_below(&config);
        crate::shell::layers_panel::nets::pick_ratsnest(&mut s, 2);
        s.set_view(View::Board);
        s.cycle_ratsnest_mode();
        s.set_global_ratsnest(false);
        assert!(s.ui.pcbnew.pcb_display_ratsnest_global, "no control of the sidebar hides the thin line");
        assert_eq!(files_below(&config), written, "the practice board saves no preference");
        let flipped = s.disclosures().map(|open| !open);
        s.disclose(flipped);
        s.leave_tour();
        assert_eq!(s.disclosures(), before_tour, "the sections the person had open or closed are as they were");
        s.set_global_ratsnest(false);
        assert!(files_below(&config) > written, "the same call saves after the tour");
        return;
    }
    let config = crate::test_ref::scratch("tour-sidebar");
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "shell::tour::tests::the_sidebar_cannot_hide_the_teaching_line_or_save_a_preference_and_every_disclosure_comes_back_after_the_tour"])
        .env(CHILD, &config)
        .env("KICAD_CONFIG_HOME", &config)
        .output()
        .expect("the child test run starts");
    let report = String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr);
    let _ = std::fs::remove_dir_all(&config);
    assert!(output.status.success() && report.contains("1 passed"), "the child run proves it: {report}");
}

#[test]
fn the_practice_board_makes_no_first_save_backup_in_either_format_and_an_ordinary_project_does() {
    const CHILD: &str = "KELVIN_TOUR_BACKUP_FORMAT";
    if let Some(format) = std::env::var_os(CHILD) {
        let settings = std::path::PathBuf::from(std::env::var_os("KICAD_CONFIG_HOME").unwrap()).join("10.0");
        let before = files_below(&settings);
        let mut s = touring([1440.0, 900.0]);
        let engine = s.engine.as_mut().unwrap();
        engine.backup_before_first_save().unwrap();
        engine.start_first_save_backup(|| {});
        engine.wait_for_first_save_backup();
        assert_eq!(files_below(&settings), before, "format {format:?}: the practice board leaves nothing in the person's settings folder");
        s.leave_tour();
        let copy = crate::test_ref::demo_for("tour-backup", "pic_programmer/pic_programmer.kicad_pro");
        let mut ordinary = State::blank();
        ordinary.install(open::open(Path::new(copy), ordinary.look(), None).unwrap());
        ordinary.engine.as_mut().unwrap().backup_before_first_save().unwrap();
        assert!(files_below(&settings) > before, "format {format:?}: an ordinary project does make its backup there");
        return;
    }
    for format in ["1", "0"] {
        let config = crate::test_ref::scratch("tour-backup-settings");
        std::fs::create_dir_all(config.join("10.0")).unwrap();
        std::fs::write(config.join("10.0").join("kicad_common.json"), format!(r#"{{"auto_backup": {{"enabled": true, "format": {format}, "location": 1}}}}"#)).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "shell::tour::tests::the_practice_board_makes_no_first_save_backup_in_either_format_and_an_ordinary_project_does"])
            .env(CHILD, format)
            .env("KICAD_CONFIG_HOME", &config)
            .output()
            .expect("the child test run starts");
        let report = String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr);
        let _ = std::fs::remove_dir_all(&config);
        assert!(output.status.success() && report.contains("1 passed"), "the child run proves it: {report}");
    }
}

#[test]
fn a_tour_outcome_reaches_the_real_settings_after_restoration_and_the_next_launch_does_not_invite_again() {
    const CHILD: &str = "KELVIN_TOUR_OUTCOME";
    if let Some(how) = std::env::var_os(CHILD) {
        crate::dialogs::persist_in_tests();
        let invited = || {
            let mut fresh = State::blank();
            fresh.install(open::open(Path::new(pic_project()), fresh.look(), None).unwrap());
            super::entry::arm_invitation(&mut fresh);
            fresh.tour_entry.is_some()
        };
        assert!(invited(), "a person with no outcome is invited");
        let mut s = lamp_board([1440.0, 900.0]);
        if how == "finished" {
            checked(&mut s);
            repaired(&mut s);
            checked(&mut s);
            super::poll(&mut s, 3.0, &mut rune::Tx::default());
        }
        assert!(crate::ledger::read().hints.is_empty(), "nothing is saved while the practice board is open");
        s.leave_tour();
        let hints = crate::ledger::read().hints;
        let acted = |id: &str| hints.get(id).map_or(0, |counts| counts.acted);
        assert_eq!((acted("tour"), acted("tour-completed"), acted("tour-skipped")), (1, u64::from(how == "finished"), u64::from(how != "finished")), "{hints:?}");
        assert!(!invited(), "the next launch does not invite again");
        return;
    }
    for how in ["left", "finished"] {
        let config = crate::test_ref::scratch("tour-outcome");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "shell::tour::tests::a_tour_outcome_reaches_the_real_settings_after_restoration_and_the_next_launch_does_not_invite_again"])
            .env(CHILD, how)
            .env("KICAD_CONFIG_HOME", &config)
            .output()
            .expect("the child test run starts");
        let report = String::from_utf8_lossy(&output.stdout).into_owned() + &String::from_utf8_lossy(&output.stderr);
        let _ = std::fs::remove_dir_all(&config);
        assert!(output.status.success() && report.contains("1 passed"), "{how}: the child run proves it: {report}");
    }
}

#[test]
fn an_open_that_completes_late_during_the_practice_runs_no_teardown_not_while_a_check_runs_and_not_after_a_committed_repair() {
    let other = std::path::PathBuf::from(crate::test_ref::demo_for("late-open", "ecc83/ecc83-pp.kicad_pro"));
    let mut s = lamp_board([1440.0, 900.0]);
    let recent = s.manager.recent.len();
    s.run_drc();
    assert!(s.checks.running.is_some());
    crate::project_manager::open_prepared(&mut s, other.clone(), false);
    assert!(s.checks.running.is_some(), "the running check was not cancelled");
    assert!(!s.confirm.is_open() && s.manager.files.is_none() && s.tour.is_some());
    s.wait_for_check();
    s.tour_observe();
    repaired(&mut s);
    assert!(s.unsaved_project(), "the practice board holds a committed repair");
    crate::project_manager::open_prepared(&mut s, other.clone(), false);
    crate::project_manager::open(&mut s, &other, false);
    assert!(!s.confirm.is_open(), "no question about saving the practice board opens");
    assert_eq!((s.doc.project.as_str(), s.manager.recent.len(), s.manager.files.is_none()), ("lamp", recent, true), "the practice board is as it was, nothing was saved, locked or remembered");
    assert!(s.unsaved_project(), "the repair is still unsaved");
}

#[test]
fn hiding_errors_in_the_checks_list_does_not_hide_the_finding_from_the_lesson() {
    use super::view::{Phase, phase};
    let mut s = lamp_board([1440.0, 900.0]);
    s.toggle_severity(kelvin_engine::jobs::RPT_SEVERITY_ERROR);
    checked(&mut s);
    assert!(s.doc.violations.is_empty(), "the list shows no error");
    assert!(s.tour_facts().unwrap().expected, "the finding comes from the whole result of the check");
    assert_eq!(phase(&s), Phase::Locate);
    assert_eq!(s.tour_route_refusal(), None);
}

#[test]
fn a_check_that_ends_after_leave_changes_nothing_and_a_replayed_tour_starts_unchecked() {
    use super::facts::Check;
    let mut s = lamp_board([1440.0, 900.0]);
    let wakes = wakes_of(&mut s, State::run_drc);
    assert!(s.checks.running.is_some());
    s.leave_tour();
    let origin_ran = *s.checks.ran_at;
    await_wakes(&wakes, 1);
    s.take_check(&mut rune::Tx::default());
    assert!(s.checks.running.is_none() && s.checks.drc.is_none() && *s.checks.ran_at == origin_ran, "the late result of the practice board did not reach the original project");
    s.begin_tour().expect("the tour replays");
    assert_eq!(s.tour_facts().unwrap().check, Check::Never);
}

#[test]
fn a_keyboard_start_keeps_the_routing_head_on_r1_until_a_real_pointer_movement() {
    use crate::shell::tools::route;
    let mut s = lamp_board([1440.0, 900.0]);
    s.ui.pointer = Some([10.0, 10.0]);
    s.tour_route_from_r1(true);
    let [r1, _] = s.tour_pads().unwrap();
    assert!(!route::moved(&mut s, [10.0, 10.0], rune::Mods::default()) && !route::moved(&mut s, [12.0, 11.0], rune::Mods::default()), "an idle cursor does not move the head");
    assert!(route::tour_head_at(&s, r1), "the head stays on R1, pad 2");
    s.tour_preview_to_d1();
    assert!(s.tour_preview_ready());
    route::moved(&mut s, [11.0, 10.0], rune::Mods::default());
    assert!(s.tour_preview_ready(), "the idle cursor does not take the preview away from D1");
    assert!(route::moved(&mut s, [300.0, 300.0], rune::Mods::default()), "a real pointer movement takes the head");
    assert!(s.tour.as_ref().unwrap().keys.is_none());
}

#[test]
fn the_practice_board_takes_no_grid_change_and_no_edit_from_outside() {
    use crate::shell::palette::menu::{Pick, pick};
    let mut s = lamp_board([1440.0, 900.0]);
    let slot = crate::shell::grid_slot(View::Board);
    let (before, count) = (s.ui.grid[slot], s.ui.grids[slot].len());
    assert!(count > 1);
    pick(&mut s, &Pick::Grid((before + 1) % count), &mut rune::Tx::default());
    assert_eq!(s.ui.grid[slot], before, "the grid is the person's, not the practice board's");
    let revision = s.engine.as_ref().unwrap().revision();
    let id = s.engine.as_ref().unwrap().design().pcb().footprints[0].uuid;
    s.stage_api_call(1, "plugin", kelvin_engine::core::Call { command: "item.delete".into(), args: json!({ "ids": [id.to_string()] }) });
    assert_eq!(s.engine.as_ref().unwrap().revision(), revision, "an outside client cannot edit the practice board");
    let selected = s.selected.clone();
    s.run_app_request(kelvin_engine::core::AppRequest::MoveItems { ids: vec![id], client: "plugin".to_owned(), connection: 1 });
    assert_eq!(s.selected, selected, "an outside client cannot select on the practice board");
}

#[test]
fn an_ordinary_project_is_never_highlighted_or_touched_by_the_tour_poll_and_new_tabs_still_settle() {
    let scratch = super::lamp::extract().unwrap();
    let mut s = State::blank();
    s.install(open::open(&scratch.project(), s.look(), None).unwrap());
    assert!(s.tour.is_none());
    super::poll(&mut s, 1.0, &mut rune::Tx::default());
    assert!(s.net.is_none(), "the idle poll highlighted a net of an ordinary project");
    s.ui.pointer = Some([5.0, 5.0]);
    crate::shell::workspace::new_tab(&mut s);
    assert!(s.ui.pointer.is_none(), "a new tab settles the tab that it leaves");
}

#[test]
fn both_route_entrances_keep_their_start_while_the_router_loads_and_the_route_begins_when_it_answers() {
    use crate::shell::palette::menu::{Pick, pick};
    use crate::shell::tools::route;
    for by_menu in [false, true] {
        let mut s = lamp_board([1440.0, 900.0]);
        checked(&mut s);
        s.waker = Some(std::sync::Arc::new(|| {}));
        let [r1, _] = s.tour_pads().unwrap();
        if by_menu {
            let pad = s.tour.as_ref().unwrap().anchors.pads[0];
            pick(&mut s, &Pick::RoutePad(pad), &mut rune::Tx::default());
        } else {
            s.tour_route_from_r1(false);
        }
        assert!(s.tools.active.is_some(), "the start was kept while the router thread loads, menu: {by_menu}");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !route::tour_head_at(&s, r1) {
            if !route::take_moved(&mut s) {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            assert!(std::time::Instant::now() < deadline && s.tools.active.is_some(), "the route begins on R1 when the router answers, menu: {by_menu}");
        }
    }
}

#[test]
fn the_two_reference_designators_keep_full_emphasis_beside_the_highlighted_net() {
    let mut s = lamp_board([1440.0, 900.0]);
    s.emphasize();
    let count = |s: &State| s.pcb.as_ref().unwrap().highlighted_count();
    let with = count(&s);
    let net = s.net.expect("the practice net is highlighted");
    let scene = &mut s.canvases[BOARD].scene;
    let pcb = s.pcb.as_mut().unwrap();
    pcb.keep_references_of(&[]);
    pcb.emphasize(scene, &std::collections::HashSet::new(), &[net], true);
    let without = pcb.highlighted_count();
    assert_eq!(with - without, 2, "R1 and D1 keep their silkscreen reference at full strength");
}

#[test]
fn tour_agent_bar_never_starts_a_process_and_review_keeps_each_segment_identifiable_until_accept() {
    for with_project in [true, false] {
        let mut s = State::blank();
        s.ui.window_size = [1440.0, 900.0];
        if with_project {
            s.install(open::open(Path::new(pic_project()), s.look(), None).unwrap());
        }
        s.ui.palette_open = true;
        s.ui.query.text = "take the tour".into();
        s.ui.palette_index = 0;
        crate::shell::palette::activate(&mut s, &mut rune::Tx::default());
        assert!(s.tour.is_some(), "with_project: {with_project}");
        assert!(!s.ui.palette_open);
        assert!(s.agents.proposing.is_none() && s.agents.pending.is_none());
        s.run(crate::shell::keymap::Action::AgentBar);
        assert!(s.agent_bar.open, "the normal shortcut must open the local example");
        assert!(s.agent_bar.running.is_none() && s.agents.sessions.is_empty());
        assert!(!crate::ai_switch::on(&s), "live agents stay disconnected");
        super::review_example(&mut s, &mut rune::Tx::default());
        assert!(!s.agent_bar.open && s.agent_bar.running.is_none());
        assert_eq!(s.ui.view, View::Board);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while s.agents.ghost.is_none() && std::time::Instant::now() < deadline {
            s.agent_events();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let ghost = s.agents.ghost.as_ref().expect("the tour previews the route without a connected agent");
        let owners = ghost.owners.as_ref().expect("each edit must highlight its own copper");
        assert_eq!(owners.len(), 3);
        let tracks: std::collections::HashSet<_> = owners.iter().flatten().copied().collect();
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks, ghost.ids.added.iter().copied().collect());
        assert!(s.agents.sessions.is_empty());
        assert_eq!(s.tour_copper(), (0, 0));
        s.run(crate::shell::keymap::Action::AcceptProposal);
        assert_eq!(s.tour_copper(), (3, 15_330_256));
        s.run(crate::shell::keymap::Action::Undo);
        assert_eq!(s.tour_copper(), (0, 0));
        s.leave_tour();
        assert_eq!(s.engine.is_some(), with_project);
    }
}

#[test]
fn the_frame_that_enters_the_tour_asks_for_a_rebuild() {
    let mut s = State::blank();
    s.ui.window_size = [1440.0, 900.0];
    s.install(open::open(Path::new(pic_project()), s.look(), None).unwrap());
    s.tour_entry = Some(super::Entry::At(0.0));
    assert!(super::poll(&mut s, 1.0, &mut rune::Tx::default()) && s.tour.is_some(), "the chrome of the tour is built in the frame that enters it");
}

#[test]
fn a_preview_track_stops_at_the_rim_of_the_pads_it_joins_and_nothing_is_drawn_inside_a_pad() {
    use super::pad::trim_into;
    let discs = [(V2::new(0, 0), 1_000_000), (V2::new(10_000_000, 0), 1_000_000)];
    assert_eq!(trim_into(&[V2::new(0, 0), V2::new(10_000_000, 0)], &discs), vec![V2::new(1_000_000, 0), V2::new(9_000_000, 0)], "both ends stop at the rim");
    assert_eq!(
        trim_into(&[V2::new(0, 0), V2::new(5_000_000, 0), V2::new(5_000_000, 3_000_000), V2::new(10_000_000, 0)], &discs[..1]),
        vec![V2::new(1_000_000, 0), V2::new(5_000_000, 0), V2::new(5_000_000, 3_000_000), V2::new(10_000_000, 0)],
        "a bend keeps its corner"
    );
    assert_eq!(trim_into(&[V2::new(200_000, 0), V2::new(600_000, 100_000)], &discs), Vec::<V2>::new(), "a track that is inside one pad is not drawn");
    assert_eq!(trim_into(&[V2::new(3_000_000, 0), V2::new(6_000_000, 0)], &discs), vec![V2::new(3_000_000, 0), V2::new(6_000_000, 0)], "a track outside the pads is untouched");
}

#[test]
fn the_two_anchor_pads_are_discs_around_their_own_centres_and_the_snapped_pointer_finds_them() {
    let s = lamp_board([1440.0, 900.0]);
    let discs = s.tour_pad_discs();
    let [r1, d1] = s.tour_pads().unwrap();
    assert_eq!(discs.len(), 2);
    assert_eq!((discs[0].0, discs[1].0), (r1, d1));
    let board = &s.engine.as_ref().unwrap().design().board.as_ref().unwrap().1;
    let half_of_the_narrow_side: Vec<i64> = s
        .tour
        .as_ref()
        .unwrap()
        .anchors
        .pads
        .iter()
        .map(|id| {
            let size = board.footprints.iter().flat_map(|footprint| footprint.pads.iter()).find(|pad| pad.uuid == *id).unwrap().size(kelvin_engine::pcb::layer::F_CU);
            i64::from(size.x.min(size.y)) / 2
        })
        .collect();
    assert_eq!(discs.iter().map(|disc| disc.1).collect::<Vec<_>>(), half_of_the_narrow_side, "a pad disc is as wide as the pad is on its narrow side");
    assert_eq!(s.tour_disc_at(d1).map(|disc| disc.0), Some(d1));
    assert_eq!(s.tour_disc_at(V2::new(d1.x + 3_000_000, d1.y + 3_000_000)), None);
}

#[test]
fn searching_for_a_part_or_a_net_in_the_practice_board_selects_it_without_moving_the_camera_or_changing_the_task() {
    use super::view::{Phase, phase};
    let mut s = lamp_board([1440.0, 900.0]);
    let camera = (s.canvases[BOARD].center, s.canvases[BOARD].points_per_nm);
    s.ui.palette_open = true;
    s.ui.query.text = "R1".into();
    let parts = crate::shell::palette::search(&s);
    let hit = parts.iter().find(|group| group.title == "Parts").and_then(|group| group.hits.first()).expect("R1 is found as a part");
    assert!(hit.label.starts_with("R1"), "{}", hit.label);
    s.ui.palette_index = crate::shell::palette::hits(&s).iter().position(|candidate| candidate.label == hit.label).expect("the row is listed");
    crate::shell::palette::activate(&mut s, &mut rune::Tx::default());
    assert!(s.tour.is_some() && !s.selected.is_empty(), "R1 is selected and the tour goes on");
    assert_eq!((s.canvases[BOARD].center, s.canvases[BOARD].points_per_nm), camera, "the practice view did not move");
    assert!(s.cross_flash.is_none() && !s.probe_other, "no cross-probe flash makes the selected part blink in the lesson");
    assert_eq!(phase(&s), Phase::Search, "the task that was outstanding is still outstanding");
    s.tour_highlight();
    let lesson = s.net;
    s.set_selection(Default::default());
    let other = s.doc.nets.iter().find(|net| net.code > 0 && Some(net.code) != lesson).map(|net| net.name.clone()).expect("the board has another net");
    s.ui.palette_open = true;
    s.ui.query.text = format!("#{other}");
    let nets = crate::shell::palette::search(&s);
    let hit = nets.iter().find(|group| group.title == "Nets").and_then(|group| group.hits.first()).expect("the other net is found");
    s.ui.palette_index = crate::shell::palette::hits(&s).iter().position(|candidate| candidate.label == hit.label).expect("the net row is listed");
    crate::shell::palette::activate(&mut s, &mut rune::Tx::default());
    assert!(!s.selected.is_empty() && s.tour.is_some(), "the pads of the net are selected and the tour goes on");
    assert_eq!(s.net, lesson, "the net the lesson highlights stays highlighted");
}

#[test]
fn finishing_is_recorded_as_completed_and_leaving_early_as_skipped_and_never_both() {
    let mut early = lamp_board([1440.0, 900.0]);
    early.leave_tour();
    let log = crate::ledger::RECORDED.with(|log| log.borrow().clone());
    assert!(log.contains(&"tour:Acted".to_owned()) && log.contains(&"tour-skipped:Acted".to_owned()) && !log.contains(&"tour-completed:Acted".to_owned()), "{log:?}");
    let mut s = lamp_board([1440.0, 900.0]);
    crate::ledger::RECORDED.with(|log| log.borrow_mut().clear());
    checked(&mut s);
    repaired(&mut s);
    checked(&mut s);
    super::poll(&mut s, 3.0, &mut rune::Tx::default());
    s.leave_tour();
    let log = crate::ledger::RECORDED.with(|log| log.borrow().clone());
    assert_eq!(log, vec!["tour:Acted".to_owned(), "tour-completed:Acted".to_owned()], "finishing is an outcome of its own and leaving afterwards adds no skip");
}

fn named_origin_files(s: &State) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    fn walk(folder: &Path, files: &mut Vec<(std::path::PathBuf, Vec<u8>)>) {
        let mut entries: Vec<_> = std::fs::read_dir(folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display())).map(|entry| entry.unwrap().path()).collect();
        entries.sort();
        for path in entries {
            let transient = path.extension().is_some_and(|extension| extension == "lck") || path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("_autosave") || name == ".history");
            if path.is_dir() && !transient {
                walk(&path, files);
            } else if !transient {
                let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
                files.push((path, bytes));
            }
        }
    }
    let engines = s.engine.iter().chain(s.workspace.parked().filter_map(|tab| tab.engine.as_ref()));
    let mut folders: Vec<std::path::PathBuf> = engines.filter_map(|engine| engine.project.as_ref().and_then(|project| project.path.parent().map(Path::to_path_buf))).collect();
    folders.sort();
    folders.dedup();
    assert!(!folders.is_empty(), "the witness names at least one project folder");
    let mut files = Vec::new();
    folders.iter().for_each(|folder| walk(folder, &mut files));
    files
}

fn named_origin_witness(s: &State) -> String {
    let engine = s.engine.as_ref().unwrap();
    let mut selected: Vec<String> = s.selected.iter().map(|id| id.to_string()).collect();
    selected.sort();
    let parked: Vec<String> = s.workspace.parked().map(|tab| format!("{}:{}:{}", tab.doc.project, tab.unsaved_work(), tab.engine.as_ref().map_or(0, |engine| engine.undo_depth()))).collect();
    format!(
        "{} {:?} tab {}/{} dirty {} undo {} redo {} revision {} selected {selected:?} pending {} properties {} focus {:?} board {} parked {parked:?}",
        s.doc.project,
        s.manager.project(),
        s.workspace.active(),
        s.workspace.count(),
        s.unsaved_work(),
        engine.undo_depth(),
        engine.can_redo(),
        engine.revision(),
        s.agents.pending.is_some(),
        s.ui.focus_properties,
        s.focus_items,
        s.ui.view == View::Board,
    )
}

#[test]
fn a_finished_circuit_and_a_second_check_give_a_named_dirty_origin_back_exactly_with_its_history_its_files_and_its_other_tabs() {
    use super::view::{Phase, phase};
    let mut s = State::blank();
    s.ui.window_size = [1440.0, 900.0];
    s.install(open::open(Path::new(pic_project()), s.look(), None).unwrap());
    crate::shell::workspace::scenes::tabs(&mut s);
    assert!(crate::shell::workspace::activate(&mut s, 2));
    let footprints: Vec<_> = s.engine.as_ref().unwrap().design().pcb().footprints.iter().map(|footprint| footprint.uuid).collect();
    for id in &footprints[..2] {
        s.engine_call(kelvin_engine::core::Call { command: "item.delete".into(), args: json!({ "ids": [id.to_string()] }) });
    }
    s.engine.as_mut().unwrap().undo().expect("one deletion is undone");
    s.set_selection(std::collections::HashSet::from([footprints[2]]));
    assert!(s.unsaved_work() && s.engine.as_ref().unwrap().can_redo());
    let (before, files) = (named_origin_witness(&s), named_origin_files(&s));
    let name = s.doc.project.clone();
    s.begin_tour().expect("the practice board opens");
    checked(&mut s);
    repaired(&mut s);
    checked(&mut s);
    super::poll(&mut s, 3.0, &mut rune::Tx::default());
    assert_eq!(phase(&s), Phase::Done);
    assert_eq!(s.tour_back_label(), format!("Back to {name}"), "the way back names the project");
    s.leave_tour();
    assert_eq!(named_origin_witness(&s), before, "identity, dirty flags, undo and redo, selection, focus and the other tabs");
    let after = named_origin_files(&s);
    let changed: Vec<_> = files.iter().chain(&after).filter(|file| !(files.contains(file) && after.contains(file))).map(|file| file.0.clone()).collect();
    assert!(changed.is_empty(), "no byte of any project file changed: {changed:?}");
    s.engine.as_mut().unwrap().redo().expect("the undone deletion can still be redone");
}

#[test]
fn closing_checks_does_not_strand_the_next_instruction_because_the_prove_step_opens_them_again() {
    use super::view::{Phase, phase};
    let mut s = lamp_board([1440.0, 900.0]);
    s.ui.panels = true;
    checked(&mut s);
    super::poll(&mut s, 1.0, &mut rune::Tx::default());
    assert!(dock::checks_open(&s), "the tour opens Checks for the first check");
    dock::toggle_checks(&mut s);
    assert!(!dock::checks_open(&s), "the person closed Checks");
    repaired(&mut s);
    super::poll(&mut s, 2.1, &mut rune::Tx::default());
    assert_eq!(phase(&s), Phase::Prove);
    assert!(dock::checks_open(&s), "entering the step that asks for the second check shows where to run it: proving {} view {:?} panels {} phase {:?}", s.tour.as_ref().unwrap().proving, s.ui.view, s.ui.panels, phase(&s));
}

#[test]
fn a_right_click_on_the_wrong_pad_names_that_pad_points_at_the_right_one_and_teaches_the_normal_route() {
    use super::facts::Note;
    let mut s = lamp_board([1440.0, 900.0]);
    checked(&mut s);
    let wrong = {
        let board = &s.engine.as_ref().unwrap().design().board.as_ref().unwrap().1;
        board.footprints.iter().find(|footprint| footprint.reference() == "J1").unwrap().pads.iter().find(|pad| pad.number == "1").unwrap().pos
    };
    assert!(s.tour_slip_ring().is_none());
    s.tour_secondary(crate::shell::tools::screen(&s, wrong), [1440.0, 900.0]);
    assert_eq!(s.tour_noted(), Some(Note::RightClickR1));
    assert_eq!(s.tour.as_ref().unwrap().slip.as_deref(), Some("That is J1, pad 1."), "what was chosen is named");
    assert!(s.tour_slip_ring().is_some(), "the pad to use is ringed");
    assert!(Note::RightClickR1.words().contains("Right-click") && Note::RightClickR1.words().contains("choose Route"));
    let [start, _] = s.tour_pads().unwrap();
    s.tour_secondary(crate::shell::tools::screen(&s, start), [1440.0, 900.0]);
    assert!(s.tour_noted().is_none() && s.tour_slip_ring().is_none(), "the right pad clears the correction");
}

#[test]
fn an_empty_search_in_the_tour_preselects_nothing_and_typing_drc_lists_the_command_first() {
    use crate::shell::keymap::Action;
    use crate::shell::palette::{Target, activate, hits};
    let mut s = lamp_board([1440.0, 900.0]);
    s.ui.palette_open = true;
    s.ui.query.text.clear();
    assert!(hits(&s).is_empty(), "no command is waiting under the cursor of an empty search");
    activate(&mut s, &mut rune::Tx::default());
    assert!(s.checks.running.is_none() && s.checks.drc.is_none(), "Enter in an empty search runs nothing");
    s.ui.query.text = "drc".into();
    assert_eq!(hits(&s).first().map(|hit| &hit.target), Some(&Target::Command(Action::RunDrc)));
}

#[test]
fn the_teaching_ratsnest_line_stops_at_the_rim_of_both_pads_so_the_numerals_stay_clear() {
    let mut s = lamp_board([1440.0, 900.0]);
    assert_eq!(s.pcb.as_ref().unwrap().ratsnest_trim.len(), 2);
    let drawn = s.pcb.as_ref().unwrap().ratsnest_drawn(&s.canvases[BOARD].scene);
    s.pcb.as_mut().unwrap().ratsnest_trim.clear();
    s.apply_board_display();
    let full = s.pcb.as_ref().unwrap().ratsnest_drawn(&s.canvases[BOARD].scene);
    assert_eq!(drawn.len(), full.len());
    assert_ne!(drawn, full, "the line between the pad centres is shorter than the untrimmed one");
}

#[test]
fn the_head_of_a_keyboard_route_over_a_practice_pad_is_marked_by_its_rim_and_no_crosshair_crosses_the_neighbour() {
    let mut rt = crate::shell::layout_tests::runtime(1440.0, 900.0);
    rt.update(|s: &mut State, _| {
        s.install(open::open(Path::new(pic_project()), s.look(), None).unwrap());
        s.manager.shown = false;
        s.begin_tour().expect("the practice board opens");
        s.set_view(View::Board);
        s.tour_route_from_r1(true);
    });
    let keys = |rt: &rune::Runtime<State>| rt.elements().iter().filter_map(|element| element.key.clone()).collect::<Vec<_>>();
    let ready = std::rc::Rc::new(std::cell::Cell::new(false));
    for _ in 0..200 {
        let seen = ready.clone();
        rt.update(move |s: &mut State, _| {
            s.tour_preview_to_d1();
            seen.set(s.tour_preview_ready());
        });
        if ready.get() {
            break;
        }
        rt.frame(0.02);
    }
    assert!(ready.get(), "the preview reached D1");
    rt.frame(0.02);
    let keys = keys(&rt);
    assert!(keys.iter().any(|key| key == "tour-rim"), "the head at pad 2 of D1 is ringed without a pointer");
    assert!(!keys.iter().any(|key| key == "cursor"), "and no crosshair is drawn");
}

#[test]
fn a_pointer_over_a_practice_pad_gets_the_rim_and_no_crosshair_arm_reaches_the_pad_beside_it() {
    let mut rt = crate::shell::layout_tests::runtime(1440.0, 900.0);
    rt.update(|s: &mut State, _| {
        s.install(open::open(Path::new(pic_project()), s.look(), None).unwrap());
        s.manager.shown = false;
        s.begin_tour().expect("the practice board opens");
        s.set_view(View::Board);
        s.tour_route_from_r1(false);
    });
    for _ in 0..40 {
        rt.frame(0.02);
    }
    let at = std::rc::Rc::new(std::cell::Cell::new([0.0_f32; 2]));
    let seen = at.clone();
    rt.update(move |s: &mut State, _| {
        let [_, d1] = s.tour_pads().unwrap();
        let (local, origin) = (crate::shell::tools::screen(s, d1), crate::shell::frame::canvas_origin(s, BOARD));
        seen.set([local[0] + origin[0], local[1] + origin[1]]);
    });
    rt.pointer_move(at.get()[0] - 80.0, at.get()[1]);
    rt.frame(0.02);
    let keys = |rt: &rune::Runtime<State>| rt.elements().iter().filter_map(|element| element.key.clone()).collect::<Vec<_>>();
    assert!(keys(&rt).iter().any(|key| key == "cursor"), "away from the pads the crosshair is drawn");
    rt.pointer_move(at.get()[0], at.get()[1]);
    for _ in 0..60 {
        rt.frame(0.02);
    }
    let over = keys(&rt);
    assert!(over.iter().any(|key| key == "tour-rim") && !over.iter().any(|key| key == "cursor"), "over pad 2 of D1 the rim marks the target and the crosshair is gone: {over:?}");
}

#[test]
fn leaving_the_tour_puts_the_keyboard_focus_on_the_canvas_from_the_button_and_from_escape() {
    let focused = |rt: &rune::Runtime<State>| rt.elements().iter().find(|element| element.focused).and_then(|element| element.key.clone());
    let mut rt = crate::shell::layout_tests::runtime(1440.0, 900.0);
    rt.update(|s: &mut State, _| {
        s.install(open::open(Path::new(pic_project()), s.look(), None).unwrap());
        s.manager.shown = false;
        s.set_view(View::Board);
    });
    for round in 0..2 {
        rt.update(|s: &mut State, _| s.begin_tour().expect("the practice board opens"));
        for _ in 0..10 {
            rt.frame(0.02);
        }
        assert_ne!(focused(&rt).as_deref(), Some("canvas0"), "the practice board takes the focus for its own step");
        if round == 0 {
            let leave = crate::shell::layout_tests::rect_of(&rt, "tour-leave");
            let (x, y) = (leave[0] + leave[2] / 2.0, leave[1] + leave[3] / 2.0);
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        } else {
            rt.key(rune::KeyEvent { key: rune::Key::Escape, mods: rune::Mods::default() });
        }
        for _ in 0..10 {
            rt.frame(0.02);
        }
        assert!(rt.state.tour.is_none(), "the tour is left");
        assert_eq!(focused(&rt).as_deref(), Some("canvas0"), "round {round}: the keyboard focus is on the canvas");
    }
}
