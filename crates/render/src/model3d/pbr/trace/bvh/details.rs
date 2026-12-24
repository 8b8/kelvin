use kelvin_engine::pcb::layer::{B_CU, B_MASK, B_PASTE, F_CU, F_MASK, F_PASTE};
use kelvin_engine::pcb::pad::{Pad, PadAttrib, PadProp};
use kelvin_engine::pcb::padstack::PadShape;
use rustc_hash::FxHashMap;

use crate::model3d::glm::{add, cross, dot, mul_vec4, normalize, scale, sub, Mat4, Vec3};
use super::{Instances, Item, ModelArrays, StudioScene, Triangle, Zeroable};

fn pack(n: Vec3) -> u32 {
    u32::from_le_bytes([n[0], n[1], n[2], 0.0].map(|c| (c * 127.0).round() as i8 as u8))
}

pub(super) fn edges(triangles: &mut [Item<Triangle>]) {
    let mut pairs = FxHashMap::default();
    let key = |p: Vec3| p.map(|c| (c * 10000.0).round() as i32);
    for i in 0..triangles.len() {
        let Triangle { a, b, c, .. } = triangles[i].value;
        let n = normalize(cross(sub(b, a), sub(c, a)));
        for (k, [p, q]) in [[b, c], [c, a], [a, b]].into_iter().enumerate() {
            let mut ends = [key(p), key(q)];
            ends.sort_unstable();
            if let Some((j, l, other)) = pairs.insert(ends, (i, k, n)) {
                if dot(n, other).abs() < 0.92 {
                    triangles[i].value.edge[k] = pack(other);
                    triangles[j].value.edge[l] = pack(n);
                }
            }
        }
    }
}

fn transform(world: &Mat4, p: Vec3) -> Vec3 {
    let [x, y, z, _] = mul_vec4(world, [p[0], p[1], p[2], 1.0]);
    [x, y, z]
}

fn section(scene: &StudioScene, world: &Mat4, metal: &[Vec3]) -> [Vec<Vec3>; 2] {
    let mut cuts = [Vec::new(), Vec::new()];
    for tri in metal.chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|i| transform(world, tri[i]));
        for (cut, z) in cuts.iter_mut().zip(scene.surface_z) {
            for (p, q) in [(a, b), (b, c), (c, a)] {
                if (p[2] < z) != (q[2] < z) {
                    cut.push(add(p, scale(sub(q, p), (z - p[2]) / (q[2] - p[2]))));
                }
            }
        }
    }
    cuts
}

fn joint(pad: &Pad, side: usize, scene: &StudioScene, pins: &[Vec3], out: &mut Vec<Item<Triangle>>) {
    let (cu, mask, paste, up) = [(F_CU, F_MASK, F_PASTE, 1.0), (B_CU, B_MASK, B_PASTE, -1.0)][side];
    if pad.property != PadProp::None || !pad.is_on_layer(cu) || !pad.is_on_layer(mask) {
        return;
    }
    let through = pad.attribute == PadAttrib::Pth;
    if !through && !pad.is_on_layer(paste) {
        return;
    }
    let size = pad.size(cu);
    let half = [size.x, size.y].map(|x| x as f32 * 0.0000005);
    let small = half[0].min(half[1]);
    if small < 0.05 {
        return;
    }
    let round = match pad.shape(cu) {
        PadShape::RoundRect => 2.0 * small * pad.padstack.copper_layer(cu).shape.round_rect_radius_ratio as f32,
        PadShape::Rectangle => 0.0,
        PadShape::Oval | PadShape::Circle => small,
        _ => return,
    };
    let pos = pad.shape_pos(cu);
    let drill = pad.padstack.drill.size;
    if through && (pos != pad.pos || drill.x <= 0 || drill.y <= 0) {
        return;
    }
    let limit = if through { [drill.x, drill.y].map(|d| d as f32 * 0.0000005) } else { half };
    let unit = scene.units_per_mm;
    let center = [pos.x as f32 * 1e-6 * unit, -(pos.y as f32) * 1e-6 * unit, scene.surface_z[side]];
    let (s, c) = (pad.padstack.orientation.as_radians() as f32).sin_cos();
    let mut lo = half;
    let mut hi = half.map(|v| -v);
    let mut base = 1.0_f32;
    for &point in pins {
        let [x, y, z] = scale(sub(point, center), unit.recip());
        let xy = [c * x + s * y, c * y - s * x];
        if !(-0.04..=0.16).contains(&(up * z)) || xy[0].abs() > limit[0] + 0.015 || xy[1].abs() > limit[1] + 0.015 {
            continue;
        }
        base = base.min(z * up);
        for i in 0..2 {
            lo[i] = lo[i].min(xy[i]);
            hi[i] = hi[i].max(xy[i]);
        }
    }
    if base > 0.13 || (0..2).any(|i| hi[i] - lo[i] < 0.025) {
        return;
    }
    let height = (small * 0.61).min(if through { 0.42 } else { 0.16 }) + base.max(0.0);
    let ring = |i: usize, t: f32| {
        let corner = i / 3;
        let (y, x) = ((corner as f32 + (i % 3) as f32 / 2.0) * std::f32::consts::FRAC_PI_2).sin_cos();
        let signs = [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]][corner];
        let mut point = [0.0; 2];
        for k in 0..2 {
            let dir = [x, y][k];
            let radius = round.max(small * 0.24).min(small);
            let outer = ((half[k] - radius) * signs[k] + radius * dir) * 0.96;
            let inner = if signs[k] > 0.0 { hi[k] } else { lo[k] };
            let inset = (hi[k] - lo[k]) * 0.09;
            let pin = if through {
                (hi[k] + lo[k]) * 0.5 + (hi[k] - lo[k]) * 0.48 * dir
            } else {
                inner + inset * (dir - signs[k] * 1.25)
            };
            point[k] = pin + (outer - pin) * (1.0 - t).powi(2);
        }
        let [a, b] = point;
        let p = add(center, scale([a * c - b * s, a * s + b * c, up * (0.002 + height * t * t)], unit));
        let n = normalize([(x * c - y * s) * t, (x * s + y * c) * t, up * (1.0 - t)]);
        (p, pack(n))
    };
    for i in 0..12 {
        let j = (i + 1) % 12;
        for step in 0..4 {
            let t = step as f32 / 4.0;
            let (a, b, c, d) = (ring(i, t), ring(j, t), ring(j, t + 0.25), ring(i, t + 0.25));
            for [(a, na), (b, nb), (c, nc)] in [[a, b, c], [a, c, d]] {
                out.push(Triangle { a, b, c, na, nb, nc, material: 4, ..Triangle::zeroed() }.item());
            }
        }
    }
}

pub(super) fn assembly(scene: &StudioScene, arrays: &ModelArrays, placed: &Instances, out: &mut Vec<Item<Triangle>>) {
    for draw in &placed.draws {
        let mesh = &scene.meshes[draw.mesh];
        let mut contacts = Vec::new();
        for part in &mesh.parts {
            let start = (mesh.first_index + part.first_index) as usize;
            for &index in &arrays.indices[start..start + part.index_count as usize] {
                let v = arrays.vertices[index as usize];
                if part.material.metallic > 0.5 {
                    contacts.push(v.position);
                }
            }
        }
        let mut vertices = contacts.clone();
        vertices.sort_unstable_by(|a,b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])).then(a[2].total_cmp(&b[2])));
        vertices.dedup();
        for id in draw.instances.clone() {
            let inst = &placed.data[id as usize];
            let fp = &scene.design.footprints[inst.params[2] as usize];
            if fp.is_dnp() || fp.models.iter().any(|m| m.filename.contains("synth_")) {
                continue;
            }
            let side = usize::from(fp.is_flipped());
            let pins: Vec<_> = vertices.iter().map(|&p| transform(&inst.world, p))
                .filter(|p| (p[2] - scene.surface_z[side]).abs() <= scene.units_per_mm * 0.16).collect();
            let mut cuts = None;
            for pad in &fp.pads {
                match pad.attribute {
                    PadAttrib::Smd if !pins.is_empty() => joint(pad, side, scene, &pins, out),
                    PadAttrib::Pth => {
                        let sections = cuts.get_or_insert_with(|| section(scene, &inst.world, &contacts));
                        for (face, points) in sections.iter().enumerate() {
                            joint(pad, face, scene, points, out);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}
