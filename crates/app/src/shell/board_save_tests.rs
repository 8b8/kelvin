use std::path::PathBuf;

use kelvin_engine::core::DocId;

use super::confirm::{self, Reply};
use super::keymap::Action;
use super::plot_board_tests::board_copy;
use super::State;

fn folder(tag: &str) -> PathBuf {
    let directory = crate::test_ref::scratch(&format!("board-save-{tag}"));
    directory
}

fn board_text(s: &State) -> String {
    s.engine.as_ref().unwrap().design().render(DocId::Board)
}

#[test]
fn save_a_copy_writes_the_board_and_a_project_and_keeps_the_open_board() {
    let (directory, mut s) = board_copy("save-copy");
    s.run(Action::SaveCopy);
    assert!(s.take_save_board(&mut rune::Tx::default()), "the file dialog is requested");
    assert!(!s.take_save_board(&mut rune::Tx::default()), "once");
    let target = folder("copy-target");
    s.save_board_to(&target.join("copy"), true);
    assert_eq!(std::fs::read_to_string(target.join("copy.kicad_pcb")).unwrap(), kelvin_engine::richio::text_mode(&board_text(&s)));
    assert!(target.join("copy.kicad_pro").is_file());
    let open_board = s.engine.as_ref().unwrap().design().board.as_ref().unwrap().0.clone();
    assert_eq!(open_board, directory.join("pic_programmer.kicad_pcb"), "the open board keeps its file");
    let _ = std::fs::remove_dir_all(&directory);
    let _ = std::fs::remove_dir_all(&target);
}

#[test]
fn save_as_asks_about_unsaved_schematic_edits_and_saving_them_leaves_the_old_board_file() {
    let (directory, mut s) = board_copy("save-as-unsaved-sheet");
    let target = folder("as-unsaved-target");
    let board = directory.join("pic_programmer.kicad_pcb");
    let board_before = std::fs::read(&board).unwrap();
    let engine = s.engine.as_mut().unwrap();
    let sheet = engine.design().file(DocId::Screen(0)).to_path_buf();
    engine.mark_unsaved(DocId::Screen(0));
    engine.mark_unsaved(DocId::Board);
    let sheet_before = std::fs::read(&sheet).unwrap();

    s.save_board_to(&target.join("moved"), false);
    assert!(s.confirm.is_open(), "the unsaved sheet is gone and nobody was asked");
    assert!(!target.join("moved.kicad_pcb").exists());
    confirm::answer(&mut s, Reply::Cancel);
    assert!(s.pending.is_none() && !target.join("moved.kicad_pcb").exists());
    assert!(s.engine.as_ref().unwrap().modified().contains(&DocId::Screen(0)));

    s.save_board_to(&target.join("moved"), false);
    confirm::answer(&mut s, Reply::Yes);
    assert_ne!(std::fs::read(&sheet).unwrap(), sheet_before, "Save writes the sheet");
    assert_eq!(std::fs::read(&board).unwrap(), board_before, "Save As leaves the old board file");
    assert!(target.join("moved.kicad_pcb").is_file());
    assert_eq!(s.pending, Some(target.join("moved.kicad_pro")));
    let _ = std::fs::remove_dir_all(&directory);
    let _ = std::fs::remove_dir_all(&target);
}
