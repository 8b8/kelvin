// Port of KiCad 10.0.8 pcbnew/pcb_io/fabmaster/import_fabmaster.cpp: readDouble, readInt, Read, detectType,
// processScaleFactor, getColFromName, getLayer and Process.

use std::path::Path;

use crate::io_error::IoError;
use crate::pcb::layer::{PcbLayerId, UNDEFINED_LAYER};

use super::model::{wx, Bytes, Fabmaster, SectionType};

pub type IoResult<T> = Result<T, IoError>;

const IU_PER_MM: f64 = 1e6;
const IU_PER_MILS: f64 = IU_PER_MM * 0.0254;

use crate::ctext::is_c_space;

fn skip_space(text: &[u8]) -> &[u8] {
    let start = text.iter().position(|&b| !is_c_space(b)).unwrap_or(text.len());
    &text[start..]
}

fn digits(text: &[u8]) -> usize {
    text.iter().take_while(|b| b.is_ascii_digit()).count()
}

pub fn read_double(text: &[u8]) -> f64 {
    let text = skip_space(text);
    let mut end = usize::from(matches!(text.first(), Some(b'+' | b'-')));
    let whole = digits(&text[end..]);
    end += whole;
    let mut fraction = 0;
    if text.get(end) == Some(&b'.') {
        fraction = digits(&text[end + 1..]);
        end += 1 + fraction;
    }
    if whole + fraction == 0 {
        return 0.0;
    }
    if matches!(text.get(end), Some(b'e' | b'E')) {
        let mut exponent = end + 1;
        exponent += usize::from(matches!(text.get(exponent), Some(b'+' | b'-')));
        let count = digits(&text[exponent..]);
        if count == 0 {
            return 0.0;
        }
        end = exponent + count;
    }
    std::str::from_utf8(&text[..end]).ok().and_then(|number| number.parse().ok()).unwrap_or(0.0)
}

fn leading_int(text: &[u8]) -> Option<(i64, usize)> {
    let start = text.len() - skip_space(text).len();
    let mut at = start;
    let negative = text.get(at) == Some(&b'-');
    at += usize::from(matches!(text.get(at), Some(b'+' | b'-')));
    let count = digits(&text[at..]);
    if count == 0 {
        return None;
    }
    let mut value: i64 = 0;
    for &digit in &text[at..at + count] {
        value = value.saturating_mul(10).saturating_add(i64::from(digit - b'0'));
    }
    Some((if negative { -value } else { value }, at + count))
}

pub fn read_int(text: &[u8]) -> i32 {
    leading_int(text).map_or(0, |(value, _)| value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
}

pub fn scan_ints(text: &[u8], values: &mut [i32]) -> usize {
    let mut rest = text;
    for (count, value) in values.iter_mut().enumerate() {
        let Some((number, used)) = leading_int(rest) else { return count };
        *value = number as i32;
        rest = &rest[used..];
    }
    values.len()
}

impl Fabmaster {
    pub fn read(&mut self, file: &Path) -> bool {
        let Ok(buffer) = std::fs::read(file) else { return false };
        self.filename = file.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
        let mut row: Vec<Bytes> = Vec::new();
        let mut cell: Bytes = Vec::new();
        let mut quoted = false;
        for &ch in &buffer {
            match ch {
                b'"' => {
                    if cell.is_empty() || cell[0] == b'"' {
                        quoted = !quoted;
                    }
                    cell.push(ch);
                }
                b'!' => {
                    if !quoted {
                        row.push(std::mem::take(&mut cell));
                    } else {
                        cell.push(ch);
                    }
                }
                b'\n' => {
                    if !cell.is_empty() {
                        row.push(std::mem::take(&mut cell));
                    }
                    cell.clear();
                    self.rows.push(std::mem::take(&mut row));
                    quoted = false;
                }
                b'\r' => {}
                _ => cell.push(ch.to_ascii_uppercase()),
            }
        }
        if !cell.is_empty() || !row.is_empty() {
            row.push(cell);
            self.rows.push(row);
        }
        true
    }

    pub fn detect_type(&mut self, offset: usize) -> SectionType {
        let Some(row) = self.rows.get(offset) else { return SectionType::UnknownExtract };
        if row.len() < 3 {
            return SectionType::UnknownExtract;
        }
        if row[0].last() != Some(&b'A') {
            return SectionType::UnknownExtract;
        }
        let strip = |cell: &Bytes| -> Bytes { cell.iter().copied().filter(|&c| c != b'_').collect() };
        let row1 = strip(&row[1]);
        let row2 = strip(&row[2]);
        let row3 = row.get(3).map(strip).unwrap_or_default();
        let (r1, r2, r3) = (row1.as_slice(), row2.as_slice(), row3.as_slice());
        if r1 == b"REFDES" && r2 == b"COMPCLASS" {
            return SectionType::ExtractRefdes;
        }
        if r1 == b"NETNAME" && r2 == b"REFDES" {
            return SectionType::ExtractNets;
        }
        if r1 == b"CLASS" && r2 == b"SUBCLASS" && r3.is_empty() {
            return SectionType::ExtractBasicLayers;
        }
        if r1 == b"GRAPHICDATANAME" && r2 == b"GRAPHICDATANUMBER" {
            return SectionType::ExtractGraphics;
        }
        if r1 == b"CLASS" && r2 == b"SUBCLASS" && r3 == b"GRAPHICDATANAME" {
            return SectionType::ExtractTraces;
        }
        if r1 == b"SYMNAME" && r2 == b"PINNAME" {
            return SectionType::FabmasterExtractPins;
        }
        if r1 == b"SYMNAME" && r2 == b"SYMMIRROR" && r3 == b"PINNAME" {
            return SectionType::ExtractPins;
        }
        if r1 == b"VIAX" && r2 == b"VIAY" {
            return SectionType::ExtractVias;
        }
        if r1 == b"SUBCLASS" && r2 == b"PADSHAPENAME" {
            return SectionType::ExtractPadShapes;
        }
        if r1 == b"PADNAME" {
            return SectionType::ExtractPadstacks;
        }
        if r1 == b"LAYERSORT" {
            return SectionType::ExtractFullLayers;
        }
        let message = format!("Unknown FABMASTER section {}:{} at row {offset}.", wx(r1), wx(r2));
        self.log.error(&message);
        SectionType::UnknownExtract
    }

    pub fn process_scale_factor(&mut self, row: usize) -> f64 {
        let mut retval = 0.0;
        let Some(cells) = self.rows.get(row) else { return -1.0 };
        if cells.len() < 11 {
            let message = format!("Invalid row size in J row {row}. Expecting 11 elements but found {}.", cells.len());
            self.log.error(&message);
            return -1.0;
        }
        let mut i = 7;
        while i < 10 && retval < 1.0 {
            let units = cells[i].to_ascii_uppercase();
            match units.as_slice() {
                b"MILS" => retval = IU_PER_MILS,
                b"MILLIMETERS" => retval = IU_PER_MM,
                b"MICRONS" => retval = IU_PER_MM * 10.0,
                b"INCHES" => retval = IU_PER_MILS * 1000.0,
                _ => {}
            }
            i += 1;
        }
        if retval < 1.0 {
            self.log.error("Could not find units value, defaulting to mils.");
            retval = IU_PER_MILS;
        }
        retval
    }

    pub fn get_col_from_name(&self, row: usize, name: &str) -> IoResult<usize> {
        let Some(header) = self.rows.get(row) else { return Ok(usize::MAX) };
        for (i, cell) in header.iter().enumerate() {
            if cell.iter().copied().filter(|&c| c != b'_').eq(name.bytes()) {
                return Ok(i);
            }
        }
        Err(IoError::new(format!("Could not find column label {name}.")))
    }

    pub fn get_layer(&self, name: &[u8]) -> PcbLayerId {
        self.layers.get(name).map_or(UNDEFINED_LAYER, |layer| PcbLayerId(layer.layerid))
    }

    pub fn log_row_size(&mut self, rownum: usize, expected: usize, found: usize) {
        let message = format!("Invalid row size in row {rownum}. Expecting {expected} elements but found {found}.");
        self.log.error(&message);
    }

    pub fn is_data_row(&self, rownum: usize) -> bool {
        self.rows.get(rownum).is_some_and(|row| !row.is_empty() && row[0] == b"S")
    }

    pub fn process(&mut self) -> IoResult<()> {
        let mut i = 0;
        while i < self.rows.len() {
            let retval = match self.detect_type(i) {
                SectionType::ExtractPadstacks => {
                    self.process_pad_stack_layers(i)?;
                    self.assign_layers();
                    self.process_pad_stacks(i)?
                }
                SectionType::ExtractFullLayers => self.process_layers(i)?,
                SectionType::ExtractBasicLayers => self.process_simple_layers(i)?,
                SectionType::ExtractVias => self.process_vias(i)?,
                SectionType::ExtractTraces => self.process_traces(i)?,
                SectionType::ExtractRefdes => self.process_footprints(i)?,
                SectionType::ExtractNets => self.process_nets(i)?,
                SectionType::ExtractGraphics => self.process_geometry(i)?,
                SectionType::ExtractPins => self.process_pins(i)?,
                SectionType::ExtractPadShapes => self.process_custom_pads(i)?,
                SectionType::UnknownExtract | SectionType::FabmasterExtractPins => 1,
            };
            i += retval.max(1) as usize;
        }
        Ok(())
    }
}

pub const NO_SECTION: i64 = -1;
