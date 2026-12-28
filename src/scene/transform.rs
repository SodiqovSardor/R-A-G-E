use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
    /// Optional physics-driven unit quaternion. When set, rendering and culling use
    /// it instead of the Euler `rotation` field. Old scene files omit it.
    #[serde(default)]
    pub orientation: Option<Quat>,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Vec3::ZERO,
            scale: Vec3::ONE,
            orientation: None,
        }
    }
}

impl Transform {
    #[allow(dead_code)] // Public builder helper reserved for games and tests.
    pub fn from_position(position: Vec3) -> Self {
        Self {
            position,
            ..Self::default()
        }
    }

    pub fn from_translation_rotation_scale(position: Vec3, rotation: Vec3, scale: Vec3) -> Self {
        Self {
            position,
            rotation,
            scale,
            orientation: None,
        }
    }

    /// Euler rotation as a quaternion (unit length when the input is finite).
    pub fn euler_quat(&self) -> Quat {
        let raw = Quat::from_euler(EulerRot::XYZ, self.rotation.x, self.rotation.y, self.rotation.z);
        normalized_or_identity(raw)
    }

    /// Rotation used for rendering and physics: `orientation` when it is set and valid,
    /// otherwise the Euler `rotation` field.
    pub fn rotation_quat(&self) -> Quat {
        match self.orientation {
            Some(q) if q.is_finite() && q.length_squared() > 1e-12 => normalized_or_identity(q),
            Some(_) => self.euler_quat(),
            None => self.euler_quat(),
        }
    }

    /// Set a physics orientation quaternion if it is finite and non-zero.
    pub fn set_orientation(&mut self, quat: Quat) -> bool {
        if quat.is_finite() && quat.length_squared() > 1e-12 {
            let normalized = quat.normalize();
            self.orientation = Some(normalized);
            let (x, y, z) = normalized.to_euler(EulerRot::XYZ);
            self.rotation = Vec3::new(x, y, z);
            true
        } else {
            false
        }
    }

    pub fn model_matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation_quat(), self.position)
    }

    #[allow(dead_code)] // Public orientation helper reserved for games.
    pub fn forward(&self) -> Vec3 {
        self.rotation_quat() * Vec3::NEG_Z
    }

    /// Transform a local AABB into world space using the same rotation as the model
    /// matrix (quaternion when present). Transforms all eight corners.
    pub fn transform_bounds(&self, min: Vec3, max: Vec3) -> (Vec3, Vec3) {
        let model = self.model_matrix();
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        for x in [min.x, max.x] {
            for y in [min.y, max.y] {
                for z in [min.z, max.z] {
                    let point = model.transform_point3(Vec3::new(x, y, z));
                    lo = lo.min(point);
                    hi = hi.max(point);
                }
            }
        }
        if lo.is_finite() && hi.is_finite() {
            (lo, hi)
        } else {
            (min + self.position, max + self.position)
        }
    }
}

fn normalized_or_identity(quat: Quat) -> Quat {
    if quat.is_finite() && quat.length_squared() > 1e-12 {
        quat.normalize()
    } else {
        Quat::IDENTITY
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transform_reaches_position_rotation_scale() {
        let transform = Transform::from_translation_rotation_scale(
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(0.0, std::f32::consts::FRAC_PI_2, 0.0),
            Vec3::splat(2.0),
        );
        let model = transform.model_matrix();
        let origin = model.transform_point3(Vec3::ZERO);
        assert!((origin - Vec3::new(2.0, 0.0, 0.0)).length() < 1e-4);
        let scaled = model.transform_point3(Vec3::new(1.0, 0.0, 0.0));
        assert!((scaled - Vec3::new(2.0, 0.0, -2.0)).length() < 1e-4);
    }

    #[test]
    fn transform_roundtrips_json() {
        let transform = Transform::from_translation_rotation_scale(
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(0.1, 0.2, 0.3),
            Vec3::new(1.0, 2.0, 3.0),
        );
        let json = serde_json::to_string(&transform).unwrap();
        let decoded: Transform = serde_json::from_str(&json).unwrap();
        assert_eq!(transform, decoded);
    }

    #[test]
    fn orientation_overrides_euler_rotation() {
        let mut transform = Transform::from_translation_rotation_scale(
            Vec3::ZERO,
            Vec3::new(0.0, std::f32::consts::FRAC_PI_2, 0.0),
            Vec3::ONE,
        );
        assert!(transform.set_orientation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)));
        let rotated = transform.rotation_quat() * Vec3::Y;
        assert!((rotated - Vec3::Z).length() < 1e-5);

        // A zero-length orientation is rejected and leaves the previous value intact.
        assert!(!transform.set_orientation(Quat::from_xyzw(0.0, 0.0, 0.0, 0.0)));
        assert!(transform.orientation.is_some());

        // Old JSON without the field loads with orientation = None.
        let old = r#"{"position":[1.0,2.0,3.0],"rotation":[0.0,0.0,0.0],"scale":[1.0,1.0,1.0]}"#;
        let decoded: Transform = serde_json::from_str(old).unwrap();
        assert!(decoded.orientation.is_none());
    }

    #[test]
    fn rotated_bounds_follow_quaternion() {
        let transform = Transform {
            position: Vec3::new(2.0, 0.0, 0.0),
            rotation: Vec3::ZERO,
            scale: Vec3::ONE,
            orientation: Some(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)),
        };
        let (min, max) = transform.transform_bounds(Vec3::new(-2.0, -0.1, -0.1), Vec3::new(2.0, 0.1, 0.1));
        assert!((min.x - 1.9).abs() < 1e-4);
        assert!((max.x - 2.1).abs() < 1e-4);
        assert!((min.y + 2.0).abs() < 1e-4);
        assert!((max.y - 2.0).abs() < 1e-4);
    }
}
