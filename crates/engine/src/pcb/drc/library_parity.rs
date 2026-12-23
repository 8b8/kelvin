// Port of KiCad 10.0.8 pcbnew/drc/drc_test_provider_library_parity.cpp (Run), with the footprint library adapter
// of common/libraries/library_manager.cpp as `JobExportDrc` leaves it after `AsyncLoad` and `BlockUntilLoaded`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::font::strings::unescape_string;
use crate::project::env_vars::Environment;
use crate::project::user_settings_dir;

use crate::library::footprint::read_footprint;
use crate::library::tables::{add_common_settings, configured_rows};
use crate::library::{LibraryKind, LibraryRow};

use super::super::expr::item::ItemId;
use super::super::footprint::Footprint;
use super::super::layer::UNDEFINED_LAYER;
use super::code::DrcCode;
use super::footprint_needs_update::footprint_needs_update;
use super::provider::DrcRun;

#[derive(Debug, Clone, Default)]
pub struct FootprintLibraries {
    rows: Vec<LibraryRow>,
}

impl FootprintLibraries {
    pub fn load(project_dir: &Path) -> FootprintLibraries {
        FootprintLibraries::with_settings(project_dir, user_settings_dir().as_deref())
    }

    pub fn with_settings(project_dir: &Path, settings_dir: Option<&Path>) -> FootprintLibraries {
        let mut environment = Environment::from_process();
        add_common_settings(&mut environment, settings_dir);
        let display = project_dir.to_string_lossy();
        environment.set("KIPRJMOD", &if cfg!(windows) { display.replace('/', "\\") } else { display.into_owned() });
        FootprintLibraries { rows: configured_rows(LibraryKind::Footprint, settings_dir, Some(project_dir), &environment) }
    }

    pub fn lookup(&self, nickname: &str) -> Lookup {
        match self.rows.iter().find(|row| row.nickname == nickname) {
            None => Lookup::NoRow,
            Some(row) => Some(&row.path).filter(|dir| !row.disabled && row.library_type == "KiCad" && dir.is_dir()).map_or(Lookup::NotEnabled, |dir| Lookup::Loaded(dir.clone())),
        }
    }
}

pub enum Lookup {
    NoRow,
    NotEnabled,
    Loaded(PathBuf),
}

pub fn run(run: &mut DrcRun) -> bool {
    let libraries = &run.state.footprint_libraries;
    let board = run.board.board;
    let mut lookups: HashMap<String, Lookup> = HashMap::new();
    let mut cache: HashMap<(String, String), Option<Footprint>> = HashMap::new();
    for (index, footprint) in board.footprints.iter().enumerate() {
        if run.is_error_limit_exceeded(DrcCode::LibFootprintIssues) && run.is_error_limit_exceeded(DrcCode::LibFootprintMismatch) {
            return true;
        }
        if !run.report_progress_every(index, board.footprints.len(), 250) {
            return false;
        }
        let lib_name = &footprint.fpid.library;
        let fp_name = &footprint.fpid.item;
        if lib_name.is_empty() {
            continue;
        }
        let lookup = lookups.entry(lib_name.clone()).or_insert_with(|| libraries.lookup(lib_name));
        let mismatch_capped = run.is_error_limit_exceeded(DrcCode::LibFootprintMismatch);
        let parity = run.engine.footprints().parity(footprint.uuid, || match lookup {
            Lookup::NoRow => Some(Some((
                DrcCode::LibFootprintIssues,
                format!("The current configuration does not include the footprint library '{}'", unescape_string(lib_name)),
            ))),
            Lookup::NotEnabled => Some(Some((
                DrcCode::LibFootprintIssues,
                format!("The footprint library '{}' is not enabled in the current configuration", unescape_string(lib_name)),
            ))),
            Lookup::Loaded(dir) => {
                let library = cache.entry((lib_name.clone(), fp_name.clone())).or_insert_with(|| read_footprint(lib_name, fp_name, &dir.join(format!("{fp_name}.kicad_mod"))).ok());
                match library {
                    None => Some(Some((DrcCode::LibFootprintIssues, format!("Footprint '{fp_name}' not found in library '{lib_name}'")))),
                    Some(_) if mismatch_capped => None,
                    Some(library) => Some(
                        (footprint_needs_update(board, footprint, library, run.board.design.max_error) == Some(true))
                            .then(|| (DrcCode::LibFootprintMismatch, format!("Footprint '{fp_name}' does not match copy in library '{lib_name}'"))),
                    ),
                }
            }
        });
        let Some((code, message)) = parity.filter(|(code, _)| *code != DrcCode::LibFootprintMismatch || !run.is_error_limit_exceeded(DrcCode::LibFootprintMismatch)) else { continue };
        let item = ItemId::Footprint(index as u32);
        let mut violation = run.item(code, &[item], run.board.footprint_center(index), UNDEFINED_LAYER);
        violation.message = message;
        run.report_violation(violation);
    }
    true
}
