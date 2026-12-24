use std::collections::BTreeMap;

use serde_json::json;

use crate::project::create::stub_schematic;
use crate::sch::eeschema_helpers::load_schematic_texts;
use crate::kiid::Kiid;

use super::args::Args;
use super::commit::Commit;
use super::design::DocId;
use super::CommandError;

pub(super) fn create(commit: &mut Commit, _: &Args) -> Result<(), CommandError> {
    let design = commit.design();
    if design.schematic.is_some() {
        return Err(CommandError::Refused("the design has a schematic already".into()));
    }
    design.open_board()?;
    let beside = commit.project().map_or_else(|| design.file(DocId::Board).to_path_buf(), |project| project.path.clone());
    let root = std::path::absolute(beside.with_extension("kicad_sch")).map_err(|error| CommandError::Refused(error.to_string()))?;
    if root.exists() {
        return Err(CommandError::Refused(format!("{} exists already; open the project that holds it", root.display())));
    }
    let sheets = BTreeMap::from([(root.clone(), stub_schematic(Kiid::random()).into_bytes())]);
    let loaded = load_schematic_texts(&root, None, sheets).map_err(|error| CommandError::Refused(error.to_string()))?;
    commit.new_schematic(loaded.schematic);
    commit.output(json!({ "document": commit.design().name(DocId::Screen(0)), "file": root.to_string_lossy() }));
    Ok(())
}
