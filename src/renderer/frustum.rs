use glam::{Mat4, Vec3, Vec4};

use crate::physics::Aabb;

/// Six normalized clip planes extracted from a view-projection matrix,
/// matching the custom Vulkan `[0, 1]` depth convention.
#[derive(Clone, Copy, Debug)]
pub struct Frustum {
    planes: [[f32; 4]; 6],
}

impl Frustum {
    pub fn from_view_proj(vp: Mat4) -> Self {
        let row = |index: usize| {
            Vec4::new(
                vp.x_axis[index],
                vp.y_axis[index],
                vp.z_axis[index],
                vp.w_axis[index],
            )
        };
        let r0 = row(0);
        let r1 = row(1);
        let r2 = row(2);
        let r3 = row(3);

        // Vulkan clip space: x,y in [-w, w], z in [0, w].
        let raw = [
            r3 + r0, // left
            r3 - r0, // right
            r3 + r1, // bottom
            r3 - r1, // top
            r2,      // near (z >= 0)
            r3 - r2, // far (z <= w)
        ];
        let mut planes = [[0.0f32; 4]; 6];
        for (slot, plane) in planes.iter_mut().zip(raw) {
            let normal = Vec3::new(plane.x, plane.y, plane.z);
            let length = normal.length();
            if length > 1e-12 {
                *slot = [plane.x / length, plane.y / length, plane.z / length, plane.w / length];
            } else {
                *slot = [0.0, 0.0, 0.0, 1.0];
            }
        }
        Self { planes }
    }

    /// Conservative AABB test using the positive vertex of each plane.
    pub fn intersects_aabb(&self, aabb: &Aabb) -> bool {
        if !aabb.is_valid() {
            return false;
        }
        for plane in &self.planes {
            let normal = Vec3::new(plane[0], plane[1], plane[2]);
            let positive = Vec3::new(
                if normal.x >= 0.0 { aabb.max.x } else { aabb.min.x },
                if normal.y >= 0.0 { aabb.max.y } else { aabb.min.y },
                if normal.z >= 0.0 { aabb.max.z } else { aabb.min.z },
            );
            if normal.dot(positive) + plane[3] < 0.0 {
                return false;
            }
        }
        true
    }

    pub fn intersects_padded_aabb(&self, aabb: &Aabb, padding: f32) -> bool {
        let padding = padding.max(0.0);
        let padded = Aabb::from_min_max(aabb.min - Vec3::splat(padding), aabb.max + Vec3::splat(padding));
        self.intersects_aabb(&padded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::camera::{look_at_rh, perspective_rh_vk};
    use crate::scene::transform::Transform;
    use glam::Quat;

    #[test]
    fn frustum_contains_visible_and_rejects_hidden_aabbs() {
        let eye = Vec3::new(0.0, 0.0, 5.0);
        let view = look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        let proj = perspective_rh_vk(60.0_f32.to_radians(), 16.0 / 9.0, 0.1, 100.0);
        let frustum = Frustum::from_view_proj(proj * view);

        let in_front = Aabb::from_center_half_extents(Vec3::new(0.0, 0.0, 0.0), Vec3::splat(0.5));
        assert!(frustum.intersects_aabb(&in_front));

        let behind = Aabb::from_center_half_extents(Vec3::new(0.0, 0.0, 8.0), Vec3::splat(0.5));
        assert!(!frustum.intersects_aabb(&behind));

        let far_side = Aabb::from_center_half_extents(Vec3::new(80.0, 0.0, 0.0), Vec3::splat(0.5));
        assert!(!frustum.intersects_aabb(&far_side));

        let too_far = Aabb::from_center_half_extents(Vec3::new(0.0, 0.0, -150.0), Vec3::splat(0.5));
        assert!(!frustum.intersects_aabb(&too_far));
    }

    #[test]
    fn padded_aabb_keeps_off_screen_shadow_casters() {
        let eye = Vec3::new(0.0, 0.0, 5.0);
        let vp = perspective_rh_vk(60.0_f32.to_radians(), 1.0, 0.1, 100.0)
            * look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        let frustum = Frustum::from_view_proj(vp);
        // Just outside the right plane near the camera.
        let edge = Aabb::from_center_half_extents(Vec3::new(4.0, 0.0, 0.0), Vec3::splat(0.5));
        let tight = frustum.intersects_aabb(&edge);
        let padded = frustum.intersects_padded_aabb(&edge, 2.0);
        assert!(!tight || padded);
        assert!(padded);
    }

    #[test]
    fn rotated_world_aabb_enters_frustum_when_unrotated_aabb_is_behind_near_plane() {
        let eye = Vec3::new(0.0, 0.0, 5.0);
        let vp = perspective_rh_vk(60.0_f32.to_radians(), 16.0 / 9.0, 0.1, 100.0)
            * look_at_rh(eye, Vec3::ZERO, Vec3::Y);
        let frustum = Frustum::from_view_proj(vp);

        // Camera sits at z=5 looking toward -Z; the near plane is z=4.9.
        // The box center is 0.5 behind the camera (z=5.5). Rotating it 45
        // degrees around X extends its z half-extent from 0.5 to 0.707, so
        // its rotated corner crosses z=4.9 into the frustum.
        let mut transform = Transform::from_translation_rotation_scale(
            Vec3::new(0.0, 0.0, 5.5),
            Vec3::ZERO,
            Vec3::ONE,
        );
        transform.set_orientation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_4));
        let (min, max) = transform.transform_bounds(Vec3::splat(-0.5), Vec3::splat(0.5));
        assert!(min.z < 4.9, "rotated AABB must extend in front of near plane");
        let rotated_aabb = Aabb::from_min_max(min, max);
        assert!(
            frustum.intersects_aabb(&rotated_aabb),
            "rotated box must not be falsely culled"
        );

        // The axis-aligned (unrotated) bounds at the same center stay behind
        // the near plane and are culled; this proves the rotation is applied.
        let unrotated = Aabb::from_center_half_extents(Vec3::new(0.0, 0.0, 5.5), Vec3::splat(0.5));
        assert!(!frustum.intersects_aabb(&unrotated));
    }
}
