use glam::{Mat4, Vec3, Vec4};
use winit::keyboard::KeyCode;

use crate::input::Input;

pub struct Camera {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y_radians: f32,
    pub near: f32,
    pub far: f32,
    pub aspect: f32,
    pub move_speed: f32,
    pub mouse_sensitivity: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            eye: Vec3::new(0.0, 2.0, 5.0),
            yaw: 0.0,
            pitch: -0.2,
            fov_y_radians: 60.0_f32.to_radians(),
            near: 0.1,
            far: 100.0,
            aspect: 16.0 / 9.0,
            move_speed: 4.0,
            mouse_sensitivity: 0.0025,
        }
    }
}

impl Camera {
    pub fn set_aspect(&mut self, width: f32, height: f32) {
        if height > 0.0 {
            self.aspect = width / height;
        }
    }

    pub fn forward(&self) -> Vec3 {
        let cos_pitch = self.pitch.cos();
        Vec3::new(
            -self.yaw.sin() * cos_pitch,
            self.pitch.sin(),
            -self.yaw.cos() * cos_pitch,
        )
    }

    pub fn look(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * self.mouse_sensitivity;
        self.pitch -= dy * self.mouse_sensitivity;
        let limit = std::f32::consts::FRAC_PI_2 - 0.01;
        self.pitch = self.pitch.clamp(-limit, limit);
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
        perspective_rh_vk(self.fov_y_radians, self.aspect, self.near, self.far)
            * look_at_rh(self.eye, self.eye + self.forward(), Vec3::Y)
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
