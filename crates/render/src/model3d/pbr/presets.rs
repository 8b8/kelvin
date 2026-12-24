use bytemuck::{Pod, Zeroable};
use kelvin_engine::pcb::export::step::component::srgb_to_linear;

use super::super::glm::{cross, normalize, Vec3};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Preset {
    #[default]
    Porcelain,
    DarkLab,
    WarmDesk,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Porcelain, Preset::DarkLab, Preset::WarmDesk];

    pub fn name(self) -> &'static str {
        match self {
            Preset::Porcelain => "Porcelain studio",
            Preset::DarkLab => "Dark lab",
            Preset::WarmDesk => "Warm desk",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Preset::Porcelain => "porcelain",
            Preset::DarkLab => "dark",
            Preset::WarmDesk => "warm",
        }
    }

    pub fn from_key(key: &str) -> Option<Preset> {
        Preset::ALL.into_iter().find(|preset| preset.key() == key)
    }

    pub fn backdrop(self) -> [[f32; 3]; 2] {
        match self {
            Preset::Porcelain => [[0.945, 0.943, 0.937], [0.865, 0.862, 0.855]],
            Preset::DarkLab => [[0.105, 0.11, 0.122], [0.045, 0.047, 0.054]],
            Preset::WarmDesk => [[0.78, 0.71, 0.62], [0.56, 0.47, 0.38]],
        }
    }

    pub fn next(self) -> Preset {
        let at = Preset::ALL.iter().position(|preset| *preset == self).unwrap_or(0);
        Preset::ALL[(at + 1) % Preset::ALL.len()]
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Softbox {
    center: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct EnvUniform {
    boxes: [Softbox; 6],
    zenith: [f32; 4],
    horizon: [f32; 4],
    ground: [f32; 4],
    params: [f32; 4],
}

pub struct Lighting {
    pub env: EnvUniform,
    pub key_dir: Vec3,
    pub key_color: [f32; 3],
    pub key_softness: f32,
    pub key_shadow: f32,
    pub diffuse_scale: f32,
    pub specular_scale: f32,
    pub exposure: f32,
    pub backdrop_top: [f32; 3],
    pub backdrop_bottom: [f32; 3],
    pub vignette: f32,
    pub contact_shadow: f32,
    pub soft_shadow: f32,
    pub mask_gain: f32,
    pub mask_gloss: f32,
}

struct Light {
    toward: Vec3,
    half_width: f32,
    half_height: f32,
    softness: f32,
    radiance: [f32; 3],
    falloff: f32,
}

fn softbox(light: &Light) -> Softbox {
    let center = normalize(light.toward);
    let helper = if center[2].abs() > 0.95 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
    let right = normalize(cross(helper, center));
    let [up_x, up_y, up_z] = cross(center, right);
    Softbox {
        center: [center[0], center[1], center[2], light.softness],
        right: [right[0], right[1], right[2], light.half_width],
        up: [up_x, up_y, up_z, light.half_height],
        color: [light.radiance[0], light.radiance[1], light.radiance[2], light.falloff],
    }
}

fn env(lights: &[Light], zenith: [f32; 4], [horizon_r, horizon_g, horizon_b]: [f32; 3], ground: [f32; 4]) -> EnvUniform {
    let mut uniform = EnvUniform { zenith, horizon: [horizon_r, horizon_g, horizon_b, 0.0], ground, ..EnvUniform::default() };
    for (slot, light) in uniform.boxes.iter_mut().zip(lights) {
        *slot = softbox(light);
    }
    uniform.params[0] = lights.len().min(6) as f32;
    uniform
}

fn scaled(color: [f32; 3], factor: f32) -> [f32; 3] {
    color.map(|c| c * factor)
}

fn linear(c: [f32; 3]) -> [f32; 3] {
    c.map(srgb_to_linear)
}

impl Preset {
    pub fn lighting(self) -> Lighting {
        match self {
            Preset::Porcelain => {
                let key_dir = normalize([-0.55, -0.45, 0.70]);
                Lighting {
                    env: env(
                        &[
                            Light { toward: [0.55, -0.1, 0.83], half_width: 0.75, half_height: 0.5, softness: 0.35, radiance: [2.6, 2.6, 2.56], falloff: 0.45 },
                            Light { toward: key_dir, half_width: 0.45, half_height: 0.6, softness: 0.3, radiance: [3.8, 3.75, 3.7], falloff: 0.4 },
                            Light { toward: [0.85, 0.45, 0.3], half_width: 0.08, half_height: 0.7, softness: 0.4, radiance: [5.0, 5.0, 5.0], falloff: 0.2 },
                            Light { toward: [0.6, -0.75, 0.35], half_width: 0.5, half_height: 0.4, softness: 0.5, radiance: [1.4, 1.4, 1.45], falloff: 0.3 },
                        ],
                        [0.30, 0.31, 0.33, 0.7],
                        [0.42, 0.42, 0.42],
                        [0.16, 0.16, 0.16, 0.25],
                    ),
                    key_dir,
                    key_color: [1.6, 1.58, 1.55],
                    key_softness: 6.0,
                    key_shadow: 0.85,
                    diffuse_scale: 1.0,
                    specular_scale: 1.0,
                    exposure: 1.2,
                    backdrop_top: linear(self.backdrop()[0]),
                    backdrop_bottom: linear(self.backdrop()[1]),
                    vignette: 0.35,
                    contact_shadow: 0.55,
                    soft_shadow: 0.35,
                    mask_gain: 1.9,
                    mask_gloss: 0.16,
                }
            }
            Preset::DarkLab => {
                let key_dir = normalize([-0.75, -0.35, 0.55]);
                Lighting {
                    env: env(
                        &[
                            Light { toward: key_dir, half_width: 0.4, half_height: 0.55, softness: 0.25, radiance: [6.0, 6.1, 6.4], falloff: 0.5 },
                            Light { toward: [0.75, 0.7, 0.25], half_width: 0.07, half_height: 0.8, softness: 0.4, radiance: [4.6, 5.0, 5.9], falloff: 0.2 },
                            Light { toward: [-0.45, 0.85, 0.3], half_width: 0.07, half_height: 0.8, softness: 0.4, radiance: [3.6, 3.9, 4.6], falloff: 0.2 },
                            Light { toward: [0.3, 0.45, 0.85], half_width: 0.35, half_height: 0.35, softness: 0.5, radiance: [1.2, 1.2, 1.3], falloff: 0.5 },
                        ],
                        [0.018, 0.02, 0.026, 0.6],
                        [0.03, 0.032, 0.038],
                        [0.012, 0.012, 0.014, 0.3],
                    ),
                    key_dir,
                    key_color: [2.2, 2.25, 2.4],
                    key_softness: 5.0,
                    key_shadow: 0.9,
                    diffuse_scale: 1.0,
                    specular_scale: 1.0,
                    exposure: 1.1,
                    backdrop_top: linear(self.backdrop()[0]),
                    backdrop_bottom: linear(self.backdrop()[1]),
                    vignette: 0.6,
                    contact_shadow: 0.6,
                    soft_shadow: 0.45,
                    mask_gain: 2.1,
                    mask_gloss: 0.14,
                }
            }
            Preset::WarmDesk => {
                let key_dir = normalize([-0.85, 0.2, 0.5]);
                Lighting {
                    env: env(
                        &[
                            Light { toward: key_dir, half_width: 0.6, half_height: 0.7, softness: 0.4, radiance: scaled([1.0, 0.9, 0.76], 7.5), falloff: 0.35 },
                            Light { toward: [0.45, 0.4, 0.8], half_width: 0.6, half_height: 0.6, softness: 0.5, radiance: scaled([1.0, 0.93, 0.84], 1.6), falloff: 0.5 },
                            Light { toward: [0.8, -0.4, 0.3], half_width: 0.15, half_height: 0.5, softness: 0.5, radiance: scaled([1.0, 0.85, 0.68], 4.5), falloff: 0.3 },
                        ],
                        [0.30, 0.27, 0.23, 0.6],
                        [0.45, 0.37, 0.29],
                        [0.22, 0.15, 0.09, 0.25],
                    ),
                    key_dir,
                    key_color: scaled([1.0, 0.88, 0.72], 2.3),
                    key_softness: 7.0,
                    key_shadow: 0.85,
                    diffuse_scale: 0.95,
                    specular_scale: 1.0,
                    exposure: 1.15,
                    backdrop_top: linear(self.backdrop()[0]),
                    backdrop_bottom: linear(self.backdrop()[1]),
                    vignette: 0.55,
                    contact_shadow: 0.6,
                    soft_shadow: 0.4,
                    mask_gain: 1.9,
                    mask_gloss: 0.16,
                }
            }
        }
    }
}
