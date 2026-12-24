use kelvin_engine::core::Engine;
use kelvin_render::export::{Composition, Photo, Shot};
use kelvin_render::model3d::pbr::{Preset, PHOTO_SAMPLES};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::Failure;
use crate::outputs::{self, Outputs, Reach};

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
    side: Option<Side>,
    height: Option<u32>,
    shot: Option<String>,
    preset: Option<String>,
    samples: Option<u32>,
    fill: Option<u8>,
    #[serde(alias = "chip_names")]
    dress_parts: Option<bool>,
    #[serde(default)]
    file: String,
    #[serde(default = "wide")]
    width: u32,
    angled: Option<bool>,
    #[serde(default)]
    picture: bool,
}

fn wide() -> u32 {
    1600
}

fn options(args: &Render3dArgs) -> Result<(Shot, Photo), Failure> {
    let invalid = |reason| Failure::new("invalid Studio options", OP, reason, "use shot, or set side and angled");
    let manual = args.side.is_some() || args.angled.is_some();
    let preset = Preset::from_key(args.preset.as_deref().unwrap_or("auto")).ok_or_else(|| invalid("use auto, black-glass, stone, sun, colour, porcelain, dark, warm or diagonal"))?;
    let composition = match args.shot.as_deref() {
        Some(_) if manual => return Err(invalid("shot conflicts with side or angled")),
        None if manual => None,
        None => Some(Composition::for_preset(preset)),
        Some("hero") => Some(Composition::Hero),
        Some("rim") => Some(Composition::Rim),
        Some("macro") => Some(Composition::Macro),
        Some("diagonal") => Some(Composition::Diagonal),
        Some("editorial") => Some(Composition::Editorial),
        _ => return Err(invalid("shot must be hero, rim, macro, diagonal or editorial")),
    };
    let fill = args.fill.unwrap_or(Composition::DEFAULT_FILL);
    if !(50..=95).contains(&fill) || (manual && args.fill.is_some()) {
        return Err(invalid("use fill from 50 to 95 with an automatic camera"));
    }
    let samples = args.samples.unwrap_or(PHOTO_SAMPLES);
    if !(1..=4096).contains(&samples) || args.height.is_some_and(|h| !(1..=4000).contains(&h)) {
        return Err(invalid("use 1 to 4096 samples and a height from 1 to 4000"));
    }
    let width = args.width.clamp(200, 4000);
    let height = args.height.or_else(|| composition.map(|_| (width * 9 + 8) / 16));
    let flat = Shot { width, height, tilt_degrees: 0.0, turn_degrees: 0.0, bottom: args.side == Some(Side::Bottom) };
    let shot = if args.angled.unwrap_or(false) { Shot { tilt_degrees: Shot::default().tilt_degrees, turn_degrees: Shot::default().turn_degrees, ..flat } } else { flat };
    Ok((shot, Photo { composition, fill, preset, samples, dress_parts: args.dress_parts.unwrap_or(true) }))
}

pub(crate) fn render3d(engine: &Engine, reach: &Reach, written: &mut Outputs, args: Render3dArgs) -> Result<Value, Failure> {
    let board = outputs::board_path(engine, OP)?;
    let (shot, photo) = options(&args)?;
    let suffix = args.side.map_or("studio", Side::word);
    let file = if args.file.is_empty() { format!("3d/{}-{suffix}.png", outputs::stem(&board)) } else { args.file.clone() };
    let root = outputs::project_dir(engine, OP)?;
    let target = outputs::target(engine, OP, &file, "png")?;
    if reach.dry {
        return Ok(json!({ "would_write": file }));
    }
    let (image, bottom) = super::picture3d(engine, &board, shot, Some(photo)).map_err(|cause| Failure::new("the 3D render failed", OP, cause, "try a smaller width, or export the board with kelvin.export.model"))?;
    let side = if bottom { Side::Bottom } else { Side::Top }.word();
    let png = crate::picture::stack(&image, &[]).map_err(|cause| Failure::new("the 3D render failed", OP, cause, "try a smaller width, or export the board with kelvin.export.model"))?;
    written.write(OP, &target, &png)?;
    if args.picture {
        written.picture = Some(png);
        written.asked_to_show = true;
    }
    Ok(json!({ "file": super::shown(&root, &target), "side": side, "size": [image.size.0, image.size.1] }))
}
