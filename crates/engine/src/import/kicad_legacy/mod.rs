// Port of KiCad 10.0.8 pcbnew/pcb_io/kicad_legacy and eeschema/sch_io/kicad_legacy: the KiCad formats before the
// S-expression files.

pub mod board;
mod board_items;
pub mod library;
mod cline;
mod footprint;
#[cfg(test)]
mod net_settings_tests;
pub mod schematic;
mod schematic_symbol;
pub mod schematic_write;

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IoError(pub String);

impl fmt::Display for IoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for IoError {}
