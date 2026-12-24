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

fn luminance(rgb: [f32; 4]) -> f32 {
    0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]
}

fn filter(image: &[Pixel], width: usize, step: usize, dst: &mut [[f32; 4]]) {
    let height = image.len() / width;
    dst.par_iter_mut().enumerate().for_each(|(i, output)| {
        let p = image[i];
        let (x, y) = (i % width, i / width);
        let l = luminance(p.light);
        let mut rgb = [0.0; 3];
        let mut total = 0.0;
        let mut variance = 0.0;
        let taps = |coord: usize, limit: usize| {
            let start = coord - (coord / step).min(2) * step;
            (start..=(coord + 2 * step).min(limit - 1)).step_by(step)
        };
        for v in taps(y, height) {
            for u in taps(x, width) {
                let q = image[v * width + u];
                if q.light[3] == 0.0 { continue; }
                let mut d = 0.0;
                for k in 0..3 {
                    d += 120.0 * (p.color[k] - q.color[k]).powi(2);
                    d += 32.0 * (p.normal[k] - q.normal[k]).powi(2);
                }
                let delta = luminance(q.light) - l;
                let noise = p.color[3] + q.color[3];
                d += delta * delta / (4.0 * noise + (0.025 * l + 0.0008).powi(2));
                d += (p.normal[3] - q.normal[3]).abs() * 75.0;
                let kernel = [1.0, 0.6666667, 0.16666667];
                let w = (-d).exp() * kernel[x.abs_diff(u) / step] * kernel[y.abs_diff(v) / step];
                total += w;
                variance += w * w * q.color[3];
                for (k, channel) in rgb.iter_mut().enumerate() {
                    *channel += q.light[k] * w;
                }
            }
        }
        let inv = 1.0 / total.max(1e-8);
        *output = [rgb[0] * inv, rgb[1] * inv, rgb[2] * inv, (variance * inv * inv).max(p.color[3] * 0.16)];
    });
}

pub(super) fn develop(mut image: Vec<Pixel>, width: usize, samples: u32) -> Vec<u8> {
    image.par_iter_mut().for_each(|p| {
        let alpha = p.light[3] / samples as f32;
        let coverage = p.light[3].max(1.0);
        p.light = p.light.map(|x| x / coverage);
        p.color = p.color.map(|x| x / coverage);
        p.normal = p.normal.map(|x| x / coverage);
        p.light[3] = alpha;
        p.color[3] = (p.color[3] - luminance(p.light).powi(2)).max(0.0) / (coverage - 1.0).max(1.0);
        let reflectance = luminance(p.color) + 0.025;
        p.color[3] /= reflectance * reflectance;
        for k in 0..3 {
            p.light[k] /= reflectance;
            p.color[k] = p.color[k].sqrt();
        }
    });
    let mut scratch = vec![[0.0; 4]; image.len()];
    for step in [1, 2, 4, 8] {
        filter(&image, width, step, &mut scratch);
        image.par_iter_mut().zip(&scratch).for_each(|(p, s)| {
            p.light[..3].copy_from_slice(&s[..3]);
            p.color[3] = s[3];
        });
    }
    drop(scratch);
    let mut out = vec![0; image.len() * 4];
    out.par_chunks_exact_mut(4).enumerate().for_each(|(i, pixel)| {
        let p = image[i];
        let reflectance = luminance(p.color.map(|c| c * c)) + 0.025;
        let rgb = [0, 1, 2].map(|k| (p.light[k] * reflectance * 1.12 - 0.003).max(0.0));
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
