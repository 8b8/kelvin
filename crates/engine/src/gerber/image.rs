// Port of KiCad 10.0.8 gerbview/gerber_file_image.h, gerbview/gerber_draw_item.h, gerbview/dcode.h (data model, GetABPosition).

use std::collections::{BTreeMap, BTreeSet};

use super::macros::Macro;
use super::math::{IU_PER_MM, add, kiround, rotate_point};
use super::x2::{FileFunction, NetAttributes};
use crate::geom::V2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApertureKind {
    Circle,
    Rect,
    Oval,
    Polygon,
    Macro,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoleKind {
    None,
    Round,
    Rect,
}

#[derive(Clone, Debug)]
pub struct Aperture {
    pub number: i32,
    pub size: V2,
    pub kind: ApertureKind,
    pub drill: V2,
    pub hole: HoleKind,
    pub rotation: f64,
    pub edge_count: i32,
    pub in_use: bool,
    pub defined: bool,
    pub function: String,
    pub macro_index: Option<usize>,
    pub macro_params: Vec<f64>,
}

pub const DEFAULT_APERTURE_SIZE: i32 = 10000;
pub const FIRST_DCODE: i32 = 10;

impl Aperture {
    pub fn new(number: i32) -> Aperture {
        Aperture {
            number,
            size: V2::new(DEFAULT_APERTURE_SIZE, DEFAULT_APERTURE_SIZE),
            kind: ApertureKind::Circle,
            drill: V2::ZERO,
            hole: HoleKind::None,
            rotation: 0.0,
            edge_count: 0,
            in_use: false,
            defined: false,
            function: String::new(),
            macro_index: None,
            macro_params: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerParams {
    pub swap_axis: bool,
    pub mirror_a: bool,
    pub mirror_b: bool,
    pub scale: V2,
    pub offset: V2,
    pub rotation: f64,
}

impl Default for LayerParams {
    fn default() -> LayerParams {
        LayerParams { swap_axis: false, mirror_a: false, mirror_b: false, scale: V2::new(1, 1), offset: V2::ZERO, rotation: 0.0 }
    }
}

#[derive(Clone, Debug)]
pub enum Shape {
    Line { start: V2, end: V2 },
    Arc { start: V2, end: V2, center: V2 },
    Region { outline: Vec<V2> },
    Flash { position: V2 },
}

impl Shape {
    pub fn translate(&mut self, by: V2) {
        match self {
            Shape::Line { start, end } => {
                *start = add(*start, by);
                *end = add(*end, by);
            }
            Shape::Arc { start, end, center } => {
                *start = add(*start, by);
                *end = add(*end, by);
                *center = add(*center, by);
            }
            Shape::Region { outline } => {
                for point in outline {
                    *point = add(*point, by);
                }
            }
            Shape::Flash { position } => *position = add(*position, by),
        }
    }
}

#[derive(Clone, Debug)]
pub struct DrawItem {
    pub shape: Shape,
    pub size: V2,
    pub dcode: i32,
    pub clear: bool,
    pub layer_params: u32,
    pub attributes: u32,
    pub aperture_function: String,
}

#[derive(Debug, Default, Clone)]
pub struct GerberImage {
    pub items: Vec<DrawItem>,
    pub apertures: BTreeMap<i32, Aperture>,
    pub macros: Vec<Macro>,
    pub layer_params: Vec<LayerParams>,
    pub attributes: Vec<NetAttributes>,
    pub components: BTreeSet<String>,
    pub net_names: BTreeSet<String>,
    pub messages: Vec<String>,
    pub file_function: Option<FileFunction>,
    pub drill_comment_function: Option<FileFunction>,
    pub is_x2: bool,
    pub md5: String,
    pub part: String,
    pub image_name: String,
    pub image_negative: bool,
    pub image_justify_offset: V2,
    pub image_offset: V2,
    pub image_rotation: i32,
    pub display_offset: V2,
    pub display_rotation: f64,
    pub metric: bool,
    pub has_dcode: bool,
    pub has_missing_dcode: bool,
}

const MAX_MESSAGES: usize = 50;

pub fn push_message(messages: &mut Vec<String>, message: String) {
    if messages.len() < MAX_MESSAGES {
        messages.push(message);
    } else if messages.len() == MAX_MESSAGES {
        messages.push("Too many messages, some are skipped".to_string());
    }
}

impl GerberImage {
    pub fn add_message(&mut self, message: String) {
        push_message(&mut self.messages, message);
    }

    pub fn params_of(&self, item: &DrawItem) -> LayerParams {
        self.layer_params.get(item.layer_params as usize).copied().unwrap_or_default()
    }

    pub fn is_clear(&self, item: &DrawItem) -> bool {
        item.clear ^ self.image_negative
    }

    pub fn ab_position(&self, params: &LayerParams, point: V2) -> V2 {
        let mut ab = add(point, self.image_justify_offset);
        if params.swap_axis {
            ab = V2::new(ab.y, ab.x);
        }
        ab = add(ab, add(params.offset, self.image_offset));
        ab.x = kiround(ab.x.wrapping_mul(params.scale.x) as f64);
        ab.y = kiround(ab.y.wrapping_mul(params.scale.y) as f64);
        let rotation = params.rotation + self.image_rotation as f64;
        if rotation != 0.0 {
            ab = rotate_point(ab, -rotation);
        }
        if params.mirror_a {
            ab.x = ab.x.wrapping_neg();
        }
        if !params.mirror_b {
            ab.y = ab.y.wrapping_neg();
        }
        if self.display_rotation != 0.0 {
            ab = rotate_point(ab, self.display_rotation);
        }
        add(ab, self.display_offset)
    }

    pub fn set_draw_offset_and_rotation(&mut self, offset_mm: (f64, f64), rotation: f64) {
        self.display_offset = V2::new(kiround(offset_mm.0 * IU_PER_MM), kiround(offset_mm.1 * IU_PER_MM));
        self.display_rotation = rotation;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_display_rotation_turns_the_drawn_position_before_the_display_offset_moves_it() {
        let mut image = GerberImage::default();
        let params = LayerParams::default();
        let point = V2::new(100_000, 50_000);
        let plain = image.ab_position(&params, point);
        assert_eq!(plain, V2::new(100_000, -50_000), "the draw axis runs top to bottom");
        image.set_draw_offset_and_rotation((1.5, -2.0), 0.0);
        assert_eq!(image.display_offset, V2::new(150_000, -200_000));
        assert_eq!(image.ab_position(&params, point), V2::new(250_000, -250_000));
        image.set_draw_offset_and_rotation((0.0, 0.0), 90.0);
        assert_eq!(image.ab_position(&params, point), rotate_point(plain, 90.0));
        assert_eq!(image.ab_position(&params, point), V2::new(-50_000, -100_000));
        image.set_draw_offset_and_rotation((1.0, 1.0), 180.0);
        assert_eq!(image.ab_position(&params, point), V2::new(-100_000 + 100_000, 50_000 + 100_000));
    }

    #[test]
    fn a_d_code_that_is_selected_but_never_defined_is_not_in_the_aperture_list() {
        let text = "%FSLAX24Y24*%
%MOMM*%
%ADD10C,0.5*%
D10*
X0Y0D02*
X10000Y0D01*
D12*
X0Y10000D03*
M02*
";
        let image = crate::gerber::read_gerber(text.as_bytes()).unwrap();
        let listed: Vec<(i32, bool, bool)> = image.apertures.values().filter(|a| a.in_use || a.defined).map(|a| (a.number, a.defined, a.in_use)).collect();
        assert_eq!(listed, [(10, true, true)]);
        assert!(image.has_missing_dcode, "the file reports the missing definition of D12");
    }
}
