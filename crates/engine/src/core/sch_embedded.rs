// Port of KiCad 10.0.8 common/tool/embed_tool.cpp (EMBED_TOOL::AddFile, RemoveFile, ExtractFile) and common/embedded_files.cpp (EMBEDDED_FILES::AddFile from a disk file, RemoveFile) for the embedded files of the schematic.

use crate::core::FileArg;
use std::path::Path;

use crate::import::common::embedded_files::{compress_and_encode, decompress_and_decode};
use crate::pcb::embedded::EmbeddedFileType as BoardFileType;
use crate::sch::embedded::{EmbeddedFile, EmbeddedFileType};

use super::args::{ArgDef, ArgKind, Args};
use super::commands::CommandDef;
use super::commit::Commit;
use super::design::Design;
use super::pcb_embedded::type_of_extension;
use super::{CommandError, Engine};

pub const ADD_EMBEDDED_FILE: CommandDef = CommandDef {
    name: "sch.add_embedded_file",
    effects: &[],
    title: "Embed a file in the schematic",
    description: "Reads a file, compresses it and adds it to the embedded files of the schematic under its file name. The type comes from \
                  the extension as for board.add_embedded_file. A file with the same name stays as it is.",
    args: &[ArgDef::new("file", ArgKind::Text, "The file, absolute or relative to the project directory.").file(FileArg::Path).required()],
    kicad_actions: &[],
    run: add_embedded_file,
};

pub const REMOVE_EMBEDDED_FILE: CommandDef = CommandDef {
    name: "sch.remove_embedded_file",
    effects: &[],
    title: "Remove an embedded file from the schematic",
    description: "Removes the embedded file of that name from the schematic. A name that no file has changes nothing.",
    args: &[ArgDef::new("name", ArgKind::Text, "The name of the embedded file.").required()],
    kicad_actions: &[],
    run: remove_embedded_file,
};

pub const SET_EMBEDDED_FONTS: CommandDef = CommandDef {
    name: "sch.set_embedded_fonts",
    effects: &[],
    title: "Embed the fonts in the schematic file",
    description: "Sets the flag that makes the schematic file keep its embedded font files (the Embed fonts check box of the embedded files page of the schematic setup).",
    args: &[ArgDef::new("embed", ArgKind::Bool, "True to embed the fonts.").required()],
    kicad_actions: &[],
    run: set_embedded_fonts,
};

fn set_embedded_fonts(commit: &mut Commit, args: &Args) -> Result<(), CommandError> {
    if commit.design().schematic.is_none() {
        return Err(CommandError::Refused("the design has no schematic".to_string()));
    }
    let embed = args.bool("embed");
    commit.edit_schematic_embedded_files(|_, embedded_fonts| *embedded_fonts = embed);
    Ok(())
}

pub(super) fn file_type(name: &str) -> EmbeddedFileType {
    match type_of_extension(name) {
        BoardFileType::Datasheet => EmbeddedFileType::Datasheet,
        BoardFileType::Font => EmbeddedFileType::Font,
        BoardFileType::Model => EmbeddedFileType::Model,
        BoardFileType::Worksheet => EmbeddedFileType::Worksheet,
        BoardFileType::Other => EmbeddedFileType::Other,
    }
}

fn add_embedded_file(commit: &mut Commit, args: &Args) -> Result<(), CommandError> {
    embed_schematic_file(commit, args.text("file")).map(|_| ())
}

pub(super) fn read_embedded_file(design: &Design, file: &str) -> Result<EmbeddedFile, CommandError> {
    let path = design.dir.join(file);
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| CommandError::argument("file", "the path has no file name".to_string()))?;
    let data = std::fs::read(&path).map_err(|error| CommandError::Refused(format!("{}: {error}", path.display())))?;
    let (compressed_encoded_data, data_hash) = compress_and_encode(&data);
    Ok(EmbeddedFile { kind: file_type(&name), name, compressed_encoded_data, data_hash })
}

pub(super) fn extract(file: &EmbeddedFile, path: &Path) -> Result<(), String> {
    let (data, _) = decompress_and_decode(&file.compressed_encoded_data, &file.data_hash, true)
        .ok_or_else(|| format!("The embedded file '{}' does not decompress.", file.name))?;
    crate::atomic_file::write(path, &data).map_err(|error| format!("{}: {error}", path.display()))
}

pub(super) fn embed_schematic_file(commit: &mut Commit, file: &str) -> Result<String, CommandError> {
    if commit.design().schematic.is_none() {
        return Err(CommandError::Refused("the design has no schematic".to_string()));
    }
    let embedded = read_embedded_file(commit.design(), file)?;
    let name = embedded.name.clone();
    commit.edit_schematic_embedded_files(|files, _| {
        files.0.entry(embedded.name.clone()).or_insert(embedded);
    });
    Ok(name)
}

fn remove_embedded_file(commit: &mut Commit, args: &Args) -> Result<(), CommandError> {
    if commit.design().schematic.is_none() {
        return Err(CommandError::Refused("the design has no schematic".to_string()));
    }
    let name = args.text("name").to_string();
    commit.edit_schematic_embedded_files(|files, _| {
        files.0.remove(&name);
    });
    Ok(())
}

impl Engine {
    pub fn extract_schematic_embedded_file(&self, name: &str, path: &Path) -> Result<(), String> {
        let schematic = self.design.schematic.as_ref().ok_or("The design has no schematic.")?;
        let file = schematic.embedded_files.0.get(name).ok_or_else(|| format!("The schematic has no embedded file '{name}'."))?;
        extract(file, path)
    }
}
