use ash::{Device, Instance, vk};
use glam::{Mat4, Vec3};

use crate::renderer::camera::{look_at_rh, orthographic_rh_vk};
use crate::renderer::post::{create_depth_target, destroy_depth_target, transition_image_layout};

pub struct ShadowTarget {
    pub resolution: u32,
    pub image: vk::Image,
    pub memory: vk::DeviceMemory,
    pub view: vk::ImageView,
    pub framebuffer: vk::Framebuffer,
    pub is_dummy: bool,
}

impl ShadowTarget {
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn new(
        device: &Device,
        instance: &Instance,
        physical_device: vk::PhysicalDevice,
        queue: vk::Queue,
        command_pool: vk::CommandPool,
        depth_format: vk::Format,
        resolution: u32,
        render_pass: vk::RenderPass,
    ) -> Self {
        unsafe {
            let is_dummy = resolution == 0;
            let size = resolution.max(1).min(8192);
            let (image, memory, view) = create_depth_target(
                device,
                instance,
                physical_device,
                depth_format,
                vk::Extent2D {
                    width: size,
                    height: size,
                },
            );
            transition_image_layout(
                device,
                queue,
                command_pool,
                image,
                vk::ImageAspectFlags::DEPTH,
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::AccessFlags::empty(),
                vk::AccessFlags::SHADER_READ,
            );

            let attachments = [view];
            let fb_info = vk::FramebufferCreateInfo::default()
                .render_pass(render_pass)
                .attachments(&attachments)
                .width(size)
                .height(size)
                .layers(1);
            let framebuffer = device
                .create_framebuffer(&fb_info, None)
                .expect("Failed to create shadow framebuffer");

            Self {
                resolution: if is_dummy { 0 } else { size },
                image,
                memory,
                view,
                framebuffer,
                is_dummy,
            }
        }
    }

    pub unsafe fn destroy(&self, device: &Device) {
        unsafe {
            device.destroy_framebuffer(self.framebuffer, None);
            destroy_depth_target(device, self.image, self.memory, self.view);
        }
    }
}

fn snap_to_texel(value: f32, texel: f32) -> f32 {
    if texel <= 0.0 || !value.is_finite() {
        return 0.0;
    }
    (value / texel).round() * texel
}

/// Build a depth-only directional shadow view-projection matrix.
///
/// Uses the custom `look_at_rh` + `orthographic_rh_vk` pair. The light-space
/// center is snapped to whole texels so the shadow map does not shimmer when
/// the focus moves.
pub fn directional_shadow_view_proj(
    sun_direction: Vec3,
    focus: Vec3,
    half_extent: f32,
    resolution: u32,
) -> Mat4 {
    let dir = sun_direction.normalize_or_zero();
    let dir = if dir.length_squared() > 0.5 {
        dir
    } else {
        Vec3::Y
    };
    let up_hint = if dir.y.abs() > 0.95 { Vec3::Z } else { Vec3::Y };
    let half = half_extent.max(0.1);
    let resolution = resolution.max(1) as f32;
    let texel = (2.0 * half) / resolution;

    // Rotation-only light basis looking from the sun toward the scene.
    let base_view = look_at_rh(Vec3::ZERO, -dir, up_hint);
    let focus_light = base_view.transform_point3(focus);
    let snapped_x = snap_to_texel(focus_light.x, texel);
    let snapped_y = snap_to_texel(focus_light.y, texel);

    let distance = (half * 2.0).max(10.0);
    let near = 0.1;
    let far = distance * 2.0 + half * 2.0;

    let snapped_view = Mat4::from_translation(Vec3::new(
        -snapped_x,
        -snapped_y,
        -(focus_light.z + distance),
    )) * base_view;
    let projection = orthographic_rh_vk(-half, half, -half, half, near, far);
    projection * snapped_view
}

pub fn shadow_uv_texel(resolution: u32) -> f32 {
    1.0 / resolution.max(1) as f32
}

/// Padding applied to caster bounds so off-screen objects still cast shadows
/// into the visible frustum.
pub const SHADOW_CASTER_PADDING: f32 = 1.5;

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec4;

    #[test]
    fn directional_shadow_matrix_covers_focus_and_snaps_texels() {
        let sun = Vec3::new(0.45, 0.8, 0.35).normalize();
        let focus = Vec3::new(3.25, 0.5, -2.75);
        let vp = directional_shadow_view_proj(sun, focus, 16.0, 2048);
        let clip = vp * Vec4::new(focus.x, focus.y, focus.z, 1.0);
        let ndc = clip / clip.w;
        assert!(ndc.x.abs() < 1e-3, "focus maps near shadow center: {}", ndc.x);
        assert!(ndc.y.abs() < 1e-3, "focus maps near shadow center: {}", ndc.y);
        assert!(ndc.z > 0.0 && ndc.z < 1.0, "focus inside depth range: {}", ndc.z);

        // A point near the focus stays inside the unit cube.
        let near = vp * Vec4::new(focus.x + 8.0, focus.y, focus.z, 1.0);
        let near_ndc = near / near.w;
        assert!(near_ndc.x.abs() <= 1.0 && near_ndc.y.abs() <= 1.0);
    }

    #[test]
    fn texel_snapping_is_stable_for_small_moves() {
        let sun = Vec3::new(0.2, 0.9, 0.1).normalize();
        let a = directional_shadow_view_proj(sun, Vec3::new(0.0, 0.0, 0.0), 16.0, 2048);
        let b = directional_shadow_view_proj(sun, Vec3::new(0.001, 0.0, 0.0), 16.0, 2048);
        let ta = a.w_axis;
        let tb = b.w_axis;
        assert!((ta.x - tb.x).abs() < 1e-3);
        assert!((ta.y - tb.y).abs() < 1e-3);
    }
}
