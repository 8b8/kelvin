// Port of KiCad 10.0.8 common/kiway.cpp (KIWAY::ExpressMail), include/mail_type.h, and the KiwayMailIn and ExecuteRemoteCommand of pcbnew/cross-probing.cpp and eeschema/cross-probing.cpp.

use std::collections::HashSet;

use kelvin_engine::kiid::Kiid;
use kelvin_engine::library::LibraryKind;
use kelvin_engine::sch::eeschema_helpers::same_file;
use kelvin_engine::pcb::board_connected_item::ItemRef;

use super::keymap::Action;
use super::{State, View};
use crate::shell::feedback::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    Schematic,
    Board,
    SymbolEditor,
    FootprintEditor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mail {
    CrossProbe,
    Selection,
    SelectionForce,
    PcbUpdate,
    SchUpdate,
    SchRefresh,
    SchSave,
    PcbSave,
    SchGetNetlist,
    PcbUpdateLinks,
    AssignFootprints,
    SchGetItem,
    LibEdit,
    FpEdit,
    ReloadLib,
    ReloadPlugins,
    SchNavigateToSheet,
}

fn command(line: &str) -> Option<(&str, Option<&str>)> {
    let line = line.trim_start_matches([' ', '\n', '\r']);
    let end = line.find([' ', '\n', '\r']).unwrap_or(line.len());
    let (id, rest) = line.split_at(end);
    let rest = rest.trim_start_matches([' ', '\n', '\r']);
    let text = rest.trim_start_matches('"');
    let text = text.split(['"', '\n', '\r']).next().filter(|text| !rest.is_empty() && !text.is_empty());
    (!id.is_empty()).then_some((id, text))
}

impl State {
    pub fn express_mail(&mut self, to: Frame, mail: Mail, payload: &mut String) {
        match (to, mail) {
            (Frame::Board, Mail::CrossProbe) => self.board_remote_command(payload),
            (Frame::Schematic, Mail::CrossProbe) => self.schematic_remote_command(payload),
            (_, Mail::Selection) if !self.ui.pcbnew.base.params.cross_probing_on_selection => {}
            (Frame::Board, Mail::Selection | Mail::SelectionForce) => self.mail_to_board(payload),
            (Frame::Schematic, Mail::Selection | Mail::SelectionForce) => self.mail_to_schematic(payload),
            (Frame::Board, Mail::PcbUpdate) => self.run(Action::UpdatePcbFromSchematic),
            (Frame::Schematic, Mail::SchUpdate) => self.run(Action::UpdateSchematicFromPcb),
            (Frame::Schematic, Mail::SchRefresh) => self.rebuild_sheet(),
            (Frame::Board, Mail::PcbUpdateLinks) => {
                let args = serde_json::json!({ "relink_footprints": true, "replace_footprints": false, "delete_extra_footprints": false, "update_fields": false, "transfer_groups": false });
                if let Err(error) = self.engine_apply(kelvin_engine::core::Call { command: "board.update_from_schematic".into(), args }) {
                    self.say(Kind::Refusal { near: None }, "Update PCB from Schematic", error);
                }
            }
            (Frame::Schematic, Mail::SchGetNetlist) => {
                let text = self.engine.as_ref().and_then(|engine| engine.query("schematic.kicad_netlist", &serde_json::json!({ "check_annotation": !payload.is_empty() })).ok());
                if let Some(text) = text.as_ref().and_then(|answer| answer["text"].as_str()) {
                    *payload = text.to_owned();
                }
            }
            (Frame::Schematic, Mail::SchSave) => {
                if self.save_now_from(kelvin_engine::core::Editor::Schematic) {
                    *payload = "success".to_owned();
                }
            }
            (Frame::Board, Mail::PcbSave) => {
                if self.save_now_from(kelvin_engine::core::Editor::Board) {
                    *payload = "success".to_owned();
                }
            }
            (Frame::Schematic, Mail::SchGetItem) => {
                let answer = self.engine.as_ref().and_then(|engine| engine.query("schematic.item_name", &serde_json::json!({ "id": payload.as_str() })).ok());
                if let Some(name) = answer.as_ref().and_then(|answer| answer["name"].as_str()) {
                    *payload = name.to_owned();
                }
            }
            (Frame::Schematic, Mail::AssignFootprints) => self.assign_footprints_mail(payload),
            (Frame::SymbolEditor, Mail::LibEdit) => self.select_library_by_uri(LibraryKind::Symbol, payload),
            (Frame::FootprintEditor, Mail::FpEdit) => self.select_library_by_uri(LibraryKind::Footprint, payload),
            (Frame::SymbolEditor, Mail::ReloadLib) => {
                let listed: Vec<String> = self.engine.as_ref().map(|engine| engine.libraries().chooser_rows(LibraryKind::Symbol).map(|row| row.nickname.clone()).collect()).unwrap_or_default();
                self.symbol_editor.expanded.retain(|nickname| listed.contains(nickname));
                self.symbol_rows();
            }
            (Frame::FootprintEditor, Mail::ReloadLib) => {
                let listed: Vec<String> = self.engine.as_ref().map(|engine| engine.libraries().chooser_rows(LibraryKind::Footprint).map(|row| row.nickname.clone()).collect()).unwrap_or_default();
                self.footprint_editor.expanded.retain(|nickname| listed.contains(nickname));
                self.footprint_rows();
            }
            (Frame::Board, Mail::ReloadPlugins) => self.run(Action::RefreshPlugins),
            (Frame::Schematic, Mail::SchNavigateToSheet) => self.navigate_to_sheet_file(payload),
            _ => {}
        }
    }

    fn assign_footprints_mail(&mut self, payload: &str) {
        let Ok(root) = kelvin_engine::sexpr::parse(payload) else { return };
        if root.name() != "cvpcb_netlist" {
            return;
        }
        let Some(engine) = self.engine.as_ref() else { return };
        let known: HashSet<String> = match engine.query("footprint.assignments", &serde_json::json!({})) {
            Ok(answer) => answer["components"].as_array().into_iter().flatten().filter_map(|component| component["reference"].as_str().map(str::to_owned)).collect(),
            Err(_) => return,
        };
        let assignments: Vec<serde_json::Value> = root
            .children()
            .filter(|entry| entry.name() == "ref")
            .filter_map(|entry| {
                let reference = entry.atom(0)?.text().into_owned();
                let footprint = entry.child("fpid").and_then(|fpid| fpid.atom(0)).map(|atom| atom.text().into_owned()).unwrap_or_default();
                known.contains(&reference).then(|| serde_json::json!({ "reference": reference, "footprint": footprint }))
            })
            .collect();
        if assignments.is_empty() {
            return;
        }
        if let Err(error) = self.engine_apply(kelvin_engine::core::Call { command: "symbol.assign_footprints".into(), args: serde_json::json!({ "assignments": assignments }) }) {
            self.say(Kind::Refusal { near: None }, "Assign Footprints", error);
        }
    }

    fn select_library_by_uri(&mut self, kind: LibraryKind, payload: &str) {
        if payload.is_empty() {
            return;
        }
        let shown = if kind == LibraryKind::Symbol { View::Symbol } else { View::Footprint };
        if self.ui.view != shown {
            if kind == LibraryKind::Symbol {
                self.show_symbol_editor();
            } else {
                self.show_footprint_editor();
            }
        }
        let file = std::path::Path::new(payload);
        let library = if kind == LibraryKind::Symbol { file } else { file.parent().unwrap_or(file) };
        let Some(engine) = self.engine.as_ref() else { return };
        let row = engine.libraries().rows(kind).iter().find(|row| same_file(&row.path, library)).map(|row| (row.nickname.clone(), row.disabled));
        let (what, title) = match kind {
            LibraryKind::Symbol => ("symbol", "Symbol"),
            LibraryKind::Footprint => ("footprint", "Footprint"),
        };
        let Some((nickname, disabled)) = row else {
            let detail = format!("The current configuration does not include the {what} library '{}'.
Use Manage {title} Libraries to edit the configuration.", library.display());
            self.say(Kind::Refusal { near: None }, format!("Library not found in {what} library table."), detail);
            return;
        };
        if disabled {
            let detail = format!("The {what} library '{nickname}' is not enabled in the current configuration.
Use Manage {title} Libraries to edit the configuration.");
            self.say(Kind::Refusal { near: None }, format!("{title} library not enabled."), detail);
            return;
        }
        match kind {
            LibraryKind::Symbol => self.select_symbol_library(&nickname),
            LibraryKind::Footprint => {
                let name = file.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
                self.open_library_footprint(format!("{nickname}:{name}"), true);
            }
        }
    }

    fn navigate_to_sheet_file(&mut self, payload: &mut String) {
        let wanted = std::path::Path::new(payload.as_str()).to_path_buf();
        let found = self.schematic().and_then(|schematic| schematic.hierarchy.iter().position(|path| schematic.screens[path.screen].file == wanted));
        match found {
            Some(index) => {
                self.go_to_sheet(index);
                *payload = "success".to_owned();
            }
            None => payload.clear(),
        }
    }

    fn board_remote_command(&mut self, line: &str) {
        let Some((id, text)) = command(line) else { return };
        let auto_highlight = self.ui.pcbnew.base.params.cross_probing_auto_highlight;
        match id {
            "$CONFIG" => self.run(Action::ManageFootprintLibraries),
            "$CUSTOM_RULES" => {
                self.run(Action::BoardSetup);
                if let Some(setup) = self.setup.as_mut() {
                    setup.current = setup.page_index("Custom Rules");
                }
            }
            "$DRC" => self.run(Action::RunDrc),
            "$CLEAR" => {
                if self.net.is_some() || !self.also_nets.is_empty() {
                    self.clear_highlight();
                }
            }
            "$NET:" | "$NETS:" if auto_highlight => {
                let names: Vec<&str> = if id == "$NET:" { text.into_iter().collect() } else { text.into_iter().flat_map(|text| text.split(',')).map(str::trim).filter(|name| !name.is_empty()).collect() };
                let codes: Vec<i32> = names.iter().filter_map(|name| self.doc.nets.iter().find(|net| net.name == *name).map(|net| net.code)).collect();
                let Some(&first) = codes.first() else {
                    if id == "$NET:" {
                        self.set_net(None);
                    }
                    return;
                };
                self.set_net(Some(first));
                self.also_nets = codes.iter().copied().skip(1).collect();
                self.emphasize();
                self.frame_nets(&codes);
            }
            _ => {}
        }
    }

    fn frame_nets(&mut self, codes: &[i32]) {
        if !self.ui.pcbnew.base.params.cross_probing_center_on_items {
            return;
        }
        let Some(board) = self.board() else { return };
        let focus = codes.first().copied().unwrap_or(0);
        let mut ids: HashSet<Kiid> = HashSet::new();
        ids.extend(board.zones.iter().filter(|zone| zone.net == focus).map(|zone| zone.uuid));
        ids.extend(board.tracks.iter().enumerate().filter(|(index, _)| board.item_net(ItemRef::Track(*index as u32)) == focus).map(|(_, track)| track.uuid()));
        ids.extend(board.footprints.iter().flat_map(|footprint| footprint.pads.iter()).filter(|pad| pad.net == focus).map(|pad| pad.uuid));
        let Some(bounds) = self.pcb.as_ref().and_then(|pcb| pcb.bounds(&self.canvases[super::BOARD].scene, &ids)) else { return };
        if self.ui.view != View::Board {
            return;
        }
        if self.ui.pcbnew.base.params.cross_probing_zoom_to_fit {
            self.probe_to(bounds.0, bounds.1, false);
        } else {
            self.focus_on_location([(f64::from(bounds.0.x) + f64::from(bounds.1.x)) / 2.0, (f64::from(bounds.0.y) + f64::from(bounds.1.y)) / 2.0]);
        }
    }

    fn schematic_remote_command(&mut self, line: &str) {
        let Some((id, text)) = command(line) else { return };
        let params = &self.ui.pcbnew.base.params;
        match id {
            "$CONFIG" => self.run(Action::ManageSymbolLibraries),
            "$ERC" => self.run(Action::RunErc),
            "$NET:" if params.cross_probing_auto_highlight => self.highlight_schematic_net(text.unwrap_or("")),
            "$PART:" if params.cross_probing_on_selection => {
                if let Some(reference) = text {
                    let pad = line.split_once("$PAD:").and_then(|(_, rest)| rest.trim_start_matches([' ', '"']).split(|c: char| c == '"' || c.is_control()).next()).filter(|number| !number.is_empty());
                    self.probe_symbol_or_pin(reference, pad);
                }
            }
            _ => {}
        }
    }
}

pub fn lib_edit_scene(s: &mut State) {
    let Some(path) = s.engine.as_ref().and_then(|engine| engine.libraries().chooser_rows(LibraryKind::Symbol).nth(2).map(|row| row.path.to_string_lossy().into_owned())) else { return };
    let mut payload = path;
    s.express_mail(Frame::SymbolEditor, Mail::LibEdit, &mut payload);
}
