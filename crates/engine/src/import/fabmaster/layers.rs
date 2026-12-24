// Port of KiCad 10.0.8 pcbnew/pcb_io/fabmaster/import_fabmaster.cpp: processPadStackLayers, processPadStacks,
// processSimpleLayers, assignLayers and processLayers.

use crate::pcb::layer::*;
use crate::pcb::padstack::PadShape;
use crate::pcb::units::ki_round;

use super::model::{contains, wx, Bytes, FabmasterLayer, Fabmaster, FmPad, FmPadLayer};
use super::read::{read_double, read_int, IoResult, NO_SECTION};

const UNSELECTED_LAYER: i32 = -2;
const USER_9: i32 = USER_1.0 + 16;

impl Fabmaster {
    pub fn process_pad_stack_layers(&mut self, row: usize) -> IoResult<i64> {
        let mut rownum = row + 2;
        if rownum >= self.rows.len() {
            return Ok(NO_SECTION);
        }
        let header_len = self.rows[row].len();
        let pad_num_col = self.get_col_from_name(row, "RECNUMBER")?;
        let pad_lay_col = self.get_col_from_name(row, "LAYER")?;
        while self.is_data_row(rownum) {
            let cells = &self.rows[rownum];
            if cells.len() != header_len {
                let found = cells.len();
                self.log_row_size(rownum, header_len, found);
                rownum += 1;
                continue;
            }
            let pad_num = cells[pad_num_col].clone();
            let pad_layer = cells[pad_lay_col].clone();
            if pad_layer == b"INTERNAL_PAD_DEF" || pad_layer == b"internal_pad_def" {
                rownum += 1;
                continue;
            }
            if pad_layer.first() == Some(&b'~') {
                break;
            }
            let layer = self.layers.entry(pad_layer.clone()).or_default();
            if layer.id == 0 {
                layer.name = pad_layer;
                layer.id = read_int(&pad_num);
                layer.conductive = true;
            }
            rownum += 1;
        }
        Ok(0)
    }

    pub fn process_pad_stacks(&mut self, row: usize) -> IoResult<i64> {
        let mut rownum = row + 2;
        if rownum >= self.rows.len() {
            return Ok(NO_SECTION);
        }
        let header_len = self.rows[row].len();
        let scale_factor = self.process_scale_factor(row + 1);
        if scale_factor <= 0.0 {
            return Ok(NO_SECTION);
        }
        let col = |name| self.get_col_from_name(row, name);
        let pad_name_col = col("PADNAME")?;
        let pad_num_col = col("RECNUMBER")?;
        let pad_lay_col = col("LAYER")?;
        let _pad_via_col = col("VIAFLAG")?;
        let pad_shape_col = col("PADSHAPE1")?;
        let pad_width_col = col("PADWIDTH")?;
        let pad_height_col = col("PADHGHT")?;
        let pad_xoff_col = col("PADXOFF")?;
        let pad_yoff_col = col("PADYOFF")?;
        let pad_shape_name_col = col("PADSHAPENAME")?;
        while self.is_data_row(rownum) {
            let cells = self.rows[rownum].clone();
            rownum += 1;
            let at = rownum - 1;
            if cells.len() != header_len {
                self.log_row_size(at, header_len, cells.len());
                continue;
            }
            let pad_name = &cells[pad_name_col];
            let pad_layer = &cells[pad_lay_col];
            let pad_shape = &cells[pad_shape_col];
            let pad_shapename = &cells[pad_shape_name_col];
            if pad_layer == b"INTERNAL_PAD_DEF" || pad_layer == b"internal_pad_def" {
                continue;
            }
            let recnum = ki_round(read_double(&cells[pad_num_col]));
            let layer = self.layers.get(pad_layer).map(|layer| (layer.conductive, layer.layerid));
            let pad = self.pads.entry(pad_name.clone()).or_insert_with(|| FmPad::new(pad_name.clone()));
            if pad_layer == b"~DRILL" {
                let drill_hit = ki_round((read_double(pad_shape) * scale_factor).abs());
                let drill_x = ki_round((read_double(&cells[pad_width_col]) * scale_factor).abs());
                let drill_y = ki_round((read_double(&cells[pad_height_col]) * scale_factor).abs());
                if drill_hit == 0 {
                    pad.drill = false;
                    continue;
                }
                pad.drill = true;
                if drill_x == drill_y {
                    pad.drill_size_x = drill_hit;
                    pad.drill_size_y = drill_hit;
                } else {
                    pad.drill_size_x = drill_x;
                    pad.drill_size_y = drill_y;
                }
                if pad_shapename.first() == Some(&b'P') {
                    pad.plated = true;
                }
                continue;
            }
            if pad_shape.is_empty() {
                continue;
            }
            let w = read_double(&cells[pad_width_col]) * scale_factor;
            let h = read_double(&cells[pad_height_col]) * scale_factor;
            if w > 0.0 && layer.is_some_and(|(conductive, _)| conductive) {
                pad.copper_layers.insert(pad_layer.clone());
            }
            if w <= 0.0 {
                continue;
            }
            if let Some((_, layerid)) = layer {
                if layerid == F_CU.0 {
                    pad.top = true;
                } else if layerid == B_CU.0 {
                    pad.bottom = true;
                }
            }
            if w > f64::from(i32::MAX) || h > f64::from(i32::MAX) {
                self.log.error(&format!("Invalid pad size in row {at}."));
                continue;
            }
            if pad_layer == b"~TSM" || pad_layer == b"~BSM" || pad_layer == b"~TSP" || pad_layer == b"~BSP" {
                continue;
            }
            if pad_layer.first() == Some(&b'~') {
                continue;
            }
            let layer_x_offset = ki_round(read_double(&cells[pad_xoff_col]) * scale_factor);
            let layer_y_offset = -ki_round(read_double(&cells[pad_yoff_col]) * scale_factor);
            if recnum == 1 {
                pad.x_offset = layer_x_offset;
                pad.y_offset = layer_y_offset;
            }
            if w > 0.0 && h > 0.0 {
                let mut layer_data = FmPadLayer {
                    width: ki_round(w),
                    height: ki_round(h),
                    x_offset: layer_x_offset,
                    y_offset: layer_y_offset,
                    ..FmPadLayer::default()
                };
                match pad_shape.as_slice() {
                    b"CIRCLE" => {
                        layer_data.height = layer_data.width;
                        layer_data.shape = PadShape::Circle;
                    }
                    b"RECTANGLE" => layer_data.shape = PadShape::Rectangle,
                    b"ROUNDED_RECT" => layer_data.shape = PadShape::RoundRect,
                    b"SQUARE" => {
                        layer_data.shape = PadShape::Rectangle;
                        layer_data.height = layer_data.width;
                    }
                    b"OBLONG" | b"OBLONG_X" | b"OBLONG_Y" => layer_data.shape = PadShape::Oval,
                    b"OCTAGON" => {
                        layer_data.shape = PadShape::Rectangle;
                        layer_data.is_octogon = true;
                    }
                    b"SHAPE" => {
                        layer_data.shape = PadShape::Custom;
                        layer_data.custom_name = pad_shapename.clone();
                    }
                    _ => {
                        let message =
                            format!("Unknown pad shape name '{}' on layer '{}' in row {at}.", wx(pad_shape), wx(pad_layer));
                        self.log.error(&message);
                        continue;
                    }
                }
                pad.layer_shapes.insert(pad_layer.clone(), layer_data.clone());
                if recnum == 1 {
                    pad.width = layer_data.width;
                    pad.height = layer_data.height;
                    pad.shape = layer_data.shape;
                    if layer_data.shape == PadShape::Custom {
                        pad.custom_name = pad_shapename.clone();
                    }
                }
            }
        }
        Ok((rownum - row) as i64)
    }

    pub fn process_simple_layers(&mut self, row: usize) -> IoResult<i64> {
        let mut rownum = row + 2;
        if rownum >= self.rows.len() {
            return Ok(NO_SECTION);
        }
        let header_len = self.rows[row].len();
        let scale_factor = self.process_scale_factor(row + 1);
        if scale_factor <= 0.0 {
            return Ok(NO_SECTION);
        }
        let layer_class_col = self.get_col_from_name(row, "CLASS")?;
        let layer_subclass_col = self.get_col_from_name(row, "SUBCLASS")?;
        while self.is_data_row(rownum) {
            let cells = &self.rows[rownum];
            if cells.len() != header_len {
                let found = cells.len();
                self.log_row_size(rownum, header_len, found);
                rownum += 1;
                continue;
            }
            let subclass = cells[layer_subclass_col].clone();
            let class = cells[layer_class_col].clone();
            let layer = self.layers.entry(subclass.clone()).or_default();
            layer.name = subclass;
            layer.conductive = class == b"ANTI ETCH" || class == b"ETCH";
            rownum += 1;
        }
        Ok((rownum - row) as i64)
    }

    pub fn assign_layers(&mut self) {
        let mut layer_order: Vec<(i32, Bytes)> = Vec::new();
        let mut next_user_layer = USER_1.0;
        let mut warnings = Vec::new();
        for (key, layer) in &mut self.layers {
            layer.layerid = UNSELECTED_LAYER;
            let name = layer.name.as_slice();
            let back = contains(name, b"B");
            if layer.conductive {
                layer_order.push((layer.id, key.clone()));
            } else if (contains(name, b"SILK") && !contains(name, b"AUTOSILK")) || contains(name, b"DISPLAY") {
                layer.layerid = if back { B_SILKS.0 } else { F_SILKS.0 };
            } else if contains(name, b"MASK") || contains(name, b"MSK") {
                layer.layerid = if back { B_MASK.0 } else { F_MASK.0 };
            } else if contains(name, b"PAST") {
                layer.layerid = if back { B_PASTE.0 } else { F_PASTE.0 };
            } else if contains(name, b"NCLEGEND") {
                layer.layerid = DWGS_USER.0;
            } else if !contains(name, b"AUTOSILK") {
                if next_user_layer <= USER_9 {
                    layer.layerid = next_user_layer;
                    next_user_layer += 2;
                } else {
                    warnings.push(format!("No user layer to put layer {}", wx(name)));
                }
            }
        }
        for warning in warnings {
            self.log.warning(&warning);
        }
        layer_order.sort_by_key(|(id, _)| *id);
        let count = layer_order.len();
        for (layeri, (_, key)) in layer_order.iter().enumerate() {
            let layer = self.layers.get_mut(key).expect("an ordered layer exists");
            layer.layerid = if layeri == 0 {
                F_CU.0
            } else if layeri == count - 1 {
                B_CU.0
            } else {
                layeri as i32 * 2 + 2
            };
        }
        for (name, layerid) in [("ASSEMBLY_TOP", F_FAB), ("ASSEMBLY_BOTTOM", B_FAB), ("PLACE_BOUND_TOP", F_CRTYD), ("PLACE_BOUND_BOTTOM", B_CRTYD)] {
            let key = name.as_bytes().to_vec();
            let layer = self.layers.entry(key.clone()).or_insert_with(|| FabmasterLayer { name: key, ..FabmasterLayer::default() });
            layer.layerid = layerid.0;
        }
    }

    pub fn process_layers(&mut self, row: usize) -> IoResult<i64> {
        let mut rownum = row + 2;
        if rownum >= self.rows.len() {
            return Ok(NO_SECTION);
        }
        let header_len = self.rows[row].len();
        let scale_factor = self.process_scale_factor(row + 1);
        if scale_factor <= 0.0 {
            return Ok(NO_SECTION);
        }
        let col = |name| self.get_col_from_name(row, name);
        let layer_sort_col = col("LAYERSORT")?;
        let layer_subclass_col = col("LAYERSUBCLASS")?;
        let _layer_art_col = col("LAYERARTWORK")?;
        let _layer_use_col = col("LAYERUSE")?;
        let layer_cond_col = col("LAYERCONDUCTOR")?;
        let _layer_er_col = col("LAYERDIELECTRICCONSTANT")?;
        let _layer_rho_col = col("LAYERELECTRICALCONDUCTIVITY")?;
        let layer_mat_col = col("LAYERMATERIAL")?;
        while self.is_data_row(rownum) {
            let cells = self.rows[rownum].clone();
            rownum += 1;
            if cells.len() != header_len {
                self.log_row_size(rownum - 1, header_len, cells.len());
                continue;
            }
            if cells[layer_mat_col] == b"AIR" {
                continue;
            }
            let mut layer = FabmasterLayer::default();
            if cells[layer_subclass_col].is_empty() {
                let prefix: &[u8] = if cells[layer_cond_col] != b"NO" { b"In.Cu" } else { b"Dielectric" };
                layer.name = [prefix, cells[layer_sort_col].as_slice()].concat();
            }
            self.layers.entry(layer.name.clone()).or_insert(layer);
        }
        Ok((rownum - row) as i64)
    }
}
