use glam::{Mat4, Vec3};

use crate::scene::entity::{ColliderShape, Entity, EntityId};
use crate::scene::world::World;

mod jolt;
#[allow(unused_imports)]
pub use jolt::{ConstraintHandle, PhysicsWorld};

/// Axis-aligned bounding box used for visibility, picking and simple collision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn new(min: Vec3, max: Vec3) -> Self {
        Self {
            min: min.min(max),
            max: min.max(max),
        }
    }

    pub fn from_min_max(min: Vec3, max: Vec3) -> Self {
        Self::new(min, max)
    }

    pub fn from_center_half_extents(center: Vec3, half_extents: Vec3) -> Self {
        let half = half_extents.abs();
        Self {
            min: center - half,
            max: center + half,
        }
    }

    #[allow(dead_code)] // Public AABB helper reserved for games and tests.
    pub fn from_points(points: impl IntoIterator<Item = Vec3>) -> Self {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        let mut any = false;
        for point in points {
            any = true;
            min = min.min(point);
            max = max.max(point);
        }
        if any {
            Self { min, max }
        } else {
            Self {
                min: Vec3::ZERO,
                max: Vec3::ZERO,
            }
        }
    }

    #[allow(dead_code)] // Public AABB helper reserved for games and tests.
    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    #[allow(dead_code)] // Public AABB helper reserved for games and tests.
    pub fn half_extents(&self) -> Vec3 {
        (self.max - self.min) * 0.5
    }

    pub fn size(&self) -> Vec3 {
        self.max - self.min
    }

    pub fn is_valid(&self) -> bool {
        self.min.is_finite() && self.max.is_finite() && self.min.cmple(self.max).all()
    }

    #[allow(dead_code)] // Public AABB helper reserved for games and tests.
    pub fn contains_point(&self, point: Vec3) -> bool {
        point.cmpge(self.min).all() && point.cmple(self.max).all()
    }

    #[allow(dead_code)] // Public AABB helper reserved for games and tests.
    pub fn intersects(&self, other: &Aabb) -> bool {
        self.min.cmple(other.max).all() && self.max.cmpge(other.min).all()
    }

    pub fn expand_point(&mut self, point: Vec3) {
        self.min = self.min.min(point);
        self.max = self.max.max(point);
    }

    pub fn union(&self, other: &Aabb) -> Aabb {
        Aabb {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    #[allow(dead_code)] // Public AABB helper reserved for games and tests.
    pub fn translated(&self, offset: Vec3) -> Aabb {
        Aabb {
            min: self.min + offset,
            max: self.max + offset,
        }
    }

    /// Transform the eight corners and return the enclosing AABB.
    pub fn transformed(&self, matrix: Mat4) -> Aabb {
        let mut result = Aabb {
            min: Vec3::splat(f32::INFINITY),
            max: Vec3::splat(f32::NEG_INFINITY),
        };
        for x in [self.min.x, self.max.x] {
            for y in [self.min.y, self.max.y] {
                for z in [self.min.z, self.max.z] {
                    result.expand_point(matrix.transform_point3(Vec3::new(x, y, z)));
                }
            }
        }
        result
    }

    /// Push `self` out of `other` along the axis with the smallest overlap.
    #[allow(dead_code)] // Public collision helper reserved for games and tests.
    pub fn minimum_translation_vector(&self, other: &Aabb) -> Option<Vec3> {
        let overlap = self.max.min(other.max) - self.min.max(other.min);
        if overlap.x <= 0.0 || overlap.y <= 0.0 || overlap.z <= 0.0 {
            return None;
        }
        let self_center = self.center();
        let other_center = other.center();
        if overlap.x <= overlap.y && overlap.x <= overlap.z {
            let sign = if self_center.x < other_center.x {
                -1.0
            } else {
                1.0
            };
            Some(Vec3::new(overlap.x * sign, 0.0, 0.0))
        } else if overlap.y <= overlap.z {
            let sign = if self_center.y < other_center.y {
                -1.0
            } else {
                1.0
            };
            Some(Vec3::new(0.0, overlap.y * sign, 0.0))
        } else {
            let sign = if self_center.z < other_center.z {
                -1.0
            } else {
                1.0
            };
            Some(Vec3::new(0.0, 0.0, overlap.z * sign))
        }
    }
}

impl Default for Aabb {
    fn default() -> Self {
        Self {
            min: Vec3::ZERO,
            max: Vec3::ZERO,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    pub direction: Vec3,
}

impl Ray {
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        let direction = direction.normalize_or_zero();
        Self { origin, direction }
    }

    pub fn point_at(&self, distance: f32) -> Vec3 {
        self.origin + self.direction * distance
    }

    /// Slab test returning the nearest hit distance in front of the ray.
    pub fn intersect_aabb(&self, aabb: &Aabb) -> Option<f32> {
        if self.direction.length_squared() < 1e-12 {
            return None;
        }
        let mut t_min = 0.0_f32;
        let mut t_max = f32::INFINITY;
        for axis in 0..3 {
            let origin = self.origin[axis];
            let dir = self.direction[axis];
            let min = aabb.min[axis];
            let max = aabb.max[axis];
            if dir.abs() < 1e-8 {
                if origin < min || origin > max {
                    return None;
                }
                continue;
            }
            let inv = 1.0 / dir;
            let mut t1 = (min - origin) * inv;
            let mut t2 = (max - origin) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            t_min = t_min.max(t1);
            t_max = t_max.min(t2);
            if t_min > t_max {
                return None;
            }
        }
        Some(t_min)
    }

    /// Return the nearest positive hit distance against a sphere.
    pub fn intersect_sphere(&self, center: Vec3, radius: f32) -> Option<f32> {
        let d = self.direction;
        if d.length_squared() < 1e-12 || radius < 0.0 {
            return None;
        }
        let oc = self.origin - center;
        let b = oc.dot(d);
        let c = oc.dot(oc) - radius * radius;
        let disc = b * b - c;
        if disc < 0.0 {
            return None;
        }
        let sqrt_disc = disc.sqrt();
        let t0 = -b - sqrt_disc;
        let t1 = -b + sqrt_disc;
        if t0 >= 0.0 {
            Some(t0)
        } else if t1 >= 0.0 {
            Some(t1)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sphere {
    pub center: Vec3,
    pub radius: f32,
}

impl Sphere {
    pub fn new(center: Vec3, radius: f32) -> Self {
        Self {
            center,
            radius: radius.abs(),
        }
    }

    #[allow(dead_code)] // Public collision helper reserved for games and tests.
    pub fn contains_point(&self, point: Vec3) -> bool {
        self.center.distance_squared(point) <= self.radius * self.radius
    }

    #[allow(dead_code)] // Public collision helper reserved for games and tests.
    pub fn intersects_aabb(&self, aabb: &Aabb) -> bool {
        let closest = self.center.clamp(aabb.min, aabb.max);
        self.center.distance_squared(closest) <= self.radius * self.radius
    }

    /// Return the push-out vector for this sphere against an AABB.
    pub fn resolve_against_aabb(&self, aabb: &Aabb) -> Option<Vec3> {
        let radius = self.radius.max(0.0);
        if radius <= 0.0 {
            return None;
        }
        let closest = self.center.clamp(aabb.min, aabb.max);
        let delta = self.center - closest;
        let dist_sq = delta.length_squared();
        if dist_sq > 1e-12 {
            let dist = dist_sq.sqrt();
            if dist >= radius {
                return None;
            }
            Some(delta / dist * (radius - dist))
        } else {
            let mut best_dist = f32::INFINITY;
            let mut push = Vec3::ZERO;
            for axis in 0..3 {
                let mut axis_dir = Vec3::ZERO;
                axis_dir[axis] = 1.0;
                let to_min = self.center[axis] - aabb.min[axis];
                if to_min < best_dist {
                    best_dist = to_min;
                    push = -axis_dir * (radius + to_min);
                }
                let to_max = aabb.max[axis] - self.center[axis];
                if to_max < best_dist {
                    best_dist = to_max;
                    push = axis_dir * (radius + to_max);
                }
            }
            Some(push)
        }
    }

    /// Return the push-out vector for this sphere against another sphere.
    pub fn resolve_against_sphere(&self, other: &Sphere) -> Option<Vec3> {
        let radius_sum = self.radius.max(0.0) + other.radius.max(0.0);
        if radius_sum <= 0.0 {
            return None;
        }
        let delta = self.center - other.center;
        let dist_sq = delta.length_squared();
        if dist_sq >= radius_sum * radius_sum {
            return None;
        }
        if dist_sq <= 1e-12 {
            return Some(Vec3::Y * radius_sum);
        }
        let dist = dist_sq.sqrt();
        Some(delta / dist * (radius_sum - dist))
    }
}

/// Integrate scalar gravity into a velocity and position for one step.
#[allow(dead_code)] // Public physics helper reserved for games and tests.
pub fn apply_gravity(position: &mut Vec3, velocity: &mut Vec3, gravity: f32, dt: f32) {
    velocity.y -= gravity * dt;
    *position += *velocity * dt;
}

/// World-space shape of an entity collider.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WorldColliderShape {
    Box(Aabb),
    Sphere(Sphere),
}

/// Extract an entity collider in world space, using its transform scale and
/// rotation, plus the collider's local offset.
pub fn entity_world_shape(entity: &Entity) -> Option<WorldColliderShape> {
    let collider = entity.collider?;
    match collider.shape {
        ColliderShape::Box {
            half_extents,
            offset,
        } => {
            let half = Vec3::from_array(half_extents).abs();
            let local_center = Vec3::from_array(offset);
            let local = Aabb::from_center_half_extents(local_center, half);
            Some(WorldColliderShape::Box(
                local.transformed(entity.transform.model_matrix()),
            ))
        }
        ColliderShape::Sphere { radius, offset } => {
            let center = entity
                .transform
                .model_matrix()
                .transform_point3(Vec3::from_array(offset));
            let scale = entity.transform.scale.abs();
            let world_radius = radius.abs() * scale.max_element();
            Some(WorldColliderShape::Sphere(Sphere::new(
                center,
                world_radius,
            )))
        }
        ColliderShape::Capsule {
            half_height,
            radius,
            offset,
        } => {
            let model = entity.transform.model_matrix();
            let center = model.transform_point3(Vec3::from_array(offset));
            let scale = entity.transform.scale.abs();
            let world_radius = radius.abs() * scale.x.max(scale.z);
            let world_half = half_height.abs() * scale.y;
            // Pure-math fallback: a conservative box around the capsule.
            let half = Vec3::new(
                world_radius,
                world_half + world_radius,
                world_radius,
            );
            Some(WorldColliderShape::Box(Aabb::from_center_half_extents(
                center, half,
            )))
        }
    }
}

#[allow(dead_code)] // Public world-collider query reserved for games and tools.
pub fn collider_world_aabb(entity: &Entity) -> Option<Aabb> {
    match entity_world_shape(entity)? {
        WorldColliderShape::Box(aabb) => Some(aabb),
        WorldColliderShape::Sphere(sphere) => Some(Aabb::from_center_half_extents(
            sphere.center,
            Vec3::splat(sphere.radius),
        )),
    }
}

pub fn collider_world_sphere(entity: &Entity) -> Option<Sphere> {
    match entity_world_shape(entity)? {
        WorldColliderShape::Sphere(sphere) => Some(sphere),
        WorldColliderShape::Box(_) => None,
    }
}

/// Collision contact reported by [`step_physics`] and [`PhysicsWorld::step`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollisionEvent {
    pub a: EntityId,
    pub b: EntityId,
    pub is_trigger: bool,
    pub normal: Vec3,
    /// Overlap along `normal` in metres (0 for trigger contacts).
    pub penetration: f32,
    /// First manifold contact point in world space (metres), when Jolt reported one.
    pub contact_point: Option<Vec3>,
    /// Relative closing speed along `normal` from the Jolt body velocities before
    /// this step, in metres per second (>= 0). 0 for trigger contacts.
    pub impact_speed: f32,
}

/// Despawn an entity from the world and remove its Jolt body immediately.
/// Returns true when the entity existed and was removed from the world.
pub fn despawn_entity(world: &mut World, physics: &mut PhysicsWorld, id: EntityId) -> bool {
    let removed = world.despawn(id);
    physics.unregister_entity(id);
    removed
}

/// Result of a world raycast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RayHit {
    pub entity_id: EntityId,
    pub distance: f32,
    pub point: Vec3,
    pub normal: Vec3,
}

/// Compatibility entry point for callers that keep physics state in a
/// [`World`] without owning a [`PhysicsWorld`]. It builds a temporary Jolt
/// world, steps one fixed step, writes poses and velocities back, and returns
/// the new contact events. New game code should own a persistent
/// [`PhysicsWorld`] instead.
#[allow(dead_code)] // Public compatibility entry point reserved for legacy game code.
pub fn step_physics(world: &mut World, fixed_dt: f32, gravity: f32) -> Vec<CollisionEvent> {
    let mut physics = PhysicsWorld::new();
    if !physics.is_available() {
        return Vec::new();
    }
    physics.step(world, fixed_dt, gravity)
}

fn aabb_face_normal(aabb: &Aabb, point: Vec3) -> Vec3 {
    let faces = [
        (Vec3::new(-1.0, 0.0, 0.0), point.x - aabb.min.x),
        (Vec3::new(1.0, 0.0, 0.0), aabb.max.x - point.x),
        (Vec3::new(0.0, -1.0, 0.0), point.y - aabb.min.y),
        (Vec3::new(0.0, 1.0, 0.0), aabb.max.y - point.y),
        (Vec3::new(0.0, 0.0, -1.0), point.z - aabb.min.z),
        (Vec3::new(0.0, 0.0, 1.0), aabb.max.z - point.z),
    ];
    let mut best_dist = f32::INFINITY;
    let mut normal = Vec3::Y;
    for (face_normal, dist) in faces {
        if dist < best_dist {
            best_dist = dist;
            normal = face_normal;
        }
    }
    normal
}

/// Cast a ray against all entity colliders and return the closest hit.
pub fn raycast_world(
    world: &World,
    ray: &Ray,
    max_distance: f32,
    ignore: Option<EntityId>,
) -> Option<RayHit> {
    let mut best: Option<RayHit> = None;
    for entity in &world.entities {
        if Some(entity.id) == ignore {
            continue;
        }
        let Some(shape) = entity_world_shape(entity) else {
            continue;
        };
        let (distance, point, normal) = match shape {
            WorldColliderShape::Box(aabb) => {
                let Some(distance) = ray.intersect_aabb(&aabb) else {
                    continue;
                };
                let point = ray.point_at(distance);
                let normal = aabb_face_normal(&aabb, point);
                (distance, point, normal)
            }
            WorldColliderShape::Sphere(sphere) => {
                let Some(distance) = ray.intersect_sphere(sphere.center, sphere.radius) else {
                    continue;
                };
                let point = ray.point_at(distance);
                let normal = (point - sphere.center).normalize_or_zero();
                let normal = if normal.length_squared() > 0.5 {
                    normal
                } else {
                    -ray.direction
                };
                (distance, point, normal)
            }
        };
        if distance < 0.0 || distance > max_distance || !distance.is_finite() {
            continue;
        }
        if best.map_or(true, |current| distance < current.distance) {
            best = Some(RayHit {
                entity_id: entity.id,
                distance,
                point,
                normal,
            });
        }
    }
    best
}

/// Resolve a sphere against all solid static colliders in the world.
pub fn resolve_sphere_against_statics(world: &World, center: Vec3, radius: f32) -> (Vec3, bool) {
    let radius = radius.max(0.0);
    let shapes: Vec<WorldColliderShape> = world
        .entities
        .iter()
        .filter_map(|entity| {
            let collider = entity.collider?;
            if !collider.is_static || collider.is_trigger {
                return None;
            }
            entity_world_shape(entity)
        })
        .collect();

    let mut position = center;
    let mut grounded = false;
    for _ in 0..4 {
        let mut moved = false;
        for shape in &shapes {
            let sphere = Sphere::new(position, radius);
            let push = match shape {
                WorldColliderShape::Box(aabb) => sphere.resolve_against_aabb(aabb),
                WorldColliderShape::Sphere(other) => sphere.resolve_against_sphere(other),
            };
            if let Some(push) = push {
                position += push;
                if push.normalize_or_zero().y > 0.5 {
                    grounded = true;
                }
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    (position, grounded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::entity::{Collider, ColliderShape, Entity};
    use crate::scene::transform::Transform;

    fn box_collider(half: f32, is_static: bool) -> Collider {
        Collider {
            shape: ColliderShape::Box {
                half_extents: [half, half, half],
                offset: [0.0, 0.0, 0.0],
            },
            is_static,
            is_trigger: false,
            use_gravity: false,
            ..Collider::default()
        }
    }

    fn floor_entity() -> Entity {
        Entity::new(Transform::default(), 0).with_collider(Collider {
            shape: ColliderShape::Box {
                half_extents: [5.0, 0.5, 5.0],
                offset: [0.0, -0.5, 0.0],
            },
            is_static: true,
            is_trigger: false,
            use_gravity: false,
            ..Collider::default()
        })
    }

    #[test]
    fn aabb_contains_and_intersects() {
        let a = Aabb::from_center_half_extents(Vec3::ZERO, Vec3::ONE);
        assert!(a.contains_point(Vec3::new(0.5, -0.5, 1.0)));
        assert!(!a.contains_point(Vec3::new(2.0, 0.0, 0.0)));

        let b = Aabb::from_min_max(Vec3::new(0.5, 0.5, 0.5), Vec3::new(2.0, 2.0, 2.0));
        assert!(a.intersects(&b));
        let c = Aabb::from_min_max(Vec3::new(3.0, 3.0, 3.0), Vec3::new(4.0, 4.0, 4.0));
        assert!(!a.intersects(&c));
    }

    #[test]
    fn ray_hits_aabb_and_sphere() {
        let aabb = Aabb::from_min_max(Vec3::splat(-1.0), Vec3::splat(1.0));
        let ray = Ray::new(Vec3::new(-5.0, 0.0, 0.0), Vec3::X);
        let hit = ray.intersect_aabb(&aabb).unwrap();
        assert!((hit - 4.0).abs() < 1e-4);

        let miss = Ray::new(Vec3::new(-5.0, 3.0, 0.0), Vec3::X);
        assert!(miss.intersect_aabb(&aabb).is_none());

        let hit = ray.intersect_sphere(Vec3::ZERO, 1.0).unwrap();
        assert!((hit - 4.0).abs() < 1e-4);
        assert!(miss.intersect_sphere(Vec3::ZERO, 1.0).is_none());
    }

    #[test]
    fn sphere_aabb_and_gravity() {
        let aabb = Aabb::from_min_max(Vec3::ZERO, Vec3::splat(2.0));
        let sphere = Sphere::new(Vec3::new(-0.5, 1.0, 1.0), 0.75);
        assert!(sphere.intersects_aabb(&aabb));
        assert!(!Sphere::new(Vec3::new(-2.0, 1.0, 1.0), 0.5).intersects_aabb(&aabb));

        let mut position = Vec3::new(0.0, 10.0, 0.0);
        let mut velocity = Vec3::ZERO;
        apply_gravity(&mut position, &mut velocity, 9.8, 0.5);
        assert!(velocity.y < 0.0);
        assert!(position.y < 10.0);
    }

    #[test]
    fn aabb_minimum_translation_vector_pushes_along_smallest_axis() {
        let a = Aabb::from_center_half_extents(Vec3::new(0.0, 1.5, 0.0), Vec3::splat(0.5));
        let b = Aabb::from_center_half_extents(Vec3::new(0.0, 1.0, 0.0), Vec3::splat(0.5));
        let mtv = a.minimum_translation_vector(&b).unwrap();
        assert!(mtv.y > 0.0);
        assert!((mtv.y - 0.5).abs() < 1e-5);
        assert_eq!(mtv.x, 0.0);
        assert_eq!(mtv.z, 0.0);

        let far = Aabb::from_center_half_extents(Vec3::new(5.0, 5.0, 5.0), Vec3::splat(0.5));
        assert!(a.minimum_translation_vector(&far).is_none());
    }

    #[test]
    fn sphere_resolution_handles_overlap_and_no_overlap() {
        let aabb = Aabb::from_center_half_extents(Vec3::ZERO, Vec3::splat(1.0));
        let sphere = Sphere::new(Vec3::new(1.5, 0.0, 0.0), 1.0);
        let push = sphere.resolve_against_aabb(&aabb).unwrap();
        assert!((push - Vec3::new(0.5, 0.0, 0.0)).length() < 1e-5);
        assert!(Sphere::new(Vec3::new(3.0, 0.0, 0.0), 1.0)
            .resolve_against_aabb(&aabb)
            .is_none());

        let a = Sphere::new(Vec3::ZERO, 1.0);
        let b = Sphere::new(Vec3::new(1.5, 0.0, 0.0), 1.0);
        let push = a.resolve_against_sphere(&b).unwrap();
        assert!((push - Vec3::new(-0.5, 0.0, 0.0)).length() < 1e-5);
        assert!(a
            .resolve_against_sphere(&Sphere::new(Vec3::new(3.0, 0.0, 0.0), 1.0))
            .is_none());
    }

    #[test]
    fn raycast_world_returns_closest_and_respects_ignore_and_range() {
        let mut world = World::new();
        let near = world.spawn_entity(
            Entity::new(Transform::from_position(Vec3::new(2.0, 0.0, 0.0)), 0)
                .with_name("near")
                .with_collider(box_collider(0.5, true)),
        );
        let far = world.spawn_entity(
            Entity::new(Transform::from_position(Vec3::new(5.0, 0.0, 0.0)), 0)
                .with_name("far")
                .with_collider(box_collider(0.5, true)),
        );
        let near_id = world.entities()[near].id;
        let far_id = world.entities()[far].id;
        let ray = Ray::new(Vec3::ZERO, Vec3::X);

        let hit = raycast_world(&world, &ray, 10.0, None).unwrap();
        assert_eq!(hit.entity_id, near_id);
        assert!((hit.distance - 1.5).abs() < 1e-5);
        assert!((hit.normal - Vec3::NEG_X).length() < 1e-5);

        let hit = raycast_world(&world, &ray, 10.0, Some(near_id)).unwrap();
        assert_eq!(hit.entity_id, far_id);
        assert!((hit.distance - 4.5).abs() < 1e-5);

        assert!(raycast_world(&world, &ray, 2.0, Some(near_id)).is_none());
    }

    #[test]
    fn step_physics_falls_and_lands_on_static_floor() {
        let mut world = World::new();
        world.spawn_entity(floor_entity());
        let cube = world.spawn_entity(
            Entity::new(Transform::from_position(Vec3::new(0.0, 2.0, 0.0)), 0)
                .with_collider(box_collider(0.5, false))
                .with_restitution(0.0),
        );
        world.entities_mut()[cube].collider.as_mut().unwrap().use_gravity = true;

        for _ in 0..240 {
            step_physics(&mut world, 1.0 / 60.0, 9.8);
        }
        let entity = world.entities()[cube].clone();
        assert!((entity.transform.position.y - 0.5).abs() < 0.05);
        assert!(entity.velocity.y.abs() < 0.5);
    }

    #[test]
    fn step_physics_bounces_with_restitution() {
        let mut world = World::new();
        world.spawn_entity(floor_entity());
        let cube = world.spawn_entity(
            Entity::new(Transform::from_position(Vec3::new(0.0, 0.4, 0.0)), 0)
                .with_collider(box_collider(0.5, false))
                .with_velocity(Vec3::new(0.0, -5.0, 0.0))
                .with_restitution(0.8),
        );
        world.entities_mut()[cube].collider.as_mut().unwrap().use_gravity = true;
        let events = step_physics(&mut world, 1.0 / 60.0, 9.8);
        assert!(events.iter().any(|event| !event.is_trigger));
        let entity = &world.entities()[cube];
        assert!(entity.velocity.y > 0.0);
        // Jolt resolves overlap over more than one step; allow the residual
        // penetration slop instead of the old solver's exact one-step snap.
        assert!((entity.transform.position.y - 0.5).abs() < 0.05);
    }

    #[test]
    fn trigger_overlap_emits_event_without_push_out() {
        let mut world = World::new();
        let trigger = world.spawn_entity(
            Entity::new(Transform::from_position(Vec3::new(2.0, 0.0, 0.0)), 0).with_collider(
                Collider {
                    shape: ColliderShape::Sphere {
                        radius: 1.0,
                        offset: [0.0, 0.0, 0.0],
                    },
                    is_static: true,
                    is_trigger: true,
                    use_gravity: false,
                    ..Collider::default()
                },
            ),
        );
        let mover = world.spawn_entity(
            Entity::new(Transform::from_position(Vec3::new(2.0, 0.0, 0.0)), 0)
                .with_collider(box_collider(0.5, false))
                .with_velocity(Vec3::new(0.0, 0.0, 0.0)),
        );
        let trigger_id = world.entities()[trigger].id;
        let mover_id = world.entities()[mover].id;
        let events = step_physics(&mut world, 1.0 / 60.0, 9.8);
        let event = events
            .iter()
            .find(|event| event.is_trigger)
            .expect("trigger event");
        assert_eq!(event.a, trigger_id);
        assert_eq!(event.b, mover_id);
        assert_eq!(world.entities()[mover].transform.position, Vec3::new(2.0, 0.0, 0.0));
        assert_eq!(world.entities()[mover].velocity, Vec3::ZERO);
    }

    #[test]
    fn resolve_sphere_against_statics_pushes_out_and_reports_grounded() {
        let mut world = World::new();
        world.spawn_entity(floor_entity());
        let (resolved, grounded) =
            resolve_sphere_against_statics(&world, Vec3::new(0.0, 0.25, 0.0), 0.5);
        assert!(grounded);
        assert!((resolved.y - 0.5).abs() < 1e-4);
    }
}
