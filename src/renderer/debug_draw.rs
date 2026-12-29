use ash::vk;
use glam::{Mat4, Quat, Vec3};

use crate::assets::animation::Animator;
use crate::physics::PhysicsWorld;
use crate::scene::entity::ColliderShape;
use crate::scene::world::World;

/// Hard cap: 16,384 lines = 32,768 vertices per frame.
pub const MAX_DEBUG_LINES: usize = 16_384;
pub const MAX_DEBUG_VERTICES: usize = MAX_DEBUG_LINES * 2;

pub const DEBUG_COLOR_STATIC: [f32; 4] = [0.58, 0.62, 0.68, 0.42];
pub const DEBUG_COLOR_SLEEPING: [f32; 4] = [0.32, 0.95, 0.42, 0.85];
pub const DEBUG_COLOR_ACTIVE: [f32; 4] = [1.0, 0.56, 0.18, 0.92];
pub const DEBUG_COLOR_TRIGGER: [f32; 4] = [0.25, 0.88, 1.0, 0.72];

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DebugVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

impl DebugVertex {
    pub fn binding_description() -> vk::VertexInputBindingDescription {
        vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<Self>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)
    }

    pub fn attribute_descriptions() -> [vk::VertexInputAttributeDescription; 2] {
        [
            vk::VertexInputAttributeDescription::default()
                .location(0)
                .binding(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(0),
            vk::VertexInputAttributeDescription::default()
                .location(1)
                .binding(0)
                .format(vk::Format::R32G32B32A32_SFLOAT)
                .offset(std::mem::offset_of!(Self, color) as u32),
        ]
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DebugPushConstants {
    pub view_proj: Mat4,
}

impl Default for DebugPushConstants {
    fn default() -> Self {
        Self {
            view_proj: Mat4::IDENTITY,
        }
    }
}

/// CPU-side line list builder. The renderer uploads it once per frame when non-empty.
#[derive(Clone, Debug, Default)]
pub struct DebugDraw {
    vertices: Vec<DebugVertex>,
    overflowed: bool,
}

impl DebugDraw {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.overflowed = false;
    }

    pub fn vertices(&self) -> &[DebugVertex] {
        &self.vertices
    }

    /// Line count used by tests and debug telemetry.
    #[allow(dead_code)]
    pub fn line_count(&self) -> usize {
        self.vertices.len() / 2
    }

    /// True when no lines were submitted this frame (renderer skips the draw).
    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.vertices.is_empty()
    }

    /// True when a line was dropped because the cap was reached.
    #[allow(dead_code)]
    pub fn overflowed(&self) -> bool {
        self.overflowed
    }

    pub fn line(&mut self, start: Vec3, end: Vec3, color: [f32; 4]) {
        if self.vertices.len() + 2 > MAX_DEBUG_VERTICES {
            self.overflowed = true;
            return;
        }
        self.vertices.push(DebugVertex {
            position: start.to_array(),
            color,
        });
        self.vertices.push(DebugVertex {
            position: end.to_array(),
            color,
        });
    }

    /// Rotation-aware wire box: local half-extents are rotated by `rotation`.
    pub fn wire_box(&mut self, center: Vec3, half_extents: Vec3, rotation: Quat, color: [f32; 4]) {
        let h = half_extents.abs();
        let mut corners = [Vec3::ZERO; 8];
        let mut index = 0;
        for x in [-h.x, h.x] {
            for y in [-h.y, h.y] {
                for z in [-h.z, h.z] {
                    corners[index] = center + rotation * Vec3::new(x, y, z);
                    index += 1;
                }
            }
        }
        const EDGES: [(usize, usize); 12] = [
            (0, 1), (2, 3), (4, 5), (6, 7),
            (0, 2), (1, 3), (4, 6), (5, 7),
            (0, 4), (1, 5), (2, 6), (3, 7),
        ];
        for (a, b) in EDGES {
            self.line(corners[a], corners[b], color);
        }
    }

    pub fn wire_sphere(&mut self, center: Vec3, radius: f32, color: [f32; 4]) {
        let r = radius.abs();
        if !r.is_finite() || r <= 1e-6 {
            return;
        }
        const SEGMENTS: usize = 16;
        let mut prev_x = Vec3::new(r, 0.0, 0.0);
        let mut prev_y = Vec3::new(0.0, r, 0.0);
        let mut prev_z = Vec3::new(0.0, 0.0, r);
        for i in 1..=SEGMENTS {
            let a = std::f32::consts::TAU * i as f32 / SEGMENTS as f32;
            let (s, c) = a.sin_cos();
            let x = Vec3::new(c * r, s * r, 0.0);
            let y = Vec3::new(0.0, c * r, s * r);
            let z = Vec3::new(s * r, 0.0, c * r);
            self.line(center + prev_x, center + x, color);
            self.line(center + prev_y, center + y, color);
            self.line(center + prev_z, center + z, color);
            prev_x = x;
            prev_y = y;
            prev_z = z;
        }
    }

    /// Capsule wireframe with two end rings, side lines and rounded cap arcs.
    pub fn wire_capsule(
        &mut self,
        center: Vec3,
        half_height: f32,
        radius: f32,
        rotation: Quat,
        color: [f32; 4],
    ) {
        let hh = half_height.abs();
        let r = radius.abs();
        if !hh.is_finite() || !r.is_finite() || r <= 1e-6 {
            return;
        }
        let q = if rotation.is_finite() && rotation.length_squared() > 1e-12 {
            rotation.normalize()
        } else {
            Quat::IDENTITY
        };
        let axis = (q * Vec3::Y).normalize_or_zero();
        let u = (q * Vec3::X).normalize_or_zero();
        let v = (q * Vec3::Z).normalize_or_zero();
        const SEGMENTS: usize = 16;
        const SIDE_COUNT: usize = 4;
        let top = center + axis * hh;
        let bottom = center - axis * hh;
        let mut prev_top = top + u * r;
        let mut prev_bottom = bottom + u * r;
        for i in 1..=SEGMENTS {
            let a = std::f32::consts::TAU * i as f32 / SEGMENTS as f32;
            let (s, c) = a.sin_cos();
            let dir = u * c + v * s;
            let curr_top = top + dir * r;
            let curr_bottom = bottom + dir * r;
            self.line(prev_top, curr_top, color);
            self.line(prev_bottom, curr_bottom, color);
            prev_top = curr_top;
            prev_bottom = curr_bottom;
        }
        for i in 0..SIDE_COUNT {
            let a = std::f32::consts::TAU * i as f32 / SIDE_COUNT as f32;
            let (s, c) = a.sin_cos();
            let dir = u * c + v * s;
            self.line(top + dir * r, bottom + dir * r, color);
        }
        // Four quarter-arcs (two planes, top and bottom caps).
        const ARC_SEGMENTS: usize = 8;
        for plane_dir in [u, v] {
            for cap in [1.0_f32, -1.0_f32] {
                let ring_center = center + axis * (hh * cap);
                let mut prev = ring_center + plane_dir * r;
                for i in 1..=ARC_SEGMENTS {
                    let t = std::f32::consts::PI * i as f32 / ARC_SEGMENTS as f32;
                    let (s, c) = t.sin_cos();
                    let point = ring_center + plane_dir * (c * r) + axis * (s * r * cap);
                    self.line(prev, point, color);
                    prev = point;
                }
            }
        }
    }

    /// Public ray debug helper reserved for games and tests.
    #[allow(dead_code)]
    pub fn wire_ray(&mut self, origin: Vec3, direction: Vec3, length: f32, color: [f32; 4]) {
        let dir = direction.normalize_or_zero();
        let length = if length.is_finite() { length.max(0.0) } else { 0.0 };
        self.line(origin, origin + dir * length, color);
    }

    /// Draw a rig in X-ray wireframe: parent->child bone lines plus a tiny
    /// three-axis cross marker at every joint. `model` is the entity model
    /// matrix so joints follow the same transform as the skinned mesh.
    pub fn draw_skeleton(&mut self, animator: &Animator, model: Mat4, color: [f32; 4]) {
        let skeleton = animator.skeleton();
        let positions = animator.joint_world_positions(model);
        for (index, _) in skeleton.joints.iter().enumerate() {
            if let Some(parent) = skeleton.parent(index) {
                if let (Some(&start), Some(&end)) = (positions.get(parent), positions.get(index)) {
                    self.line(start, end, color);
                }
            }
        }
        let marker = 0.04;
        for &position in &positions {
            self.line(position - Vec3::X * marker, position + Vec3::X * marker, color);
            self.line(position - Vec3::Y * marker, position + Vec3::Y * marker, color);
            self.line(position - Vec3::Z * marker, position + Vec3::Z * marker, color);
        }
    }

    /// Draw every collider body registered in the Jolt physics world.
    /// Green = sleeping dynamic, orange = active dynamic, cyan = trigger,
    /// subtle grey = static.
    pub fn draw_physics_world(&mut self, world: &World, physics: &PhysicsWorld) {
        for entity in world.entities() {
            if !physics.contains_entity(entity.id) {
                continue;
            }
            let Some(collider) = &entity.collider else {
                continue;
            };
            let color = if collider.is_trigger {
                DEBUG_COLOR_TRIGGER
            } else if collider.is_static {
                DEBUG_COLOR_STATIC
            } else if physics.is_sleeping(entity.id) {
                DEBUG_COLOR_SLEEPING
            } else {
                DEBUG_COLOR_ACTIVE
            };
            let transform = &entity.transform;
            let rotation = transform.rotation_quat();
            let scale = transform.scale.abs();
            let position = transform.position;
            match collider.shape {
                ColliderShape::Box { half_extents, offset } => {
                    let local_offset = Vec3::from_array(offset) * scale;
                    let center = position + rotation * local_offset;
                    let half = Vec3::from_array(half_extents) * scale;
                    self.wire_box(center, half, rotation, color);
                }
                ColliderShape::Sphere { radius, offset } => {
                    let local_offset = Vec3::from_array(offset) * scale;
                    let center = position + rotation * local_offset;
                    let r = radius.abs() * scale.max_element();
                    self.wire_sphere(center, r, color);
                }
                ColliderShape::Capsule {
                    half_height,
                    radius,
                    offset,
                } => {
                    let local_offset = Vec3::from_array(offset) * scale;
                    let center = position + rotation * local_offset;
                    let hh = half_height.abs() * scale.y;
                    let r = radius.abs() * scale.x.max(scale.z);
                    self.wire_capsule(center, hh, r, rotation, color);
                }
            }
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::entity::{Collider, ColliderShape, Entity};
    use crate::scene::transform::Transform;

    #[test]
    fn debug_draw_has_stable_gpu_layout() {
        assert_eq!(std::mem::size_of::<DebugVertex>(), 28);
        assert_eq!(std::mem::size_of::<DebugPushConstants>(), 64);
        assert_eq!(std::mem::size_of::<DebugPushConstants>() % 16, 0);
    }

    #[test]
    fn debug_draw_counts_lines_and_guards_overflow() {
        let mut draw = DebugDraw::new();
        draw.line(Vec3::ZERO, Vec3::X, [1.0; 4]);
        assert_eq!(draw.line_count(), 1);
        assert_eq!(draw.vertices().len(), 2);
        assert!(!draw.overflowed());

        draw.clear();
        assert!(draw.is_empty());
        for i in 0..MAX_DEBUG_LINES {
            draw.line(
                Vec3::new(i as f32, 0.0, 0.0),
                Vec3::new(i as f32, 1.0, 0.0),
                [1.0; 4],
            );
        }
        assert_eq!(draw.line_count(), MAX_DEBUG_LINES);
        assert!(!draw.overflowed());
        draw.line(Vec3::ZERO, Vec3::Y, [1.0; 4]);
        assert_eq!(draw.vertices().len(), MAX_DEBUG_VERTICES);
        assert!(draw.overflowed());
        assert!(draw.vertices().len() <= MAX_DEBUG_VERTICES);
    }

    #[test]
    fn wire_box_is_rotation_aware() {
        let mut draw = DebugDraw::new();
        let rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        draw.wire_box(Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0), rotation, [1.0; 4]);
        assert_eq!(draw.line_count(), 12);
        let first = Vec3::from_array(draw.vertices()[0].position);
        // Local (-1, -2, -3) rotated +90 degrees around Z becomes (2, -1, -3).
        assert!((first - Vec3::new(2.0, -1.0, -3.0)).length() < 1e-4);
    }

    #[test]
    fn wire_shapes_emit_expected_geometry() {
        let mut draw = DebugDraw::new();
        draw.wire_sphere(Vec3::ZERO, 1.0, [1.0; 4]);
        assert_eq!(draw.line_count(), 48);

        draw.clear();
        draw.wire_capsule(
            Vec3::new(0.0, 2.0, 0.0),
            1.0,
            0.5,
            Quat::from_rotation_x(0.3),
            [1.0; 4],
        );
        assert!(draw.line_count() >= 32);

        draw.clear();
        draw.wire_ray(Vec3::ZERO, Vec3::X, 5.0, [1.0; 4]);
        assert_eq!(draw.line_count(), 1);
        let end = Vec3::from_array(draw.vertices()[1].position);
        assert!((end - Vec3::new(5.0, 0.0, 0.0)).length() < 1e-4);
    }

    #[test]
    fn draw_skeleton_emits_bone_lines_and_joint_crosses() {
        use crate::assets::animation::{Animator, procedural_rig};
        let rig = procedural_rig();
        let mut animator = Animator::new(rig.skeleton, rig.clips);
        animator.play(0, true);
        animator.update(0.25);
        let mut draw = DebugDraw::new();
        draw.draw_skeleton(&animator, Mat4::IDENTITY, [1.0; 4]);
        // 2 parent->child bone lines + 3 joints * 3 axis crosses = 11 lines.
        assert_eq!(draw.line_count(), 11);
        // Scaled/translated Model moves markers with the entity.
        draw.clear();
        let model = Mat4::from_translation(Vec3::new(5.0, 0.0, 0.0));
        draw.draw_skeleton(&animator, model, [1.0; 4]);
        let first = Vec3::from_array(draw.vertices()[0].position);
        assert!((first.x - 5.0).abs() < 2.0);
    }

    #[test]
    fn draw_physics_world_includes_colliders() {
        let mut world = World::new();
        world.spawn_entity(
            Entity::new(
                Transform::from_translation_rotation_scale(
                    Vec3::new(0.0, -1.0, 0.0),
                    Vec3::ZERO,
                    Vec3::ONE,
                ),
                crate::renderer::CUBE_MESH,
            )
            .with_collider(Collider {
                shape: ColliderShape::Box {
                    half_extents: [1.0, 1.0, 1.0],
                    offset: [0.0, 0.0, 0.0],
                },
                is_static: true,
                is_trigger: false,
                ..Collider::default()
            }),
        );
        let mut physics = PhysicsWorld::new();
        physics.sync_from_world(&world);
        let mut draw = DebugDraw::new();
        draw.draw_physics_world(&world, &physics);
        assert_eq!(draw.line_count(), 12);
    }
}
