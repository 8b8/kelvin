use kelvin_engine::core::Engine;
use kelvin_render::export::Shot;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::Failure;
use crate::outputs::{self, Outputs, Reach};
use crate::picture::Image;

const OP: &str = "kelvin.export.render3d";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Side {
    Top,
    Bottom,
}

impl Side {
    fn word(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Bottom => "bottom",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Render3dArgs {
    #[serde(default = "top")]
    side: Side,
    #[serde(default)]
    file: String,
    #[serde(default = "wide")]
    width: u32,
    #[serde(default)]
    angled: bool,
    #[serde(default)]
    picture: bool,
}

fn top() -> Side {
    Side::Top
}

fn wide() -> u32 {
    1600
}

fn picture(engine: &Engine, side: Side, width: u32, angled: bool) -> Result<Image, String> {
    let board = outputs::board_path(engine, OP).map_err(|failure| failure.to_string())?;
    let flat = Shot { width, height: None, tilt_degrees: 0.0, turn_degrees: 0.0, bottom: side == Side::Bottom };
    let shot = if angled { Shot { tilt_degrees: Shot::default().tilt_degrees, turn_degrees: Shot::default().turn_degrees, ..flat } } else { flat };
    super::studio(engine, &board, shot)
}

pub(crate) fn render3d(engine: &Engine, reach: &Reach, written: &mut Outputs, args: Render3dArgs) -> Result<Value, Failure> {
    let board = outputs::board_path(engine, OP)?;
    let file = if args.file.is_empty() { format!("3d/{}-{}.png", outputs::stem(&board), args.side.word()) } else { args.file };
    let root = outputs::project_dir(engine, OP)?;
    let target = outputs::target(engine, OP, &file, "png")?;
    if reach.dry {
        return Ok(json!({ "would_write": file }));
    }
    let width = args.width.clamp(200, 4000);
    let image = picture(engine, args.side, width, args.angled).map_err(|cause| Failure::new("the 3D render failed", OP, cause, "try a smaller width, or export the board with kelvin.export.model"))?;
    let png = crate::picture::stack(&image, &[]).map_err(|cause| Failure::new("the 3D render failed", OP, cause, "try a smaller width, or export the board with kelvin.export.model"))?;
    written.write(OP, &target, &png)?;
    if args.picture {
        written.picture = Some(png);
        written.asked_to_show = true;
    }
    Ok(json!({ "file": super::shown(&root, &target), "side": args.side.word(), "size": [image.size.0, image.size.1] }))
}
