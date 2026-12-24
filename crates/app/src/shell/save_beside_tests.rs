use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use kelvin_engine::core::{Call, DocId, Engine};
use kelvin_engine::geom::V2;
use serde_json::json;

use super::State;
use super::plot_board_tests::board_copy;

fn beside(tag: &str) -> (PathBuf, State) {
    let (directory, mut s) = board_copy(tag);
    s.waker = Some(Arc::new(|| {}));
    s.first_frame = true;
    s.engine.as_mut().unwrap().backup_before_first_save().unwrap();
    (directory, s)
}

fn call(s: &mut State, command: &str, args: serde_json::Value) {
    s.engine.as_mut().unwrap().apply_batch(&[Call { command: command.into(), args }]).unwrap();
}

fn move_a_footprint(s: &mut State) {
    let footprint = s.engine.as_ref().unwrap().design().pcb().footprints[0].uuid.to_string();
    call(s, "item.move", json!({ "ids": [footprint], "dx": 5_080_000 }));
}

fn positions(engine: &Engine) -> Vec<V2> {
    engine.design().pcb().footprints.iter().map(|footprint| footprint.pos).collect()
}

fn on_disk(directory: &Path) -> Vec<V2> {
    positions(&Engine::open(&directory.join("pic_programmer.kicad_pro")).unwrap())
}

fn unsaved_board(s: &State) -> bool {
    s.engine.as_ref().unwrap().modified().contains(&DocId::Board)
}

fn slow_writer(s: &mut State) {
    s.autosave.writer().queue(|| std::thread::sleep(Duration::from_millis(800)));
}

#[test]
fn the_save_beside_the_frame_writes_the_bytes_of_the_save_that_blocks() {
    let (blocking_dir, mut blocking) = board_copy("pf-ux-bytes-blocking");
    let (beside_dir, mut s) = beside("pf-ux-bytes-beside");
    blocking.engine.as_mut().unwrap().wait_for_first_save_backup();
    blocking.engine.as_mut().unwrap().backup_before_first_save().unwrap();
    for state in [&mut blocking, &mut s] {
        move_a_footprint(state);
        call(state, "board.set_page_settings", json!({ "title": "bytes" }));
        call(state, "schematic.set_page_settings", json!({ "title": "bytes of the sheet" }));
    }
    blocking.engine.as_mut().unwrap().save().unwrap();
    super::layers_panel::save_local(blocking.engine.as_mut().unwrap(), &blocking.appearance, &blocking.doc.layers, i32::from(blocking.doc.active_layer.0)).unwrap();
    s.save();
    assert!(s.saving.is_some());
    s.finish_saving();
    let differing: Vec<_> = std::fs::read_dir(&blocking_dir)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .filter(|entry| std::fs::read(entry.path()).unwrap() != std::fs::read(beside_dir.join(entry.file_name())).unwrap_or_default())
        .map(|entry| entry.file_name())
        .collect();
    assert!(differing.is_empty(), "files that differ: {differing:?}");
    let _ = std::fs::remove_dir_all(&blocking_dir);
    let _ = std::fs::remove_dir_all(&beside_dir);
}

#[test]
fn a_board_that_cannot_be_written_stays_unsaved_the_old_file_stays_and_the_user_is_told() {
    let (directory, mut s) = beside("pf-ux-read-only");
    s.save();
    s.finish_saving();
    let board = directory.join("pic_programmer.kicad_pcb");
    let before = std::fs::read(&board).unwrap();
    move_a_footprint(&mut s);
    let writable = std::fs::metadata(&board).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&board, read_only).unwrap();
    s.save();
    s.finish_saving();
    assert_eq!(std::fs::read(&board).unwrap(), before);
    assert!(s.confirm.is_open(), "the user is told");
    assert!(unsaved_board(&s), "the board stays unsaved");
    assert!(s.doc.dirty, "and the window shows it as unsaved");
    std::fs::set_permissions(&board, writable).unwrap();
    let _ = std::fs::remove_dir_all(&directory);
}

#[test]
fn an_edit_or_an_undo_during_the_save_stays_out_of_the_file_and_leaves_the_board_unsaved() {
    for undo in [false, true] {
        let (directory, mut s) = beside(if undo { "pf-ux-undo-during" } else { "pf-ux-edit-during" });
        slow_writer(&mut s);
        move_a_footprint(&mut s);
        let at_the_key = positions(s.engine.as_ref().unwrap());
        s.save();
        assert!(s.saving.is_some());
        if undo {
            s.engine.as_mut().unwrap().undo().unwrap();
        } else {
            move_a_footprint(&mut s);
        }
        s.finish_saving();
        assert_eq!(on_disk(&directory), at_the_key, "undo={undo}: the file holds the board of the key press");
        assert!(unsaved_board(&s), "undo={undo}: the board differs from the file");
        let _ = std::fs::remove_dir_all(&directory);
    }
}

#[test]
fn a_fill_that_runs_across_a_reload_does_not_overwrite_what_the_reload_brought_in() {
    let (directory, mut s) = board_copy("pf-ux-reload-filling");
    let (other_dir, mut other) = board_copy("pf-ux-reload-other");
    move_a_footprint(&mut other);
    assert!(other.save_now());
    let brought_in = positions(other.engine.as_ref().unwrap());
    s.waker = Some(Arc::new(|| {}));
    s.fill_all_zones();
    assert!(s.checks.fill.is_some());
    std::fs::write(directory.join("pic_programmer.kicad_pcb"), std::fs::read(other_dir.join("pic_programmer.kicad_pcb")).unwrap()).unwrap();
    s.waker = None;
    s.reopen();
    s.finish_zone_fill_for_test();
    s.finish_edit();
    assert_eq!(positions(s.engine.as_ref().unwrap()), brought_in);
    let _ = std::fs::remove_dir_all(&directory);
    let _ = std::fs::remove_dir_all(&other_dir);
}
