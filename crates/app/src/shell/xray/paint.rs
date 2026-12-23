use kelvin_engine::pcb::layer::PcbLayerId;
use kelvin_render::{Emphasis, Handle, Scene};
use rune::Color;

use super::picture::{BARELY, Picture, Unit};

pub(super) const BINS: usize = 48;
const HEAT_COVER: f32 = 0.75;
const VEIL_FROM: f32 = 0.3;
const TRAIL_COVER: f32 = 0.6;

pub(super) fn ramp_at(ramp: &[Color; 4], share: f64) -> Color {
    let at = share.clamp(0.0, 1.0) as f32 * 3.0;
    let from = (at.floor() as usize).min(2);
    ramp[from].mix(ramp[from + 1], at - from as f32)
}

pub(super) fn paint(scene: &mut Scene, picture: &Picture, trail: Option<&Picture>, ramp: &[Color; 4], on_top: PcbLayerId) -> Vec<Handle> {
    let mut order = picture.draw_order(on_top);
    for layer in trail.iter().flat_map(|trail| trail.draw_order(on_top)) {
        if !order.contains(&layer) {
            order.insert(0, layer);
        }
    }
    let cover = |share: f64| match picture.unit {
        Unit::Celsius if share < BARELY => 0.0,
        Unit::Celsius => VEIL_FROM + (HEAT_COVER - VEIL_FROM) * share as f32,
        Unit::Millivolts if picture.veiled && share < BARELY => 0.0,
        Unit::Millivolts if picture.veiled => VEIL_FROM + (1.0 - VEIL_FROM) * share as f32,
        Unit::Millivolts => 1.0,
    };
    let mut palette = vec![[0.0; 4]];
    palette.extend((0..BINS).map(|bin| bin as f64 / (BINS - 1) as f64).map(|share| ramp_at(ramp, share).premul_srgb(cover(share))));
    palette.push(ramp_at(ramp, 0.0).premul_srgb(TRAIL_COVER));
    let mut handles = Vec::new();
    for (layer, id) in order.iter().zip(scene.overlay_layers(order.len())) {
        scene.set_layer_palette(id, palette.clone());
        let path: Vec<_> = trail.iter().flat_map(|trail| &trail.patches).filter(|patch| patch.layer == *layer).flat_map(|patch| patch.triangles.iter().zip(patch.outline_bits()).map(|(triangle, edges)| (patch.corners(triangle), edges))).collect();
        if !path.is_empty() {
            let handle = scene.insert_triangles(id, &path);
            scene.set_tint(handle, BINS as u32 + 1);
            scene.set_emphasis(handle, Emphasis::Keep);
            handles.push(handle);
        }
        let mut bins = vec![Vec::new(); BINS];
        for patch in picture.patches.iter().filter(|patch| patch.layer == *layer) {
            for (triangle, edges) in patch.triangles.iter().zip(patch.outline_bits()) {
                let value = triangle.iter().map(|&index| patch.values[index as usize]).sum::<f64>() / 3.0;
                let bin = (picture.share(patch, value) * (BINS - 1) as f64).round() as usize;
                bins[bin].push((patch.corners(triangle), edges));
            }
        }
        for (bin, triangles) in bins.iter().enumerate().filter(|(bin, triangles)| palette[bin + 1][3] > 0.0 && !triangles.is_empty()) {
            let handle = scene.insert_triangles(id, triangles);
            scene.set_tint(handle, bin as u32 + 1);
            scene.set_emphasis(handle, Emphasis::Keep);
            handles.push(handle);
        }
    }
    handles
}
