use bytemuck::{Pod, Zeroable};
use rayon::prelude::*;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub(super) struct Pixel {
    light: [f32; 4],
    color: [f32; 4],
    normal: [f32; 4],
}

fn display(x: f32) -> u8 {
    let v = if x < 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0 + 0.5) as u8
}

pub(super) fn develop(mut image: Vec<Pixel>, width: usize, samples: u32) -> Vec<u8> {
    let height = image.len() / width;
    image.par_iter_mut().for_each(|p| {
        let alpha = p.light[3] / samples as f32;
        let coverage = p.light[3].max(1.0);
        p.light = p.light.map(|x| x / coverage);
        p.color = p.color.map(|x| x / coverage);
        p.normal = p.normal.map(|x| x / coverage);
        p.light[3] = alpha;
    });
    let mut out = vec![0; image.len() * 4];
    out.par_chunks_exact_mut(4).enumerate().for_each(|(i, pixel)| {
        let p = image[i];
        let (x, y) = (i % width, i / width);
        let mut rgb = [0.0; 3];
        let mut total = 0.0;
        let radius = if samples < 32 { 3 } else { 2 };
        for v in y.saturating_sub(radius)..=(y + radius).min(height - 1) {
            for u in x.saturating_sub(radius)..=(x + radius).min(width - 1) {
                let q = image[v * width + u];
                let mut d = (x.abs_diff(u).pow(2) + y.abs_diff(v).pow(2)) as f32 * 0.19;
                for k in 0..3 {
                    d += 90.0 * (p.color[k].sqrt() - q.color[k].sqrt()).powi(2);
                    d += 24.0 * (p.normal[k] - q.normal[k]).powi(2);
                    d += 0.12 * samples as f32 * ((p.light[k] - q.light[k]) / (0.2 + p.light[k] + q.light[k])).powi(2);
                }
                d += (p.normal[3] - q.normal[3]).abs() * 30.0;
                let weight = (-d).exp();
                total += weight;
                for (k, channel) in rgb.iter_mut().enumerate() {
                    *channel += q.light[k] * weight;
                }
            }
        }
        rgb = rgb.map(|x| (x / total * 1.12 - 0.003).max(0.0));
        let peak = rgb[0].max(rgb[1]).max(rgb[2]);
        let shoulder = (peak - 0.54).max(0.0);
        let compressed = peak - shoulder + 0.45 * shoulder / (0.45 + shoulder);
        let white = 1.0 - 1.0 / (1.0 + 0.11 * shoulder);
        for k in 0..3 {
            pixel[k] = display(compressed * (white + (1.0 - white) * rgb[k] / peak.max(1e-6)));
        }
        pixel[3] = (p.light[3] * 255.0 + 0.5) as u8;
    });
    out
}
