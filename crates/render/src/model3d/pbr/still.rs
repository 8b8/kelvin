use super::super::camera::{ProjectionType, TrackBall};
use super::super::glm;
use super::presets::Lighting;
use super::util::{TextureSpec, texture};
use super::{Instances, StudioHeadless, StudioScene, View};

pub const STILL_SAMPLES: u32 = 16;

fn disk(index: u32, count: u32) -> [f32; 2] {
    let angle = index as f32 * 2.3999631;
    let radius = ((index as f32 + 0.5) / count as f32).sqrt();
    [radius * angle.cos(), radius * angle.sin()]
}

pub(super) fn sample_light(light: &mut Lighting, sample: u32) {
    let [x, y] = disk(sample - 1, STILL_SAMPLES);
    let right = glm::normalize(glm::cross(light.key_dir, [0.0, 0.0, 1.0]));
    let up = glm::cross(right, light.key_dir);
    let shift = glm::add(glm::scale(right, x * 0.49), glm::scale(up, y * 0.36));
    light.key_dir = glm::normalize(glm::add(light.key_dir, shift));
    light.key_softness = 1.8;
}

fn exposure(camera: &TrackBall, index: u32, aperture: f32) -> TrackBall {
    let mut result = camera.clone();
    let sample = [(index as f32 + 0.5) / STILL_SAMPLES as f32, (index.reverse_bits() as f32 / 4294967296.0) + 0.5 / STILL_SAMPLES as f32];
    let lens = disk((index * 7) % STILL_SAMPLES, STILL_SAMPLES);
    let distance = (-camera.camera_pos[2]).max(0.1);
    for axis in 0..2 {
        let shift = (sample[axis] * 2.0 - 1.0) / camera.window_size[axis] as f32;
        if camera.projection_type == ProjectionType::Perspective {
            let offset = lens[axis] * aperture;
            result.view_matrix[3][axis] -= offset;
            result.projection_matrix[2][axis] -= shift + offset * camera.projection_matrix[axis][axis] / distance;
        } else {
            result.projection_matrix[3][axis] += shift;
        }
    }
    result
}

impl StudioHeadless {
    pub fn still(&mut self, scene: &StudioScene, view: &View, placed: &Instances, macro_lens: bool, mut proceed: impl FnMut(u32) -> bool) -> bool {
        let sum = texture(&self.device, TextureSpec {
            label: "studio exposure",
            size: self.size,
            layers: 1,
            mips: 1,
            samples: 1,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        }).create_view(&Default::default());
        let output = self.target.create_view(&Default::default());
        let aperture = if macro_lens { (scene.units_per_mm * 1.35).min(view.camera.camera_pos[2].abs() * 0.017) } else { 0.0 };
        for index in 0..STILL_SAMPLES {
            if !proceed(index) {
                return false;
            }
            let camera = exposure(view.camera, index, aperture);
            let sampled = View { camera: &camera, key: view.key.clone(), ..*view };
            let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("studio exposure") });
            self.studio.render_sample(&self.device, &self.queue, &mut encoder, scene, &sampled, &|| placed.clone(), self.size, &sum, index + 1);
            if index + 1 == STILL_SAMPLES {
                self.studio.resolve(&self.device, &mut encoder, &sum, &output);
            }
            let submitted = self.queue.submit([encoder.finish()]);
            self.device.poll(wgpu::PollType::Wait { submission_index: Some(submitted), timeout: None }).expect("GPU finishes the exposure");
        }
        proceed(STILL_SAMPLES)
    }
}
