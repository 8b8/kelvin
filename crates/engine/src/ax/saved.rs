use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::Instant;

use serde::Deserialize;

use crate::core::rule_state::RuleState;
use crate::core::{DocId, Editor, Engine};
use crate::library::manager::LibraryManager;
use crate::parts::check::{footprint_messages, symbol_messages};
use crate::pcb::drc::incremental::{Outside, hash_bytes};
use crate::project::user_settings_dir;

use super::Slots;
use super::check::{CheckArgs, CheckCoverage, Checked, Report, library_line_at};

pub(super) struct SavedFiles {
    open: Option<(PathBuf, PathBuf)>,
    files: Vec<PathBuf>,
    project: Option<PathBuf>,
    default_project: bool,
    never_written: bool,
}

struct Live {
    rules: RuleState,
    libraries: LibraryManager,
    revision: u64,
    design: Option<String>,
}

pub(super) struct SavedCheck {
    files: SavedFiles,
    live: Live,
    args: CheckArgs,
    slots: Arc<Slots>,
}

#[derive(Debug, Clone, PartialEq)]
struct Inputs {
    board: PathBuf,
    files: Vec<PathBuf>,
    outside: Outside,
}

#[derive(Debug)]
pub(super) struct Kept {
    key: blake3::Hash,
    inputs: Inputs,
    report: Report,
    rules: RuleState,
}

impl SavedCheck {
    pub(super) fn of(engine: &Engine, args: &CheckArgs) -> SavedCheck {
        let live = Live { rules: RuleState::of(engine), libraries: engine.design().library_manager.share(), revision: engine.revision(), design: identity(engine) };
        SavedCheck { files: SavedFiles::of(engine, args.erc), live, args: args.clone(), slots: engine.ax_cache.0.clone() }
    }

    pub(super) fn report(self) -> Report {
        let started = Instant::now();
        let SavedCheck { files, live, args, slots } = self;
        let held = slots.saved.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let reused = held.filter(|kept| files.key(&args, &kept.inputs, &Digests::new()) == Some(kept.key));
        let (mut report, rules) = match reused {
            Some(kept) => (Report { took_ms: Some(started.elapsed().as_millis() as u64), ..kept.report.clone() }, Some(kept.rules.clone())),
            None => {
                let (report, rules, kept) = files.read(&args);
                if let Some(kept) = kept {
                    *slots.saved.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(kept));
                }
                (report, rules)
            }
        };
        report.coverage = report.coverage.map(|coverage| CheckCoverage { input: "saved", ..coverage });
        if let Some(rules) = rules {
            (report.rules_changed, report.rule_diff) = live.rules.changed_from(&rules, &live.libraries);
        }
        report.revision = live.revision;
        report.project = live.design;
        report
    }
}

pub(super) fn identity(engine: &Engine) -> Option<String> {
    let design = engine.design();
    let path = engine.project.as_ref().map(|project| project.path.clone()).or_else(|| checked_file(engine, false)).or_else(|| checked_file(engine, true));
    path.map(|path| path.to_string_lossy().into_owned()).or_else(|| Some(design.dir.to_string_lossy().into_owned()))
}

fn checked_file(engine: &Engine, erc: bool) -> Option<PathBuf> {
    let design = engine.design();
    if erc {
        design.schematic.as_ref().filter(|schematic| !schematic.screens.is_empty()).map(|_| design.file(DocId::Screen(0)).to_path_buf())
    } else {
        design.board.as_ref().map(|(path, _)| path.clone())
    }
}

impl SavedFiles {
    pub(super) fn of(engine: &Engine, erc: bool) -> SavedFiles {
        let project = engine.project.as_ref().map(|project| project.path.clone());
        let open = checked_file(engine, erc).filter(|file| file.is_file()).map(|file| (project.clone().filter(|project| project.is_file()).unwrap_or_else(|| file.clone()), file));
        let default_project = engine.holds_unwritten_project() || project.as_ref().is_some_and(|project| !project.is_file());
        let never_written = checked_file(engine, erc).is_some_and(|file| !file.is_file() && engine.disk.changed(std::slice::from_ref(&file)).is_empty());
        SavedFiles { open, project, default_project, never_written, files: engine.stamped_files() }
    }

    fn key(&self, args: &CheckArgs, inputs: &Inputs, read: &Digests) -> Option<blake3::Hash> {
        let (path, expected) = self.open.as_ref().filter(|_| !args.erc)?;
        let mut hasher = blake3::Hasher::new();
        hash_bytes(&mut hasher, serde_json::to_string(args).ok()?.as_bytes());
        hasher.update(&[u8::from(self.default_project)]);
        for file in [path, expected, &inputs.board] {
            hash_bytes(&mut hasher, file.as_os_str().as_encoded_bytes());
        }
        hash_bytes(&mut hasher, library_line_at(user_settings_dir().as_deref(), path.parent()).as_bytes());
        for file in &inputs.files {
            hash_bytes(&mut hasher, file.as_os_str().as_encoded_bytes());
            match read.get(file).copied().unwrap_or_else(|| digest(file)) {
                Some(digest) => {
                    hasher.update(b"F");
                    hasher.update(digest.as_bytes());
                }
                None => {
                    hasher.update(b"M");
                }
            }
        }
        inputs.outside.hash(&mut hasher, &inputs.board, std::env::vars_os());
        Some(hasher.finalize())
    }

    fn read(&self, args: &CheckArgs) -> (Report, Option<RuleState>, Option<Kept>) {
        let erc = args.erc;
        let checked = if erc { Checked::Erc } else { Checked::Drc };
        let unread = |why: String| (Report { unread: Some(why), ..Report::of_nothing(checked) }, None, None);
        let Some((path, expected)) = &self.open else {
            return match self.project.as_ref().filter(|project| project.is_file() && !self.never_written) {
                Some(project) => unread(format!("{} is there and the file to check beside it is not, so its rules cannot be compared", project.display())),
                None => (Report { not_checked: Some("no saved file to check"), ..Report::of_nothing(checked) }, None, None),
            };
        };
        let mut read = digests(&self.files);
        let read = Engine::open(path).map_err(|error| error.to_string()).and_then(|mut engine| {
            if self.default_project {
                engine.start_board_project();
            }
            if checked_file(&engine, erc).as_ref() != Some(expected) {
                return Err(format!("{} does not open {}", path.display(), expected.display()));
            }
            let opened: Vec<PathBuf> = SavedFiles::of(&engine, erc).files.into_iter().filter(|file| !read.contains_key(file)).collect();
            read.extend(digests(&opened));
            let aside = CheckArgs { saved: false, ..args.clone() };
            let report = engine.ax().check(&aside).map_err(|error| error.cause)?.run_aside();
            let rules = RuleState::of(&engine);
            if digests(read.keys()) != read {
                return Err("the files changed while they were read".to_owned());
            }
            let kept = inputs_of(&engine).filter(|_| report.unread.is_none()).and_then(|inputs| Some(Kept { key: self.key(args, &inputs, &read)?, inputs, report: report.clone(), rules: rules.clone() }));
            Ok((report, rules, kept))
        });
        match read {
            Ok((report, rules, kept)) => (report, Some(rules), kept),
            Err(why) => unread(why),
        }
    }
}

fn inputs_of(engine: &Engine) -> Option<Inputs> {
    if !engine.load_errors().is_empty() {
        return None;
    }
    let design = engine.design();
    let (board, loaded) = design.board.as_ref()?;
    let mut files = engine.stamped_files();
    if let Some(schematic) = &design.schematic {
        for (index, screen) in schematic.screens.iter().enumerate() {
            if screen.screen.load_error.is_some() || screen.file.extension().is_none_or(|extension| extension != "kicad_sch") {
                return None;
            }
            files.extend(screen.screen.sheets().map(|sheet| schematic.sheet_file(index, sheet)));
        }
    }
    let project = engine.project.as_ref();
    for base in project.map(|project| project.path.as_path()).into_iter().chain([board.as_path()]) {
        files.extend(["kicad_pro", "pro", "kicad_prl", "kicad_dru", "kicad_pcb", "kicad_sch"].map(|extension| base.with_extension(extension)));
    }
    let tables = |dir: &Path| ["fp-lib-table", "sym-lib-table", "kicad_common.json"].map(|name| dir.join(name));
    files.extend(tables(&design.dir));
    files.extend(user_settings_dir().as_deref().map(tables).into_iter().flatten());
    files.sort();
    files.dedup();
    Some(Inputs { board: board.clone(), files, outside: Outside::of(board, loaded, project.map(|project| &project.file)) })
}

type Digests = BTreeMap<PathBuf, Option<blake3::Hash>>;

fn digest(file: &Path) -> Option<blake3::Hash> {
    std::fs::read(file).ok().map(|bytes| blake3::Hasher::new().update_rayon(&bytes).finalize())
}

fn digests<'a>(files: impl IntoIterator<Item = &'a PathBuf>) -> Digests {
    files.into_iter().map(|file| (file.clone(), digest(file))).collect()
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveArgs {
    #[serde(default)]
    pub checked: Option<CheckedSave>,
    #[serde(default)]
    pub author: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckedSave {
    #[serde(default)]
    pub clean: bool,
    #[serde(default)]
    pub revision: Option<u64>,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub uncovered: bool,
}

impl Engine {
    pub fn setup_delta(&self) -> impl FnOnce(&Engine) -> Option<Vec<serde_json::Value>> + use<> {
        let before = RuleState::of(self);
        move |engine| RuleState::of(engine).changed_from(&before, &engine.design().library_manager).1
    }

    pub(super) fn checked_library_files(&self) -> Option<Vec<String>> {
        let libraries: Vec<DocId> = self.modified().iter().copied().filter(|doc| !matches!(doc, DocId::Board | DocId::Screen(_))).collect();
        if libraries.is_empty() {
            return None;
        }
        let root = self.design().dir.canonicalize().ok()?;
        let (edits, additions): (Vec<DocId>, Vec<DocId>) = libraries.into_iter().partition(|doc| self.is_checked_library_edit(*doc, &root));
        let mut files: Vec<String> = edits.iter().map(|doc| self.design().name(*doc)).collect();
        if !additions.is_empty() {
            files.extend(self.checked_library_additions(additions, &root)?);
        }
        Some(files)
    }

    fn is_checked_library_edit(&self, doc: DocId, root: &std::path::Path) -> bool {
        let design = self.design();
        let inside = |file: &std::path::Path| file.canonicalize().is_ok_and(|file| file.starts_with(root));
        let none_new = |before: Vec<String>, after: Vec<String>| after.iter().all(|message| before.contains(message));
        match doc {
            DocId::Footprint(_) => {
                let entry = design.library_footprint(doc);
                let (Some((file, saved)), Some(footprint)) = (&entry.on_disk, &entry.footprint) else { return false };
                entry.target.in_library && entry.board_origin.is_none() && *file == entry.file() && inside(file) && none_new(footprint_messages(saved), footprint_messages(footprint))
            }
            DocId::SymbolLib(index) => {
                let entry = &design.libraries[index];
                let new_file = entry.table_row.is_some() && entry.schematic_symbol.is_none() && !entry.file.exists() && entry.file.parent().is_some_and(inside);
                if new_file {
                    return entry.lib.symbols.iter().all(|symbol| symbol_messages(symbol).is_empty());
                }
                let Ok(saved) = crate::core::design::read_library(&entry.file) else { return false };
                let same_names = saved.symbols.len() == entry.lib.symbols.len() && entry.lib.symbols.iter().all(|symbol| saved.symbols.iter().any(|before| before.name == symbol.name));
                entry.table_row.is_none() && entry.schematic_symbol.is_none() && inside(&entry.file) && same_names
                    && entry.lib.symbols.iter().all(|symbol| saved.symbols.iter().find(|before| before.name == symbol.name).is_some_and(|before| none_new(symbol_messages(before), symbol_messages(symbol))))
            }
            _ => false,
        }
    }

    fn checked_library_additions(&self, additions: Vec<DocId>, root: &std::path::Path) -> Option<Vec<String>> {
        let design = self.design();
        let mut destinations = std::collections::BTreeSet::new();
        let mut footprints = std::collections::BTreeMap::new();
        let mut symbols = Vec::new();
        let mut documents = Vec::new();
        for doc in additions {
            match doc {
                DocId::Footprint(_) => {
                    let entry = design.library_footprint(doc);
                    let dir = &entry.target.dir;
                    let resolved = if dir.try_exists().ok()? {
                        dir.canonicalize().ok()?
                    } else {
                        dir.parent()?.canonicalize().ok()?.join(dir.file_name()?)
                    };
                    let path = entry.file();
                    if !entry.target.in_library || entry.on_disk.is_some() || entry.board_origin.is_some()
                        || !resolved.starts_with(root) || !destinations.insert(resolved.join(path.file_name()?))
                        || path.try_exists().ok()? || footprints.insert(entry.lib_id(), entry.footprint.as_ref()?).is_some() {
                        return None;
                    }
                }
                DocId::SymbolLib(index) => {
                    let entry = &design.libraries[index];
                    let path = entry.file.canonicalize().ok()?;
                    if entry.table_row.is_some() || entry.schematic_symbol.is_some() || !path.starts_with(root) || !destinations.insert(path) {
                        return None;
                    }
                    let saved = crate::core::design::read_library(&entry.file).ok()?;
                    let current = &entry.lib;
                    let count = saved.symbols.len();
                    if count >= current.symbols.len() {
                        return None;
                    }
                    if saved.version != current.version || saved.generator_version != current.generator_version || !current.symbols.starts_with(&saved.symbols) {
                        // Forced by KiCad: saving sorts symbols and rewrites the header, but the editor keeps insertion order and session IDs.
                        let mut prior = current.clone();
                        prior.symbols.truncate(count);
                        if crate::richio::text_mode(&crate::sch::write_symbol_lib(&prior)) != std::fs::read_to_string(&entry.file).ok()? {
                            return None;
                        }
                    }
                    symbols.extend(&current.symbols[count..]);
                }
                _ => return None,
            }
            documents.push(design.name(doc));
        }
        if symbols.is_empty() || symbols.len() != footprints.len() {
            return None;
        }
        for symbol in symbols {
            let id = &symbol.field(crate::sch::field::FieldId::Footprint)?.text.text;
            let footprint = footprints.remove(id)?;
            let check = crate::parts::check::verify(Some(symbol), Some(footprint));
            if check.pins == 0 || !check.clean() {
                return None;
            }
        }
        Some(documents)
    }

    pub fn checked_save_holds(&self, checked: &CheckedSave) -> Result<(), String> {
        let dirty = !self.modified().is_empty() || self.project_modified() || self.drc_rules_modified();
        if checked.clean {
            return if dirty { Err("the design changed after it was found to hold no unsaved change".to_owned()) } else { Ok(()) };
        }
        if checked.project != identity(self) {
            return Err("another project is open than the one that was checked".to_owned());
        }
        if checked.revision != Some(self.revision()) {
            return Err("the design changed after it was checked".to_owned());
        }
        if !checked.uncovered && self.modified().iter().any(|doc| !matches!(doc, DocId::Board | DocId::Screen(_))) && self.checked_library_files().is_none() {
            return Err("the save would write a file that no check covers".to_owned());
        }
        self.check_disk(&self.files_to_write(Editor::Board)).map_err(|error| error.to_string())
    }
}
