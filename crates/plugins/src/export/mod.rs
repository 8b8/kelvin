mod blender;
mod delivery;
mod fab;
mod fab_check;
mod ibom;
mod layers;
mod model;
mod render3d;

pub(crate) use blender::blender;
pub use delivery::publish_package;
pub(crate) use fab::fab;
pub use fab_check::check_fab_package;
pub(crate) use fab_check::{FabCheckArgs, fab_check};
pub(crate) use ibom::ibom;
pub(crate) use layers::layers;
pub(crate) use model::model;
pub(crate) use render3d::render3d;

use std::path::Path;

use kelvin_engine::core::Engine;
use kelvin_engine::pcb::export::Reporter;
use kelvin_render::export::{Input, Shot, studio_picture};

use crate::picture::Image;

fn studio(engine: &Engine, board: &Path, shot: Shot) -> Result<Image, String> {
    let name = board.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let input = Input { board: engine.design().pcb(), project: engine.project.as_ref(), file: board, name: &name };
    let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| studio_picture(&input, shot, &mut Reporter::default())));
    match drawn {
        Ok(Ok((size, rgba))) => Ok(Image { size, rgba }),
        Ok(Err(error)) => Err(error.to_string()),
        Err(_) => Err("this machine has no graphics adapter that can draw it".to_owned()),
    }
}

fn shown(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).display().to_string()
}
