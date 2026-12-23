// Port of KiCad 10.0.8 pcbnew/footprint_edit_frame.cpp (the footprint editor: the library tree beside a canvas that
// shows the footprint on its own board) and common/lib_tree_model_adapter.cpp (UpdateSearchString: the rows of the
// tree under its filter).

use crate::shell::feedback::Kind;

pub mod scenes;

use kelvin_engine::core::{Call, DocId};
use kelvin_engine::kiid::Kiid;
use kelvin_engine::library::search::search;
use kelvin_engine::library::{LibraryKind, LibraryManager};
use kelvin_engine::pcb::board::Board;
use kelvin_engine::pcb::footprint::Footprint;
use kelvin_engine::pcb::footprint_editor::holder_board;
use kelvin_engine::sch::lib_symbol::str_num_cmp_ignore_case;
use kelvin_render::pcb::ViewOptions;
use rune::{Color, Cursor, FileDialogOptions, El, GrowthSpec, Key, TextEdit, Tx, col, edit_access, el, icon, row, spacer, text, text_input};
use rune_kit::glyphs;
use serde_json::json;

use super::chrome::{Cut, face, glide, hovered, icon_button};
use super::icons;
use super::keymap::Action;
use super::palette::menubar;
use super::pcb::Pcb;
use super::stage::{notice, slot};
use super::{FOOTPRINT, List, State, View};
use crate::theme::LayerPalette;
use crate::shell::chrome::{Weight, button};
use crate::theme::{motion, radius, space, text as ty};

mod card;
mod libraries;

const TREE: &str = "fp-tree";

#[derive(Debug, Clone, PartialEq)]
pub enum TreeRow {
    Library { nickname: String, matches: Option<usize> },
    Footprint { nickname: String, name: String },
}

impl TreeRow {
    fn key(&self) -> String {
        match self {
            TreeRow::Library { nickname, .. } => format!("fp-lib:{nickname}"),
            TreeRow::Footprint { nickname, name } => format!("fp:{nickname}:{name}"),
        }
    }
}

#[derive(Default)]
pub struct FootprintEditor {
    pub filter: TextEdit,
    pub focus: bool,
    pub pinned: Vec<String>,
    pub expanded: Vec<String>,
    pub rows: Vec<TreeRow>,
    pub cursor: usize,
    pub keyed: bool,
    pub open: Option<String>,
    pub reveal: bool,
    pub board: Option<Board>,
    pub pcb: Option<Pcb>,
    pub export_requested: bool,
    pub view_png_requested: bool,
    pub open_footprint: Option<Kiid>,
    pub grid_origin: kelvin_engine::geom::V2,
    pub arc_edit_mode: i32,
}

impl State {
    pub fn push_pad_settings(&mut self) {
        let title = "Push Pad Properties";
        if self.ui.view != View::Footprint {
            self.say(Kind::Refusal { near: None }, title, "Push Pad Properties works in the footprint editor.");
        } else if self.shown_selection().len() != 1 {
            self.say(Kind::Refusal { near: None }, title, "Select a single pad first.");
        } else {
            crate::dialogs::open(self, &crate::dialogs::pcb::PUSH_PAD);
        }
    }

    pub fn footprint_properties(&mut self) {
        if self.ui.view != View::Footprint || self.footprint_editor.open.is_none() {
            self.say(Kind::Refusal { near: None }, "Footprint Properties", "Open a footprint in the footprint editor first.");
        } else {
            crate::dialogs::open(self, &crate::dialogs::pcb::FOOTPRINT_PROPERTIES);
        }
    }

    pub fn footprint_checker(&mut self) {
        if self.ui.view != View::Footprint || self.footprint_editor.open.is_none() {
            self.say(Kind::Refusal { near: None }, "Footprint Checker", "Open a footprint in the footprint editor first.");
        } else {
            crate::dialogs::open(self, &crate::dialogs::pcb::FOOTPRINT_CHECKER);
            if self.palette.form.is_some() {
                crate::shell::palette::form::apply(self);
            }
        }
    }

    pub fn show_footprint_editor(&mut self) {
        if self.ui.view == View::Footprint {
            self.set_view(View::Board);
            return;
        }
        std::sync::Arc::make_mut(&mut self.selected).clear();
        self.set_view(View::Footprint);
        self.footprint_rows();
    }

    pub fn edit_library_footprint(&mut self) {
        if self.ui.view != View::Board {
            return;
        }
        let Some(lib_id) = self.selected_footprint().map(|fp| fp.fpid.format()) else { return };
        self.show_footprint_editor();
        self.open_library_footprint(lib_id, true);
    }

    pub fn selected_footprint(&self) -> Option<&Footprint> {
        let (_, board) = self.engine.as_ref()?.design().board.as_ref()?;
        board.footprints.iter().find(|fp| self.selected.contains(&fp.uuid)).map(|fp| &**fp)
    }

    pub fn footprint_rows(&mut self) {
        let Some(engine) = &self.engine else { return };
        let libraries = engine.libraries();
        let fe = &mut self.footprint_editor;
        fe.pinned = engine.project.as_ref().map(|project| project.file.pinned_footprint_libs()).unwrap_or_default();
        let filter = fe.filter.text.trim();
        if !filter.is_empty() {
            fe.rows = filtered_rows(libraries, filter);
            return;
        }
        let mut nicknames: Vec<&String> = libraries.chooser_rows(LibraryKind::Footprint).map(|library| &library.nickname).collect();
        nicknames.sort_by(|a, b| fe.pinned.contains(*b).cmp(&fe.pinned.contains(*a)).then_with(|| str_num_cmp_ignore_case(a, b)));
        let mut rows = Vec::new();
        for nickname in nicknames {
            rows.push(TreeRow::Library { nickname: nickname.clone(), matches: None });
            if fe.expanded.contains(nickname)
                && let Ok(loaded) = libraries.footprint_library(nickname)
            {
                rows.extend(loaded.infos.iter().map(|info| TreeRow::Footprint { nickname: nickname.clone(), name: info.name.clone() }));
            }
        }
        fe.rows = rows;
    }

    pub(crate) fn footprint_library_file(&self, nickname: &str, footprint: Option<&str>) -> Option<std::path::PathBuf> {
        let library = self.engine.as_ref()?.libraries().chooser_rows(LibraryKind::Footprint).find(|library| library.nickname == nickname)?.path.clone();
        Some(footprint.map_or(library.clone(), |name| library.join(format!("{name}.kicad_mod"))))
    }

    pub fn expand_all_footprint_libraries(&mut self, expand: bool) {
        if expand {
            crate::shell::library_load::start(self, crate::shell::library_load::Then::FootprintEditor);
            return;
        }
        self.footprint_editor.expanded.clear();
        self.footprint_rows();
    }

    pub(crate) fn expanded_all_footprint_libraries(&mut self) {
        let Some(engine) = &self.engine else { return };
        let libraries = engine.libraries();
        self.footprint_editor.expanded = libraries.chooser_rows(LibraryKind::Footprint).map(|library| library.nickname.clone()).filter(|nickname| libraries.footprint_library(nickname).is_ok()).collect();
        self.footprint_rows();
    }

    pub fn toggle_footprint_library(&mut self, nickname: String) {
        let Some(engine) = &self.engine else { return };
        let fe = &mut self.footprint_editor;
        if let Some(i) = fe.expanded.iter().position(|n| *n == nickname) {
            fe.expanded.remove(i);
        } else if let Err(error) = engine.libraries().footprint_library(&nickname) {
            self.say(Kind::Refusal { near: None }, format!("{nickname} did not load"), error.to_string());
            return;
        } else {
            fe.expanded.push(nickname);
        }
        self.footprint_rows();
    }

    fn footprint_row(&self) -> usize {
        hovered(self, List::Footprints).unwrap_or(self.footprint_editor.cursor)
    }

    pub fn step_footprint_cursor(&mut self, step: isize, tx: &mut Tx) {
        let count = self.footprint_editor.rows.len();
        if count == 0 {
            return;
        }
        let row = (self.footprint_row() as isize + step).clamp(0, count as isize - 1) as usize;
        self.ui.hover = None;
        self.footprint_editor.cursor = row;
        self.footprint_editor.keyed = true;
        tx.scroll_into_view_in(TREE, self.footprint_editor.rows[row].key());
    }

    pub fn activate_footprint_row(&mut self) {
        match self.footprint_editor.rows.get(self.footprint_row()).cloned() {
            Some(TreeRow::Library { nickname, .. }) => self.toggle_footprint_library(nickname),
            Some(TreeRow::Footprint { nickname, name }) => self.open_library_footprint(format!("{nickname}:{name}"), false),
            None => {}
        }
    }

    pub fn footprint_filter_changed(&mut self) {
        self.footprint_rows();
        self.ui.hover = None;
        let fe = &mut self.footprint_editor;
        fe.keyed = !fe.filter.text.trim().is_empty();
        fe.cursor = if fe.keyed { fe.rows.iter().position(|row| matches!(row, TreeRow::Footprint { .. })).unwrap_or(0) } else { 0 };
    }

    pub fn clear_footprint_filter(&mut self) -> bool {
        if self.footprint_editor.filter.text.is_empty() {
            return false;
        }
        self.footprint_editor.filter = TextEdit::new("");
        self.footprint_filter_changed();
        true
    }

    pub(crate) fn footprint_document(&self, lib_id: &str) -> Option<DocId> {
        let design = self.engine.as_ref()?.design();
        design.documents().into_iter().find(|&doc| matches!(doc, DocId::Footprint(_)) && design.name(doc) == lib_id)
    }

    pub fn open_library_footprint(&mut self, lib_id: String, reveal: bool) {
        if self.footprint_document(&lib_id).is_none() {
            let Some(engine) = self.engine.as_mut() else { return };
            if let Err(error) = engine.apply_without_undo(&[Call { command: "footprint.edit".into(), args: json!({ "footprint": lib_id }) }]) {
                self.say(Kind::Refusal { near: None }, format!("{lib_id} did not open"), self.command_error_words(&error.command, &error.error));
                return;
            }
            self.refresh(crate::shell::BoardChange::None);
        }
        let Some((nickname, _)) = lib_id.split_once(':') else { return };
        let fe = &mut self.footprint_editor;
        if !fe.expanded.iter().any(|n| n == nickname) {
            fe.expanded.push(nickname.to_owned());
        }
        fe.open = Some(lib_id);
        fe.reveal = reveal;
        std::sync::Arc::make_mut(&mut self.selected).clear();
        self.footprint_rows();
        self.rebuild_footprint(true);
    }

    pub fn iterate_footprint(&mut self, step: i32) {
        let title = self.action_name(if step < 0 { Action::PreviousFootprint } else { Action::NextFootprint });
        let open = self.footprint_editor.open.clone().filter(|_| self.ui.view == View::Footprint);
        let Some((nickname, name)) = open.as_deref().and_then(|lib_id| lib_id.split_once(':')) else {
            self.say(Kind::Refusal { near: None }, title, "Open a footprint of a library in the footprint editor first.");
            return;
        };
        let names: Vec<String> = self.engine.as_ref().and_then(|engine| engine.libraries().footprint_library(nickname).ok().map(|loaded| loaded.infos.iter().map(|info| info.name.clone()).collect())).unwrap_or_default();
        let Some(at) = names.iter().position(|listed| listed == name) else { return };
        let to = (at as i32 + step).clamp(0, names.len() as i32 - 1) as usize;
        if to == at {
            return;
        }
        let lib_id = format!("{nickname}:{}", names[to]);
        let scale = self.canvases[FOOTPRINT].points_per_nm;
        self.open_library_footprint(lib_id, true);
        if !self.ui.pcbnew.footprint_viewer_autozoom {
            let (center, _) = self.canvases[FOOTPRINT].destination();
            self.canvases[FOOTPRINT].jump_to((center, scale));
        }
    }

    #[cfg(test)]
    pub(crate) fn set_footprint_autozoom_for_test(&mut self, on: bool) {
        self.ui.pcbnew.footprint_viewer_autozoom = on;
    }

    pub fn toggle_footprint_autozoom(&mut self) {
        self.ui.pcbnew.footprint_viewer_autozoom ^= true;
        crate::dialogs::save_app_settings(kelvin_engine::settings::pcbnew_settings::new_pcbnew_settings, &self.ui.pcbnew);
    }

    pub fn save_open_footprint(&mut self) {
        let doc = self.footprint_editor.open.as_deref().and_then(|lib_id| self.footprint_document(lib_id));
        let (Some(doc), Some(engine)) = (doc, self.engine.as_mut()) else {
            self.say(Kind::Refusal { near: None }, "Nothing to save", "No footprint is open.");
            return;
        };
        if engine.design().library_footprint(doc).board_origin.is_some() {
            self.save_footprint_to_board(false);
            return;
        }
        match engine.save_footprint(doc) {
            Ok(files) if files.is_empty() => self.say(Kind::Info, "Nothing to save", "The footprint equals its library file."),
            Ok(files) => {
                let names: Vec<String> = files.iter().filter_map(|file| file.file_name()).map(|name| name.to_string_lossy().into_owned()).collect();
                self.say(Kind::Saved, "Saved", names.join(", "));
                self.autosave_saved(&files);
                self.refresh(crate::shell::BoardChange::None);
            }
            Err(error) => self.say(Kind::SaveFailed, "Not saved", error.to_string()),
        }
    }

    pub(crate) fn footprint_export_directory(&self) -> Option<std::path::PathBuf> {
        let last = &self.ui.footprint_editor.system_last_import_export_path;
        if !last.is_empty() {
            return Some(std::path::PathBuf::from(last));
        }
        let mru = &self.ui.footprint_editor.base.window.inner.mru_path;
        if !mru.is_empty() {
            return Some(std::path::PathBuf::from(mru));
        }
        self.engine.as_ref()?.project.as_ref().and_then(|project| project.path.parent().map(std::path::PathBuf::from))
    }

    pub(crate) fn remember_footprint_import_directory(&mut self, file: &std::path::Path) {
        if let Some(directory) = file.parent() {
            self.ui.footprint_editor.base.window.inner.mru_path = directory.to_string_lossy().into_owned();
            crate::dialogs::save_app_settings(kelvin_engine::settings::footprint_editor_settings::new_footprint_editor_settings, &self.ui.footprint_editor);
        }
    }

    pub(crate) fn remember_footprint_export_directory(&mut self, file: &std::path::Path) {
        if let Some(directory) = file.parent() {
            self.ui.footprint_editor.system_last_import_export_path = directory.to_string_lossy().into_owned();
            crate::dialogs::save_app_settings(kelvin_engine::settings::footprint_editor_settings::new_footprint_editor_settings, &self.ui.footprint_editor);
        }
    }

    pub fn take_footprint_view_png(&mut self, tx: &mut Tx) -> bool {
        if !std::mem::take(&mut self.footprint_editor.view_png_requested) {
            return false;
        }
        let Some(open) = self.footprint_editor.open.clone() else {
            self.say(Kind::Refusal { near: None }, "Export View as PNG", "No footprint is open.");
            return true;
        };
        let name = open.split_once(':').map_or(open.as_str(), |(_, name)| name).replace(['/', '\\'], "_");
        let directory = self.engine.as_ref().map(|engine| engine.design().dir.clone());
        let options = FileDialogOptions { title: "Export View as PNG".into(), directory, file_name: Some(format!("{name}.png")), ..Default::default() }.filter("PNG files", &["png"]);
        tx.save_file(options, move |s: &mut State, result, _| {
            if let Ok(Some(path)) = result {
                let path = if path.extension().is_none() { path.with_extension("png") } else { path };
                s.export_footprint_view_to(&path);
            }
        });
        true
    }

    pub fn export_footprint_view_to(&mut self, path: &std::path::Path) {
        let canvas = &self.canvases[FOOTPRINT];
        let viewport = canvas.viewport();
        let size = (viewport[0].round() as u32, viewport[1].round() as u32);
        if size.0 == 0 || size.1 == 0 {
            self.say(Kind::Refusal { near: None }, "Export View as PNG", "The view has no size yet.");
            return;
        }
        let png = kelvin_render::render_png(&canvas.scene, &canvas.camera(1.0), size);
        match std::fs::write(path, png) {
            Ok(()) => self.say(Kind::Info, "Export View as PNG", format!("The view is saved as {}.", path.display())),
            Err(error) => self.say(Kind::Refusal { near: None }, "Export View as PNG", format!("Can't save file '{}': {error}", path.display())),
        }
    }

    pub fn take_footprint_export(&mut self, tx: &mut Tx) -> bool {
        if !std::mem::take(&mut self.footprint_editor.export_requested) {
            return false;
        }
        let Some(document) = self.footprint_editor.open.clone() else {
            self.say(Kind::Refusal { near: None }, "Nothing to export", "No footprint is open.");
            return true;
        };
        let Some(engine) = self.engine.as_ref() else { return true };
        let file = match engine.query("footprint.export_file", &json!({ "document": document })) {
            Ok(file) => file,
            Err(error) => {
                self.say(Kind::Refusal { near: None }, "Not exported", error.to_string());
                return true;
            }
        };
        let text = file["text"].as_str().unwrap_or_default().to_owned();
        let directory = self.footprint_export_directory();
        let options = FileDialogOptions { title: "Export Footprint".into(), directory, file_name: file["file_name"].as_str().map(str::to_owned), ..Default::default() }.filter("KiCad footprint files", &["kicad_mod"]);
        tx.save_file(options, move |s: &mut State, result, _| {
            if let Ok(Some(path)) = result {
                let path = if path.extension().is_none_or(|extension| extension != "kicad_mod") { path.with_extension("kicad_mod") } else { path };
                s.remember_footprint_export_directory(&path);
                match kelvin_engine::atomic_file::write(&path, text.as_bytes()) {
                    Ok(()) => s.say(Kind::Info, "Export Footprint", format!("The footprint is saved as {}.", path.display())),
                    Err(error) => s.say(Kind::Refusal { near: None }, "Export Footprint", format!("Insufficient permissions to write file '{}': {error}", path.display())),
                }
            }
        });
        true
    }

    pub fn save_footprint_to_board(&mut self, add_new: bool) {
        let Some(document) = self.footprint_editor.open.clone() else {
            self.say(Kind::Refusal { near: None }, "Nothing to insert", "No footprint is open.");
            return;
        };
        let call = Call { command: "footprint.save_to_board".into(), args: json!({ "document": document, "add_new": add_new }) };
        if let Err(error) = self.engine_apply(call) {
            self.say(Kind::Refusal { near: None }, "Not done", error);
            return;
        }
        let id = self.last_output["footprint"].as_str().and_then(kelvin_engine::kiid::Kiid::parse);
        self.say(Kind::HiddenEdit { undo: true }, if add_new { "Insert Footprint" } else { "Update Footprint" }, if add_new { "The footprint is in the board." } else { "The footprint of the board is updated." });
        if let Some(id) = id.filter(|_| add_new) {
            self.set_view(View::Board);
            self.set_selection(std::iter::once(id).collect());
            self.start_move_at_origin();
        }
    }

    pub fn reveal_footprint(&mut self, tx: &mut Tx) {
        let fe = &mut self.footprint_editor;
        if std::mem::take(&mut fe.focus) {
            tx.focus_when_shown("fp-filter", false);
        }
        if std::mem::take(&mut fe.reveal)
            && let Some(lib_id) = &fe.open
        {
            tx.scroll_center_in(TREE, format!("fp:{lib_id}"));
        }
    }

    fn footprint_theme_name(&self) -> String {
        match &self.preferences {
            Some(preferences) => preferences.footprint_theme_name(),
            None => self.ui.footprint_editor.base.params.appearance_color_theme.clone(),
        }
    }

    pub fn footprint_palette(&self) -> LayerPalette {
        if self.footprint_theme_name() == "_builtin_classic" { LayerPalette::KiCadClassic } else { self.ui.layer_colors }
    }

    pub fn footprint_theme_chosen(&self) -> Option<crate::shell::layers_panel::colors::Theme> {
        self.ui.footprint_theme.clone().filter(|_| self.footprint_theme_name() == crate::shell::layers_panel::colors::USER_FOOTPRINTS)
    }

    pub fn redraw_footprint(&mut self) {
        if self.footprint_editor.open.is_some() {
            self.rebuild_footprint(false);
        }
    }

    pub fn rebuild_footprint(&mut self, fit: bool) {
        let mut doc = self.footprint_editor.open.as_deref().and_then(|lib_id| self.footprint_document(lib_id));
        if doc.is_none()
            && let (Some(uuid), Some(engine)) = (self.footprint_editor.open_footprint, &self.engine)
        {
            let design = engine.design();
            doc = design.documents().into_iter().find(|&candidate| matches!(candidate, DocId::Footprint(_)) && design.footprint(candidate).uuid == uuid);
            if let Some(found) = doc {
                self.footprint_editor.open = Some(design.name(found).to_owned());
            }
        }
        if let (Some(found), Some(engine)) = (doc, &self.engine) {
            self.footprint_editor.open_footprint = Some(engine.design().footprint(found).uuid);
        }
        let (Some(doc), Some(engine)) = (doc, &self.engine) else {
            let fe = &mut self.footprint_editor;
            (fe.open, fe.board, fe.pcb) = (None, None, None);
            return;
        };
        let design = engine.design();
        let original = design.library_footprint(doc).on_disk.as_ref().map(|(_, saved)| saved);
        let mut board = holder_board(design.footprint(doc), original, &design.footprint_editor.settings);
        board.design.grid_origin = self.footprint_editor.grid_origin;
        let view = ViewOptions { palette: self.footprint_palette().board(self.theme.c.appearance), theme: self.footprint_theme_chosen().or_else(|| self.board_theme().filter(|_| self.footprint_palette() == self.ui.layer_colors)), display: self.footprint_display_options(), hi_contrast_factor: 1.0 - self.ui.common.appearance_hicontrast_dimming_factor, ..ViewOptions::default() };
        let canvas = &mut self.canvases[FOOTPRINT];
        let (pcb, scene) = Pcb::new(&std::sync::Arc::new(board.clone()), view, canvas.viewport());
        canvas.scene = scene;
        let fe = &mut self.footprint_editor;
        fe.board = Some(board);
        fe.pcb = Some(pcb);
        if fit {
            self.fit(View::Footprint, false);
        }
    }
}

fn filtered_rows(libraries: &LibraryManager, filter: &str) -> Vec<TreeRow> {
    let found = search(libraries, LibraryKind::Footprint, filter, usize::MAX, None);
    let mut groups: Vec<(&str, bool, i32, Vec<&str>)> = Vec::new();
    for hit in &found.hits {
        match groups.iter_mut().find(|group| group.0 == hit.library) {
            Some(group) => {
                group.1 |= hit.exact;
                group.2 = group.2.max(hit.score);
                group.3.push(&hit.name);
            }
            None => groups.push((&hit.library, hit.exact, hit.score, vec![&hit.name])),
        }
    }
    groups.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then_with(|| str_num_cmp_ignore_case(a.0, b.0)));
    let mut rows = Vec::new();
    for (nickname, _, _, names) in groups {
        rows.push(TreeRow::Library { nickname: nickname.to_owned(), matches: Some(names.len()) });
        rows.extend(names.into_iter().map(|name| TreeRow::Footprint { nickname: nickname.to_owned(), name: name.to_owned() }));
    }
    rows
}

fn tree_row(s: &State, i: usize) -> El {
    let c = &s.theme.c;
    let fe = &s.footprint_editor;
    let Some(entry) = fe.rows.get(i) else { return el() };
    let base = row().key(entry.key()).h(space::ROW_H).pr(8.0).gap(6.0).items_center().radius(radius::ROW).motion(motion::FAST).cursor(Cursor::Pointer).press(c.pressed);
    match entry {
        TreeRow::Library { nickname, matches } => {
            let open = matches.is_some() || fe.expanded.contains(nickname);
            let pinned = fe.pinned.contains(nickname);
            let toggled = nickname.clone();
            let chevron = icon(&glyphs::CHEVRON_DOWN, 14.0).color(c.ink_muted).rotate(if open { 0.0 } else { -std::f32::consts::FRAC_PI_2 }).rotate_motion(motion::FAST);
            let menu_of = nickname.clone();
            base.pl(6.0)
                .help(if open { "Collapse library" } else { "Expand library" })
                .on_press(move |s: &mut State| s.toggle_footprint_library(toggled.clone()))
                .on_secondary_press(move |s: &mut State, at, _| {
                    let file = s.footprint_library_file(&menu_of, None);
                    crate::shell::palette::menu::open_tree_menu(s, [at.x, at.y], file, Some((LibraryKind::Footprint, menu_of.clone())))
                })
                .child(el().size(16.0, 16.0).center().child(chevron))
                .child(el().grow(1.0).min_w(0.0).child(Cut::Middle.text(nickname.clone()).font(ty::LABEL).color(c.ink)))
                .children(pinned.then(|| text("Pinned").font(ty::MICRO).color(c.ink_muted)))
                .children(matches.map(|n| text(n.to_string()).font(ty::FIGURE).color(c.ink_muted)))
        }
        TreeRow::Footprint { nickname, name } => {
            let lib_id = format!("{nickname}:{name}");
            let active = fe.open.as_deref() == Some(lib_id.as_str());
            let menu_of = (nickname.clone(), name.clone());
            base.pl(28.0)
                .fill(if active { c.accent_wash } else { Color::TRANSPARENT })
                .help(lib_id.clone())
                .on_press(move |s: &mut State| s.open_library_footprint(lib_id.clone(), false))
                .on_secondary_press(move |s: &mut State, at, _| {
                    let file = s.footprint_library_file(&menu_of.0, Some(&menu_of.1));
                    crate::shell::palette::menu::open_tree_menu(s, [at.x, at.y], file, Some((LibraryKind::Footprint, menu_of.0.clone())))
                })
                .child(el().grow(1.0).min_w(0.0).child(text(name.clone()).font(if active { ty::LABEL_STRONG } else { ty::LABEL }).color(if active { c.ink } else { c.ink_muted }).truncate_middle().help_when_truncated(name.clone())))
        }
    }
}

fn filter_field(s: &State) -> El {
    let c = &s.theme.c;
    let input = text_input(&s.footprint_editor.filter, ty::BODY).color(c.ink)
        .key("fp-filter")
        .label("Filter footprints")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .placeholder("Filter", c.ink_muted)
        .caret(c.accent, c.accent_wash)
        .on_edit(edit_access(|s: &mut State| &mut s.footprint_editor.filter))
        .on_input_change(|s: &mut State, _| s.footprint_filter_changed())
        .on_input_key(|s: &mut State, ev, tx| match ev.key {
            Key::Down | Key::Up => {
                s.step_footprint_cursor(if ev.key == Key::Down { 1 } else { -1 }, tx);
                true
            }
            Key::Enter => {
                tx.instant();
                s.activate_footprint_row();
                true
            }
            Key::Escape => s.clear_footprint_filter(),
            _ => false,
        });
    row().key("fp-filter-box")
        .h(space::CONTROL)
        .mx(8.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .radius(radius::ROW)
        .fill(c.well)
        .child(icon(&glyphs::SEARCH, 14.0).color(c.ink_muted))
        .child(input)
}

fn empty(s: &State) -> El {
    let c = &s.theme.c;
    let filter = s.footprint_editor.filter.text.trim();
    let (title, detail) = if filter.is_empty() {
        ("No footprint libraries".to_owned(), "The library tables of the project and the user list none.".to_owned())
    } else {
        (format!("No footprint matches \u{201c}{filter}\u{201d}"), "The filter reads names, descriptions and keywords.".to_owned())
    };
    let recover = if filter.is_empty() {
        button(&s.theme.kit, "fp-manage-libraries", "Manage footprint libraries", Weight::Secondary).on_press(|s: &mut State| s.run(Action::ManageFootprintLibraries))
    } else {
        button(&s.theme.kit, "fp-clear-filter", "Clear filter", Weight::Secondary).on_press(|s: &mut State| {
            s.clear_footprint_filter();
        })
    };
    col().key("fp-empty").px(12.0).py(8.0).gap(4.0).child(text(title).font(ty::LABEL_STRONG).color(c.ink)).child(text(detail).font(ty::LABEL).color(c.ink_muted).wrap()).child(el().h(4.0)).child(row().child(recover))
}

fn viewer_controls(s: &State) -> Vec<El> {
    let c = &s.theme.c;
    [(Action::PreviousFootprint, &icons::MOVE_UP, "fp-previous"), (Action::NextFootprint, &icons::MOVE_DOWN, "fp-next"), (Action::FootprintAutoZoom, &icons::ZOOM_FIT, "fp-autozoom")]
        .into_iter()
        .map(|(action, glyph, key)| {
            let name = s.keymap.binding(action).name.clone();
            let on = menubar::checked(s, action) == Some(true);
            icon_button(c, key.to_owned(), glyph, space::ICON_BUTTON, on).label(name.clone()).help(name).on_press(move |s: &mut State| s.run(action))
        })
        .collect()
}

pub fn panel(s: &State, room: f32) -> El {
    let c = &s.theme.c;
    let fe = &s.footprint_editor;
    let count = fe.rows.len();
    let libraries = fe.rows.iter().filter(|r| matches!(r, TreeRow::Library { .. })).count();
    let header = row()
        .h(space::CONTROL)
        .px(12.0)
        .items_center()
        .gap(8.0)
        .on_secondary_press(|s: &mut State, at, _| crate::shell::palette::menu::open_tree_menu(s, [at.x, at.y], None, None))
        .child(text("Footprint libraries").font(ty::LABEL_STRONG).color(c.ink))
        .child(spacer())
        .children(viewer_controls(s))
        .child(text(libraries.to_string()).font(ty::FIGURE).color(c.ink_muted));
    let body = if count == 0 {
        empty(s)
    } else {
        let lit = hovered(s, List::Footprints).or(fe.keyed.then_some(fe.cursor));
        let rows = col().key("fp-rows").growth(GrowthSpec::default()).virtual_rows(count, space::ROW_H, |s: &State, i| s.footprint_editor.rows.get(i).map(TreeRow::key).unwrap_or_default().into(), tree_row);
        let room = room - 2.0 * space::CONTROL - 16.0 - card::height(s);
        crate::shell::chrome::scrolled(col().px(4.0).pb(4.0).child(glide(List::Footprints, lit, space::ROW_H, count, [rows], c)).max_h(room.max(space::ROW_H)))
    };
    crate::shell::chrome::panel(c)
        .key(TREE)
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(face(col(), "fp-tree-face").gap(4.0).child(header).child(filter_field(s)).child(body).children(card::open_card(s)))
}

pub fn stage(s: &State) -> El {
    if s.footprint_editor.pcb.is_some() {
        return slot(s, FOOTPRINT);
    }
    let notice = notice(s, "fp-notice", "No footprint is open".into(), "Pick a footprint in the library tree to edit it.".into(), false);
    el().key("fp-stage").w_full().h_full().center().child(notice)
}

pub fn scene(s: &mut State, name: &str) {
    s.show_footprint_editor();
    match name {
        "open" => s.open_library_footprint("Package_SO:SOIC-8_3.9x4.9mm_P1.27mm".into(), true),
        "edited" => {
            s.open_library_footprint("footprints:TO-92".into(), true);
            let pad = s.footprint_editor.board.as_ref().and_then(|board| board.footprints[0].pads.first()).map(|pad| pad.uuid.to_string());
            s.engine_call(Call { command: "footprint_item.move".into(), args: json!({ "ids": [pad], "dx": 1_000_000, "dy": 0 }) });
        }
        "pad-selected" => {
            s.open_library_footprint("Package_SO:SOIC-8_3.9x4.9mm_P1.27mm".into(), true);
            let pad = s.footprint_editor.board.as_ref().and_then(|board| board.footprints[0].pads.first()).map(|pad| pad.uuid);
            s.set_selection(pad.into_iter().collect());
        }
        "draw" => {
            s.open_library_footprint("Package_SO:SOIC-8_3.9x4.9mm_P1.27mm".into(), true);
            crate::shell::tools::draw_scene(s, "rectangle", "commit");
            crate::shell::tools::draw_scene(s, "circle", "commit");
            crate::shell::tools::draw_scene(s, "line", "started");
        }
        "import" | "import-placed" => {
            s.open_library_footprint("Package_SO:SOIC-8_3.9x4.9mm_P1.27mm".into(), true);
            let file = std::env::temp_dir().join("kelvin-scene-mark.svg");
            if std::fs::write(&file, MARK_SVG).is_err() {
                eprintln!("kelvin: scene set-up footprint-import-graphics: cannot write the scene SVG");
                return;
            }
            let file = file.to_string_lossy().into_owned();
            s.run(crate::shell::keymap::Action::ImportGraphics);
            if let Some(form) = s.palette.form.as_mut() {
                form.fill("file", &file);
                form.choose("placement", "position");
                form.fill("x", "0");
                form.fill("y", "0");
            }
            crate::shell::palette::form::check(s);
            if name == "import-placed" {
                crate::shell::palette::form::apply(s);
                s.zoom_to_selection(false);
            }
        }
        "menu" | "menu-file" => {
            s.open_library_footprint("Package_SO:SOIC-8_3.9x4.9mm_P1.27mm".into(), true);
            s.ui.palette_open = true;
            s.ui.query = TextEdit::new(if name == "menu" { "/place" } else { "/export" });
        }
        "edit-library" => {
            s.ui.view = View::Board;
            let picked = s.engine.as_ref().and_then(|e| e.design().board.as_ref()).and_then(|(_, b)| b.footprints.iter().find(|f| f.reference() == "U1")).map(|f| f.uuid);
            if let Some(id) = picked {
                s.set_selection(std::iter::once(id).collect());
                s.edit_library_footprint();
            }
        }
        "filter" => {
            s.footprint_editor.filter = TextEdit::new("soic-8 3.9x4.9");
            s.footprint_rows();
        }
        "no-match" => {
            s.footprint_editor.filter = TextEdit::new("qwzx");
            s.footprint_rows();
        }
        _ => {}
    }
}

const MARK_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="3mm" height="2mm" viewBox="0 0 3 2">
  <rect x="0.1" y="0.1" width="2.8" height="1.8" fill="none" stroke="#000000" stroke-width="0.15"/>
  <circle cx="1.5" cy="1" r="0.5" fill="none" stroke="#000000" stroke-width="0.15"/>
</svg>
"##;
