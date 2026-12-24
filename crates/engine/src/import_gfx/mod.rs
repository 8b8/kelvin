pub mod buffer;
pub mod dxf;
pub mod dxflib;
pub mod gfx_import_utils;
pub mod import_mgr;
pub mod importer;
pub mod nanosvg;
pub mod pcb;
pub mod sch;
pub mod svg;
pub mod tinyspline;

#[cfg(test)]
mod buffer_tests;
#[cfg(test)]
mod dxf_tests;
#[cfg(test)]
mod nanosvg_tests;
#[cfg(test)]
mod svg_tests;

use crate::geom::vector2d::V2D;

use importer::GraphicsImporter;

pub fn import_svg(data: &[u8], scale: f64, importer: &mut impl GraphicsImporter) {
    let image = nanosvg::parse(data, "mm", svg::SVG_DPI);
    importer.set_scale(V2D::new(scale, scale));
    svg::import(&image).import_to(importer);
}

pub fn import_dxf(data: &[u8], scale: f64, importer: &mut impl GraphicsImporter, unit: dxf::DxfImportUnits) {
    let mut plugin = dxf::DxfPlugin::new(importer.line_width_mm(), unit);
    dxflib::Reader::new().read(data, &mut plugin);
    let (buffer, messages) = plugin.into_buffer();
    for message in messages {
        importer.report_msg(message);
    }
    importer.set_scale(V2D::new(scale, scale));
    buffer.import_to(importer);
}
