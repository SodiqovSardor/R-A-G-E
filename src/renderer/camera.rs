use glam::{Mat4, Quat, Vec3, Vec4};
use winit::keyboard::KeyCode;

use crate::input::Input;
use crate::physics::Ray;

const PITCH_LIMIT: f32 = std::f32::consts::FRAC_PI_2 - 0.01;

/// Additive camera offsets (recoil, shake, zoom) applied on top of the base
/// camera fields in `view_projection`, `forward` and `center_ray`. Base fields
/// stay untouched.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraOffset {
    /// Additive pitch in radians (clamped with the base pitch).
    pub pitch: f32,
    /// Additive yaw in radians.
    pub yaw: f32,
    /// Additive roll in radians.
    pub roll: f32,
    /// Additive vertical field of view in radians.
    pub fov: f32,
    /// Additive world-space eye offset (shake).
    pub position: Vec3,
}

#[derive(Clone, Copy)]
pub struct Camera {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// Base roll in radians around the forward axis.
    pub roll: f32,
    pub fov_y_radians: f32,
    pub near: f32,
    pub far: f32,
    pub aspect: f32,
    pub move_speed: f32,
    pub mouse_sensitivity: f32,
    /// Additive offsets applied without changing the base fields above.
    pub offset: CameraOffset,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            eye: Vec3::new(0.0, 2.0, 5.0),
            yaw: 0.0,
            pitch: -0.2,
            roll: 0.0,
            fov_y_radians: 60.0_f32.to_radians(),
            near: 0.1,
            far: 100.0,
            aspect: 16.0 / 9.0,
            move_speed: 4.0,
            mouse_sensitivity: 0.0025,
            offset: CameraOffset::default(),
        }
    }
}

fn finite_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

impl Camera {
    pub fn set_aspect(&mut self, width: f32, height: f32) {
        if height > 0.0 {
            self.aspect = width / height;
        }
    }

    fn effective_pitch(&self) -> f32 {
        (self.pitch + finite_or_zero(self.offset.pitch)).clamp(-PITCH_LIMIT, PITCH_LIMIT)
    }

    fn effective_yaw(&self) -> f32 {
        self.yaw + finite_or_zero(self.offset.yaw)
    }

    fn effective_roll(&self) -> f32 {
        self.roll + finite_or_zero(self.offset.roll)
    }

    fn effective_fov(&self) -> f32 {
        (self.fov_y_radians + finite_or_zero(self.offset.fov)).max(1e-3)
    }

    fn effective_eye(&self) -> Vec3 {
        let position = self.offset.position;
        if position.is_finite() {
            self.eye + position
        } else {
            self.eye
        }
    }

    pub fn forward(&self) -> Vec3 {
        let yaw = self.effective_yaw();
        let pitch = self.effective_pitch();
        let cos_pitch = pitch.cos();
        Vec3::new(
            -yaw.sin() * cos_pitch,
            pitch.sin(),
            -yaw.cos() * cos_pitch,
        )
    }

    pub fn look(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * self.mouse_sensitivity;
        self.pitch -= dy * self.mouse_sensitivity;
        self.pitch = self.pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    pub fn update(&mut self, input: &Input, dt: f32) {
        let forward = Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos());
        let right = Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin());

        let mut movement = Vec3::ZERO;
        if input.is_key_down(KeyCode::KeyW) {
            movement += forward;
        }
        if input.is_key_down(KeyCode::KeyS) {
            movement -= forward;
        }
        if input.is_key_down(KeyCode::KeyD) {
            movement += right;
        }
        if input.is_key_down(KeyCode::KeyA) {
            movement -= right;
        }
        if input.is_key_down(KeyCode::Space) {
            movement += Vec3::Y;
        }
        if input.is_key_down(KeyCode::ShiftLeft) || input.is_key_down(KeyCode::ShiftRight) {
            movement -= Vec3::Y;
        }

        if movement.length_squared() > 0.0 {
            self.eye += movement.normalize() * self.move_speed * dt;
        }
    }

    pub fn view_projection(&self) -> Mat4 {
        let eye = self.effective_eye();
        let forward = self.forward();
        let roll = self.effective_roll();
        let up = if roll.abs() > 1e-6 {
            Quat::from_axis_angle(forward, roll) * Vec3::Y
        } else {
            Vec3::Y
        };
        perspective_rh_vk(self.effective_fov(), self.aspect, self.near, self.far)
            * look_at_rh(eye, eye + forward, up)
    }

    /// Ray from the camera eye through the center of the screen.
    pub fn center_ray(&self) -> Ray {
        Ray::new(self.effective_eye(), self.forward())
    }

    /// Ray from the camera eye through a screen pixel.
    /// Screen coordinates use a top-left origin with y pointing down.
    #[allow(dead_code)] // Public picking helper reserved for games.
    pub fn screen_point_to_ray(
        &self,
        screen_x: f32,
        screen_y: f32,
        width: f32,
        height: f32,
    ) -> Ray {
        if width <= 0.0 || height <= 0.0 {
            return self.center_ray();
        }
        let ndc_x = (screen_x / width) * 2.0 - 1.0;
        let ndc_y = (screen_y / height) * 2.0 - 1.0;
        let inverse = self.view_projection().inverse();
        let near = inverse.project_point3(Vec3::new(ndc_x, ndc_y, 0.0));
        let far = inverse.project_point3(Vec3::new(ndc_x, ndc_y, 1.0));
        let direction = far - near;
        if direction.length_squared() <= 1e-12 {
            return self.center_ray();
        }
        Ray::new(self.effective_eye(), direction)
    }

    /// Point the camera at a world-space target without moving the eye.
    pub fn look_at(&mut self, target: Vec3) {
        let direction = target - self.eye;
        let length_sq = direction.length_squared();
        if length_sq <= 1e-12 {
            return;
        }
        let direction = direction / length_sq.sqrt();
        self.pitch = direction.y.clamp(-1.0, 1.0).asin().clamp(-PITCH_LIMIT, PITCH_LIMIT);
        self.yaw = (-direction.x).atan2(-direction.z);
    }

    /// Smoothly move the eye to `target + offset` and look at `target`.
    #[allow(dead_code)] // Public follow-camera helper reserved for games.
    pub fn follow_target(&mut self, target: Vec3, offset: Vec3, dt: f32, smoothing: f32) {
        let desired = target + offset;
        let dt = dt.max(0.0);
        if smoothing <= 0.0 {
            self.eye = desired;
        } else if dt > 0.0 {
            let alpha = 1.0 - (-smoothing * dt).exp();
            self.eye += (desired - self.eye) * alpha;
        }
        self.look_at(target);
    }
}

pub fn look_at_rh(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
    let forward = (target - eye).normalize();
    let right = forward.cross(up).normalize();
    let up = right.cross(forward);

    Mat4::from_cols(
        Vec4::new(right.x, up.x, -forward.x, 0.0),
        Vec4::new(right.y, up.y, -forward.y, 0.0),
        Vec4::new(right.z, up.z, -forward.z, 0.0),
        Vec4::new(-right.dot(eye), -up.dot(eye), forward.dot(eye), 1.0),
    )
}

pub fn perspective_rh_vk(fov_y_radians: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y_radians * 0.5).tan();
    let a = far / (near - far);
    let b = far * near / (near - far);

    Mat4::from_cols(
        Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        Vec4::new(0.0, -f, 0.0, 0.0),
        Vec4::new(0.0, 0.0, a, -1.0),
        Vec4::new(0.0, 0.0, b, 0.0),
    )
}

/// Matching right-handed orthographic projection with the same Vulkan
/// conventions as [`perspective_rh_vk`]: Y is flipped and depth maps to
/// `[0, 1]`. Use it for directional shadow frusta.
pub fn orthographic_rh_vk(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Mat4 {
    let width = (right - left).max(1e-6);
    let height = (top - bottom).max(1e-6);
    let depth = near - far;
    let depth = if depth.abs() < 1e-6 { -1e-6 } else { depth };

    Mat4::from_cols(
        Vec4::new(2.0 / width, 0.0, 0.0, 0.0),
        Vec4::new(0.0, -2.0 / height, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0 / depth, 0.0),
        Vec4::new(
            -(right + left) / width,
            (top + bottom) / height,
            near / depth,
            1.0,
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orthographic_rh_vk_flips_y_and_maps_depth_to_zero_one() {
        let vp = orthographic_rh_vk(-2.0, 2.0, -1.0, 1.0, 0.5, 10.5);
        let near_left = vp * Vec4::new(-2.0, 1.0, -0.5, 1.0);
        assert!((near_left.x - (-1.0)).abs() < 1e-5);
        assert!((near_left.y - (-1.0)).abs() < 1e-5, "top maps to Vulkan y=-1");
        assert!((near_left.z - 0.0).abs() < 1e-5);
        assert!((near_left.w - 1.0).abs() < 1e-5);

        let far_right = vp * Vec4::new(2.0, -1.0, -10.5, 1.0);
        assert!((far_right.x - 1.0).abs() < 1e-5);
        assert!((far_right.y - 1.0).abs() < 1e-5, "bottom maps to Vulkan y=+1");
        assert!((far_right.z - 1.0).abs() < 1e-5);
        assert!((far_right.w - 1.0).abs() < 1e-5);

        let center = vp * Vec4::new(0.0, 0.0, -5.5, 1.0);
        assert!(center.x.abs() < 1e-5 && center.y.abs() < 1e-5);
        assert!((center.z - 0.5).abs() < 1e-5);
    }

    #[test]
    fn center_ray_matches_camera_forward_and_screen_center() {
        let mut camera = Camera::default();
        camera.eye = Vec3::new(1.0, 2.0, 3.0);
        camera.yaw = 0.7;
        camera.pitch = -0.3;
        camera.set_aspect(1280.0, 720.0);

        let center = camera.center_ray();
        assert!((center.origin - camera.eye).length() < 1e-5);
        assert!(center.direction.dot(camera.forward()) > 0.9999);

        let screen_center = camera.screen_point_to_ray(640.0, 360.0, 1280.0, 720.0);
        assert!((screen_center.origin - camera.eye).length() < 1e-5);
        assert!(screen_center.direction.dot(camera.forward()) > 0.9999);
    }

    #[test]
    fn additive_offsets_and_roll_leave_base_camera_clean() {
        let mut base = Camera::default();
        base.eye = Vec3::new(1.0, 2.0, 3.0);
        base.yaw = 0.4;
        base.pitch = -0.1;
        base.fov_y_radians = 1.1;
        let base_vp = base.view_projection();
        let base_forward = base.forward();

        let mut offset = base;
        offset.offset = CameraOffset {
            pitch: 0.08,
            yaw: -0.05,
            roll: 0.12,
            fov: 0.1,
            position: Vec3::new(0.1, 0.2, -0.1),
        };
        // Base fields stay unchanged.
        assert_eq!(offset.eye, base.eye);
        assert_eq!(offset.yaw, base.yaw);
        assert_eq!(offset.pitch, base.pitch);
        assert_eq!(offset.roll, base.roll);
        assert_eq!(offset.fov_y_radians, base.fov_y_radians);
        // Offsets change the view/projection, forward and center ray.
        assert_ne!(offset.view_projection(), base_vp);
        assert!(offset.forward().dot(base_forward) < 0.9999);
        let ray = offset.center_ray();
        assert!((ray.origin - (base.eye + offset.offset.position)).length() < 1e-5);
        assert!(ray.direction.dot(offset.forward()) > 0.9999);

        // Base roll alone tilts the view without changing forward.
        let mut rolled = base;
        rolled.roll = 0.3;
        assert_ne!(rolled.view_projection(), base_vp);
        assert!(rolled.forward().dot(base_forward) > 0.9999);
        assert_eq!(rolled.roll, 0.3);

        // Clearing an offset restores the exact base matrix.
        offset.offset = CameraOffset::default();
        assert_eq!(offset.view_projection(), base_vp);
        assert_eq!(offset.forward(), base_forward);
    }

    #[test]
    fn screen_point_to_ray_applies_vulkan_y_flip() {
        let mut camera = Camera::default();
        camera.yaw = 0.0;
        camera.pitch = 0.0;
        camera.set_aspect(1000.0, 1000.0);
        let forward = camera.forward();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);

        let top = camera.screen_point_to_ray(500.0, 0.0, 1000.0, 1000.0);
        assert!(top.direction.dot(up) > 0.0);
        let right_pixel = camera.screen_point_to_ray(1000.0, 500.0, 1000.0, 1000.0);
        assert!(right_pixel.direction.dot(right) > 0.0);
        let bottom = camera.screen_point_to_ray(500.0, 1000.0, 1000.0, 1000.0);
        assert!(bottom.direction.dot(up) < 0.0);
    }
}
