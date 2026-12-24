// Port of KiCad 10.0.8 pcbnew/pcb_io/fabmaster/import_fabmaster.cpp: processLine, processArc, processCircle,
// processRectangle, processFigRectangle, processSquare, processOblong, processPolygon, processCross, processText and
// processGraphic.

use crate::geom::eda_angle::{EdaAngle as GeomAngle, FULL_CIRCLE};
use crate::geom::shape_arc::ShapeArc;
use crate::geom::shape_utils::make_regular_polygon_points_radius;
use crate::geom::V2;
use crate::pcb::text::HAlign;
use crate::pcb::trigo::{rotate_point_about, EdaAngle, ANGLE_0, ANGLE_360};
use crate::pcb::units::ki_round;

use super::model::{Fabmaster, GraphicArc, GraphicData, GraphicItem, GraphicShape, GraphicText};
use super::read::read_double;

fn scaled(text: &[u8], scale: f64) -> i32 {
    ki_round(read_double(text) * scale)
}

fn split<'a>(text: &'a [u8], delimiters: &[u8]) -> Vec<&'a [u8]> {
    let mut tokens = Vec::new();
    let (mut pos, mut last_pos) = (0, 0);
    while pos < text.len() {
        pos = text[last_pos.min(text.len())..].iter().position(|b| delimiters.contains(b)).map_or(text.len(), |p| p + last_pos);
        tokens.push(&text[last_pos..pos]);
        last_pos = pos + 1;
    }
    tokens
}

impl Fabmaster {
    fn process_line(data: &GraphicData, scale: f64) -> GraphicItem {
        let mut line = GraphicItem::new(GraphicShape::Line { end_x: scaled(&data.graphic_data3, scale), end_y: -scaled(&data.graphic_data4, scale) });
        line.start_x = scaled(&data.graphic_data1, scale);
        line.start_y = -scaled(&data.graphic_data2, scale);
        line.width = scaled(&data.graphic_data5, scale);
        line
    }

    fn process_arc(data: &GraphicData, scale: f64) -> GraphicItem {
        let start = V2::new(scaled(&data.graphic_data1, scale), -scaled(&data.graphic_data2, scale));
        let end = V2::new(scaled(&data.graphic_data3, scale), -scaled(&data.graphic_data4, scale));
        let center = V2::new(scaled(&data.graphic_data5, scale), -scaled(&data.graphic_data6, scale));
        let radius = scaled(&data.graphic_data7, scale);
        let width = scaled(&data.graphic_data8, scale);
        let clockwise = data.graphic_data9 != b"COUNTERCLOCKWISE";
        let vector = |p: V2| EdaAngle::from_vector(f64::from(p.x - center.x), f64::from(p.y - center.y));
        let startangle = vector(start).normalized();
        let endangle = vector(end).normalized();
        let mut angle = endangle - startangle;
        if clockwise && angle < ANGLE_0 {
            angle = angle + ANGLE_360;
        }
        if !clockwise && angle > ANGLE_0 {
            angle = angle - ANGLE_360;
        }
        if start == end {
            angle = -ANGLE_360;
        }
        let mid = rotate_point_about(start, center, EdaAngle(-angle.0 / 2.0));
        let arc = GraphicArc {
            end_x: end.x,
            end_y: end.y,
            center_x: center.x,
            center_y: center.y,
            radius,
            result: ShapeArc::new(start, mid, end, 0),
        };
        let mut item = GraphicItem::new(if start == end { GraphicShape::Circle(arc) } else { GraphicShape::Arc(arc) });
        item.start_x = start.x;
        item.start_y = start.y;
        item.width = width;
        item
    }

    fn process_circle(&mut self, data: &GraphicData, scale: f64) -> Option<GraphicItem> {
        let center = V2::new(scaled(&data.graphic_data1, scale), -scaled(&data.graphic_data2, scale));
        let size = V2::new(scaled(&data.graphic_data3, scale), scaled(&data.graphic_data4, scale));
        if size.x != size.y {
            self.log.error(&format!("Circle with unequal x and y radii (x={}, y={})", size.x, size.y));
            return None;
        }
        let radius = size.x / 2;
        let start = center - V2::new(radius, 0);
        let mid = center + V2::new(radius, 0);
        let arc = GraphicArc {
            end_x: start.x,
            end_y: start.y,
            center_x: center.x,
            center_y: center.y,
            radius,
            result: ShapeArc::new(start, mid, start, 0),
        };
        let mut item = GraphicItem::new(GraphicShape::Circle(arc));
        item.width = scaled(&data.graphic_data5, scale);
        item.start_x = start.x;
        item.start_y = start.y;
        Some(item)
    }

    fn process_rectangle(data: &GraphicData, scale: f64) -> GraphicItem {
        let mut rect = GraphicItem::new(GraphicShape::Rectangle {
            end_x: scaled(&data.graphic_data3, scale),
            end_y: -scaled(&data.graphic_data4, scale),
            fill: data.graphic_data5 == b"1",
        });
        rect.start_x = scaled(&data.graphic_data1, scale);
        rect.start_y = -scaled(&data.graphic_data2, scale);
        rect
    }

    fn process_fig_rectangle(data: &GraphicData, scale: f64) -> GraphicItem {
        let center_x = scaled(&data.graphic_data1, scale);
        let center_y = -scaled(&data.graphic_data2, scale);
        let size_x = scaled(&data.graphic_data3, scale);
        let size_y = scaled(&data.graphic_data4, scale);
        let mut rect = GraphicItem::new(GraphicShape::Rectangle {
            end_x: center_x + size_x / 2,
            end_y: center_y - size_y / 2,
            fill: data.graphic_data5 == b"1",
        });
        rect.start_x = center_x - size_x / 2;
        rect.start_y = center_y + size_y / 2;
        rect
    }

    fn process_oblong(data: &GraphicData, scale: f64) -> GraphicItem {
        let mut oblong = GraphicItem::new(GraphicShape::Oblong {
            oblong_x: data.graphic_dataname == b"OBLONG_X",
            size_x: scaled(&data.graphic_data3, scale),
            size_y: scaled(&data.graphic_data4, scale),
        });
        oblong.start_x = scaled(&data.graphic_data1, scale);
        oblong.start_y = -scaled(&data.graphic_data2, scale);
        oblong.width = scaled(&data.graphic_data5, scale);
        oblong
    }

    fn process_polygon(data: &GraphicData, scale: f64) -> GraphicItem {
        let c = (read_double(&data.graphic_data1) * scale, -read_double(&data.graphic_data2) * scale);
        let size_x = read_double(&data.graphic_data3) * scale;
        let radius = (size_x / 2.0) as i32;
        let mut across_corners = true;
        let mut pt0_angle = GeomAngle::degrees(90.0);
        let n_pts = match data.graphic_dataname.as_slice() {
            b"TRIANGLE_1" => 3,
            b"DIAMOND" => 4,
            b"HEXAGON_X" => {
                pt0_angle = GeomAngle::degrees(0.0);
                6
            }
            b"HEXAGON_Y" => 6,
            _ => {
                across_corners = false;
                pt0_angle = FULL_CIRCLE / 16.0;
                8
            }
        };
        let center = V2::new(c.0 as i32, c.1 as i32);
        let pts = make_regular_polygon_points_radius(center, n_pts, radius, across_corners, pt0_angle);
        let mut polygon = GraphicItem::new(GraphicShape::Polygon { pts });
        polygon.width = scaled(&data.graphic_data5, scale);
        polygon
    }

    fn process_cross(data: &GraphicData, scale: f64) -> GraphicItem {
        let mut cross = GraphicItem::new(GraphicShape::Cross { size_x: scaled(&data.graphic_data3, scale), size_y: scaled(&data.graphic_data4, scale) });
        cross.start_x = scaled(&data.graphic_data1, scale);
        cross.start_y = -scaled(&data.graphic_data2, scale);
        cross.width = scaled(&data.graphic_data5, scale);
        cross
    }

    fn process_text(&mut self, data: &GraphicData, scale: f64) -> GraphicItem {
        let orient = match data.graphic_data5.as_slice() {
            b"RIGHT" => HAlign::Right,
            b"CENTER" => HAlign::Center,
            _ => HAlign::Left,
        };
        let toks = split(&data.graphic_data6, b" \t");
        let (height, width, ital, thickness) = if toks.len() < 8 {
            self.log.error(&format!("Invalid token count. Expected 8 but found {}.", toks.len()));
            (0, 0, false, 0)
        } else {
            (scaled(toks[2], scale), scaled(toks[3], scale), read_double(toks[4]) != 0.0, scaled(toks[7], scale))
        };
        let mut text = GraphicItem::new(GraphicShape::Text(GraphicText {
            rotation: f64::from(ki_round(read_double(&data.graphic_data3))),
            mirror: data.graphic_data4 == b"YES",
            orient,
            height,
            thickness,
            ital,
            text: data.graphic_data7.clone(),
        }));
        text.start_x = scaled(&data.graphic_data1, scale);
        text.start_y = -scaled(&data.graphic_data2, scale);
        text.width = width;
        text
    }

    pub fn process_graphic(&mut self, data: &GraphicData, scale: f64) -> Option<GraphicItem> {
        match data.graphic_dataname.as_slice() {
            b"LINE" => Some(Self::process_line(data, scale)),
            b"ARC" => Some(Self::process_arc(data, scale)),
            b"CIRCLE" => self.process_circle(data, scale),
            b"RECTANGLE" => Some(Self::process_rectangle(data, scale)),
            b"FIG_RECTANGLE" | b"SQUARE" => Some(Self::process_fig_rectangle(data, scale)),
            b"OBLONG_X" | b"OBLONG_Y" => Some(Self::process_oblong(data, scale)),
            b"TRIANGLE_1" | b"DIAMOND" | b"HEXAGON_X" | b"HEXAGON_Y" | b"OCTAGON" => Some(Self::process_polygon(data, scale)),
            b"CROSS" => Some(Self::process_cross(data, scale)),
            b"TEXT" => Some(self.process_text(data, scale)),
            _ => None,
        }
    }
}
