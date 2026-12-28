//! Jolt Physics wrapper (`oxijolt`) used by the engine.
//!
//! `oxijolt` initializes Jolt once per process and synchronizes the process-wide
//! joltc system map itself. Each `PhysicsWorld` here is an independent Jolt
//! world; contact events use per-world event settings, not a process-global
//! listener. Parallel tests can therefore create and step separate worlds.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use glam::{EulerRot, Quat, Vec3};
use oxijolt::limits;
use oxijolt::prelude::{
    Activation, AnyConstraintId, BodyId, BodySettings, BroadPhaseLayer, CollisionLayers,
    ContactEvent, EventSettings, MotionQuality, ObjectLayer, PhysicsWorld as JoltWorld,
    QueryFilter, RayCast, Shape, WorldSettings,
};
use oxijolt::{
    FixedConstraintSettings, HingeConstraintSettings, PointConstraintSettings, Quat as JoltQuat,
    RVec3, Real, Vec3 as JoltVec3,
};

use crate::physics::{CollisionEvent, Ray, RayHit};
use crate::scene::entity::{Collider, ColliderShape, Entity, EntityId};
use crate::scene::world::World;

const LAYER_STATIC: ObjectLayer = ObjectLayer::new(0);
const LAYER_DYNAMIC: ObjectLayer = ObjectLayer::new(1);
const LAYER_TRIGGER: ObjectLayer = ObjectLayer::new(2);

const REPORT_WARN_INTERVAL_SECS: f32 = 2.0;
const MAX_BODIES: u32 = 4096;

/// Handle to a constraint created by [`PhysicsWorld`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(dead_code)] // Public physics constraint handle reserved for games.
pub struct ConstraintHandle {
    raw: u32,
}

#[derive(Clone, Copy, Debug)]
struct ConstraintRecord {
    internal: AnyConstraintId,
    a: EntityId,
    b: EntityId,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct RejectedKey {
    collider: Collider,
    scale: Vec3,
    position: Vec3,
    orientation: Option<Quat>,
}

#[derive(Clone, Copy, Debug)]
struct BodyRecord {
    body: BodyId,
    collider: Collider,
    scale: Vec3,
    /// Collider offset in entity-local scaled space.
    center_offset: Vec3,
    is_static: bool,
    is_trigger: bool,
    last_position: Vec3,
    last_rotation: Quat,
}

#[derive(Clone, Copy, Debug)]
struct StaticMeshRecord {
    body: BodyId,
    owner: Option<EntityId>,
}

/// Real rigid-body physics world backed by `oxijolt` (Jolt Physics 5.7).
pub struct PhysicsWorld {
    inner: Option<JoltWorld>,
    gravity_y: f32,
    bodies: HashMap<EntityId, BodyRecord>,
    body_to_entity: HashMap<BodyId, EntityId>,
    constraints: HashMap<u32, ConstraintRecord>,
    static_meshes: Vec<StaticMeshRecord>,
    rejected: HashMap<EntityId, RejectedKey>,
    /// Milliseconds spent in the last [`step`](Self::step) call.
    pub last_step_ms: f32,
    last_report_warning: Option<Instant>,
    last_error_warning: Option<Instant>,
    last_init_error: Option<String>,
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl PhysicsWorld {
    pub fn new() -> Self {
        let gravity_y = -9.81;
        let (inner, err) = match make_world(gravity_y) {
            Ok(world) => (Some(world), None),
            Err(err) => {
                eprintln!("Error: failed to create Jolt physics world: {err}");
                (None, Some(err))
            }
        };
        Self {
            inner,
            gravity_y,
            bodies: HashMap::new(),
            body_to_entity: HashMap::new(),
            constraints: HashMap::new(),
            static_meshes: Vec::new(),
            rejected: HashMap::new(),
            last_step_ms: 0.0,
            last_report_warning: None,
            last_error_warning: None,
            last_init_error: err,
        }
    }

    #[allow(dead_code)] // Public physics status query reserved for games.
    pub fn is_available(&self) -> bool {
        self.inner.is_some()
    }

    #[allow(dead_code)] // Public physics status query reserved for HUD/debug tools.
    pub fn init_error(&self) -> Option<&str> {
        self.last_init_error.as_deref()
    }

    /// Drop every body, constraint and cached map, then create a fresh Jolt world.
    pub fn reset(&mut self) {
        self.constraints.clear();
        self.bodies.clear();
        self.body_to_entity.clear();
        self.static_meshes.clear();
        self.rejected.clear();
        self.last_step_ms = 0.0;
        match make_world(self.gravity_y) {
            Ok(world) => {
                self.inner = Some(world);
                self.last_init_error = None;
            }
            Err(err) => {
                eprintln!("Error: failed to reset Jolt physics world: {err}");
                self.inner = None;
                self.last_init_error = Some(err);
            }
        }
    }

    pub fn body_count(&self) -> usize {
        self.inner
            .as_ref()
            .map(|world| world.body_count() as usize)
            .unwrap_or(0)
    }

    pub fn active_body_count(&self) -> usize {
        let Some(world) = &self.inner else {
            return 0;
        };
        self.bodies
            .values()
            .filter(|record| {
                world
                    .body(record.body)
                    .map(|body| body.is_active())
                    .unwrap_or(false)
            })
            .count()
    }

    pub fn contains_entity(&self, id: EntityId) -> bool {
        self.bodies.contains_key(&id)
    }

    pub fn is_sleeping(&self, id: EntityId) -> bool {
        let Some(world) = &self.inner else {
            return false;
        };
        self.bodies
            .get(&id)
            .and_then(|record| world.body(record.body).ok())
            .map(|body| body.is_sleeping())
            .unwrap_or(false)
    }

    /// Register one entity's collider. Invalid data is logged and skipped safely.
    pub fn register_entity(&mut self, entity: &Entity) -> bool {
        let Some(collider) = entity.collider else {
            return false;
        };
        let Some(world) = &mut self.inner else {
            self.log_init_error_once();
            return false;
        };

        let pose = match validate_pose(entity) {
            Ok(pose) => pose,
            Err(err) => {
                self.reject_entity(entity, collider, err);
                return false;
            }
        };
        let (position, rotation) = pose;
        let scale = entity.transform.scale;
        if !scale.is_finite() {
            self.reject_entity(entity, collider, "non-finite scale".to_string());
            return false;
        }

        let (shape, center_offset) = match build_shape(collider, scale) {
            Ok(value) => value,
            Err(err) => {
                self.reject_entity(entity, collider, err);
                return false;
            }
        };
        let center = position + rotation * center_offset;
        if !valid_position(center) {
            self.reject_entity(
                entity,
                collider,
                "collider center is outside the Jolt position limit".to_string(),
            );
            return false;
        }

        let motion = if collider.is_trigger {
            if collider.is_static {
                BodySettings::new_static()
            } else {
                BodySettings::new_kinematic()
            }
        } else if collider.is_static {
            BodySettings::new_static()
        } else {
            BodySettings::new_dynamic()
        };
        let layer = if collider.is_trigger {
            LAYER_TRIGGER
        } else if collider.is_static {
            LAYER_STATIC
        } else {
            LAYER_DYNAMIC
        };
        let mut settings = motion
            .object_layer(layer)
            .position(to_rvec(center))
            .rotation(to_jolt_quat(rotation))
            .friction(sanitize_friction(collider.friction))
            .restitution(sanitize_restitution(collider.restitution.max(entity.restitution)))
            .linear_damping(sanitize_damping(collider.linear_damping))
            .angular_damping(sanitize_damping(collider.angular_damping))
            .user_data(entity.id.0);

        if collider.is_trigger {
            settings = settings.sensor(true);
        }
        let can_move = !collider.is_static;
        if can_move {
            if !collider.is_trigger {
                if collider.mass.is_finite() && collider.mass > 0.0 {
                    settings = settings.mass(collider.mass.clamp(limits::MIN_MASS, limits::MAX_MASS));
                }
                settings = settings.gravity_factor(if collider.use_gravity { 1.0 } else { 0.0 });
                if collider.use_ccd {
                    settings = settings.motion_quality(MotionQuality::LinearCast);
                }
            }
            let linear_velocity = sanitize_velocity(entity.velocity, limits::MAX_LINEAR_VELOCITY);
            let angular_velocity =
                sanitize_velocity(entity.angular_velocity, limits::MAX_ANGULAR_VELOCITY);
            settings = settings
                .linear_velocity(to_oxi(linear_velocity))
                .angular_velocity(to_oxi(angular_velocity));
        }

        match world.create_body(&shape, &settings) {
            Ok(body) => {
                let record = BodyRecord {
                    body,
                    collider,
                    scale,
                    center_offset,
                    is_static: collider.is_static,
                    is_trigger: collider.is_trigger,
                    last_position: position,
                    last_rotation: rotation,
                };
                self.bodies.insert(entity.id, record);
                self.body_to_entity.insert(body, entity.id);
                self.rejected.remove(&entity.id);
                true
            }
            Err(err) => {
                self.reject_entity(entity, collider, format!("Jolt rejected body: {err}"));
                false
            }
        }
    }

    /// Remove one entity's body and its constraints.
    pub fn unregister_entity(&mut self, id: EntityId) -> bool {
        self.remove_body_internal(id)
    }

    /// Reconcile bodies with the world's entities: add new colliders, remove
    /// missing/expired entities, rebuild changed colliders, and push external
    /// pose edits into Jolt.
    pub fn sync_from_world(&mut self, world: &World) {
        if self.inner.is_none() {
            self.log_init_error_once();
            return;
        }
        let live_ids: HashSet<EntityId> = world.entities.iter().map(|entity| entity.id).collect();
        let stale: Vec<EntityId> = self
            .bodies
            .keys()
            .filter(|id| !live_ids.contains(id))
            .copied()
            .collect();
        for id in stale {
            self.remove_body_internal(id);
        }
        let rejected_stale: Vec<EntityId> = self
            .rejected
            .keys()
            .filter(|id| !live_ids.contains(id))
            .copied()
            .collect();
        for id in rejected_stale {
            self.rejected.remove(&id);
        }

        for entity in &world.entities {
            let Some(collider) = entity.collider else {
                if self.bodies.contains_key(&entity.id) {
                    self.remove_body_internal(entity.id);
                }
                self.rejected.remove(&entity.id);
                continue;
            };

            if let Some(record) = self.bodies.get(&entity.id).copied() {
                if record.collider != collider || record.scale != entity.transform.scale {
                    self.remove_body_internal(entity.id);
                    self.register_entity(entity);
                    continue;
                }
                let Ok((position, rotation)) = validate_pose(entity) else {
                    continue;
                };
                let pose_changed = position.distance_squared(record.last_position) > 1e-8
                    || rotation.dot(record.last_rotation).abs() < 1.0 - 1e-6;
                if pose_changed && !record.is_static && !record.is_trigger {
                    let center = position + rotation * record.center_offset;
                    if !valid_position(center) {
                        continue;
                    }
                    if let Some(world_ref) = &mut self.inner {
                        if let Ok(mut body) = world_ref.body_mut(record.body) {
                            let _ = body.set_position_and_rotation(
                                to_rvec(center),
                                to_jolt_quat(rotation),
                                Activation::Activate,
                            );
                            let _ = body.set_linear_velocity(to_oxi(sanitize_velocity(
                                entity.velocity,
                                limits::MAX_LINEAR_VELOCITY,
                            )));
                            let _ = body.set_angular_velocity(to_oxi(sanitize_velocity(
                                entity.angular_velocity,
                                limits::MAX_ANGULAR_VELOCITY,
                            )));
                        }
                    }
                    if let Some(record_mut) = self.bodies.get_mut(&entity.id) {
                        record_mut.last_position = position;
                        record_mut.last_rotation = rotation;
                    }
                } else if pose_changed && (record.is_static || record.is_trigger) {
                    // Static and trigger bodies follow entity edits in Jolt too.
                    let center = position + rotation * record.center_offset;
                    if valid_position(center) {
                        if let Some(world_ref) = &mut self.inner {
                            if let Ok(mut body) = world_ref.body_mut(record.body) {
                                let _ = body.set_position_and_rotation(
                                    to_rvec(center),
                                    to_jolt_quat(rotation),
                                    Activation::Activate,
                                );
                            }
                        }
                        if let Some(record_mut) = self.bodies.get_mut(&entity.id) {
                            record_mut.last_position = position;
                            record_mut.last_rotation = rotation;
                        }
                    }
                }
            } else {
                let key = RejectedKey {
                    collider,
                    scale: entity.transform.scale,
                    position: entity.transform.position,
                    orientation: entity.transform.orientation,
                };
                if self.rejected.get(&entity.id) == Some(&key) {
                    continue;
                }
                self.register_entity(entity);
            }
        }
    }

    /// Advance Jolt by `fixed_dt`, write poses/velocities back into the world,
    /// and return new contact events. `gravity` is a positive downward magnitude.
    pub fn step(&mut self, world: &mut World, fixed_dt: f32, gravity: f32) -> Vec<CollisionEvent> {
        let start = Instant::now();
        if !fixed_dt.is_finite() || fixed_dt <= 0.0 {
            self.last_step_ms = 0.0;
            return Vec::new();
        }
        let dt = fixed_dt.clamp(JoltWorld::MIN_DELTA_TIME, JoltWorld::MAX_DELTA_TIME);
        self.sync_from_world(world);

        let gravity_y = if gravity.is_finite() {
            -gravity.abs().min(limits::MAX_ACCELERATION)
        } else {
            -9.81
        };
        let Some(jolt) = &mut self.inner else {
            self.last_step_ms = start.elapsed().as_secs_f32() * 1000.0;
            return Vec::new();
        };
        if (self.gravity_y - gravity_y).abs() > 1e-5 {
            match jolt.set_gravity(JoltVec3::new(0.0, gravity_y, 0.0)) {
                Ok(()) => self.gravity_y = gravity_y,
                Err(err) => warn_throttled(
                    &mut self.last_error_warning,
                    format!("set_gravity failed: {err}"),
                ),
            }
        }

        // Record body velocities before the solve so new contacts can report a
        // closing speed along the contact normal.
        let pre_step_velocities: HashMap<EntityId, Vec3> = self
            .bodies
            .iter()
            .filter_map(|(id, record)| {
                jolt.body(record.body)
                    .ok()
                    .map(|body| (*id, from_oxi(body.linear_velocity())))
            })
            .collect();

        match jolt.step(dt) {
            Ok(report) => {
                if !report.is_complete() {
                    warn_report_throttled(&mut self.last_report_warning, report);
                }
            }
            Err(err) => {
                warn_throttled(
                    &mut self.last_error_warning,
                    format!("step was rejected: {err}"),
                );
                self.last_step_ms = start.elapsed().as_secs_f32() * 1000.0;
                return Vec::new();
            }
        }

        // Read new contacts before taking poses.
        let mut events = Vec::new();
        let world_events = jolt.take_events();
        for event in &world_events.contacts {
            let ContactEvent::Added {
                manifold,
                settings,
                ..
            } = event
            else {
                continue;
            };
            let pair = manifold.pair;
            let Some(mut a) = self.body_to_entity.get(&pair.body1).copied() else {
                continue;
            };
            let Some(mut b) = self.body_to_entity.get(&pair.body2).copied() else {
                continue;
            };
            let a_is_trigger = self.bodies.get(&a).map(|r| r.is_trigger).unwrap_or(false);
            let b_is_trigger = self.bodies.get(&b).map(|r| r.is_trigger).unwrap_or(false);
            let is_trigger = settings.is_sensor() || a_is_trigger || b_is_trigger;
            // Keep the trigger entity as `a`, matching the pure-math solver.
            if b_is_trigger && !a_is_trigger {
                std::mem::swap(&mut a, &mut b);
            }
            let normal_raw = from_oxi(manifold.normal);
            let normal = normal_raw.normalize_or_zero();
            let normal = if normal.length_squared() > 0.5 {
                normal
            } else {
                Vec3::Y
            };
            let contact_point = manifold.points.first().map(|point| {
                (from_rvec(point.point_on1) + from_rvec(point.point_on2)) * 0.5
            });
            let impact_speed = if is_trigger {
                0.0
            } else {
                let va = pre_step_velocities.get(&a).copied().unwrap_or(Vec3::ZERO);
                let vb = pre_step_velocities.get(&b).copied().unwrap_or(Vec3::ZERO);
                (va - vb).dot(normal).abs()
            };
            events.push(CollisionEvent {
                a,
                b,
                is_trigger,
                normal,
                penetration: manifold.penetration_depth.max(0.0),
                contact_point,
                impact_speed,
            });
        }

        // Write poses and velocities back to the entities.
        let mut updates: Vec<(EntityId, Vec3, Quat, Vec3, Vec3)> = Vec::new();
        for (&entity_id, record) in &self.bodies {
            if record.is_static {
                continue;
            }
            let Ok(body) = jolt.body(record.body) else {
                continue;
            };
            let body_pos = from_rvec(body.position());
            let body_rot = from_oxi_quat(body.rotation());
            let body_rot = if body_rot.is_finite() && body_rot.length_squared() > 1e-12 {
                body_rot.normalize()
            } else {
                Quat::IDENTITY
            };
            let entity_pos = body_pos - body_rot * record.center_offset;
            if !entity_pos.is_finite() {
                continue;
            }
            let lin = from_oxi(body.linear_velocity());
            let ang = from_oxi(body.angular_velocity());
            updates.push((entity_id, entity_pos, body_rot, lin, ang));
        }
        for (entity_id, position, rotation, lin, ang) in updates {
            if let Some(entity) = world.entity_by_id_mut(entity_id) {
                entity.transform.position = position;
                if !entity.transform.set_orientation(rotation) {
                    entity.transform.orientation = Some(rotation);
                    let (x, y, z) = rotation.to_euler(EulerRot::XYZ);
                    entity.transform.rotation = Vec3::new(x, y, z);
                }
                entity.velocity = if lin.is_finite() { lin } else { Vec3::ZERO };
                entity.angular_velocity = if ang.is_finite() { ang } else { Vec3::ZERO };
            }
            if let Some(record) = self.bodies.get_mut(&entity_id) {
                record.last_position = position;
                record.last_rotation = rotation;
            }
        }

        self.last_step_ms = start.elapsed().as_secs_f32() * 1000.0;
        events
    }

    #[allow(dead_code)] // Public impulse helper reserved for games and tests.
    pub fn apply_impulse(&mut self, id: EntityId, impulse: Vec3) -> bool {
        if !impulse.is_finite() || !valid_position(impulse) {
            eprintln!("Warning: physics impulse rejected: non-finite or out of range");
            return false;
        }
        let Some(record) = self.bodies.get(&id).copied() else {
            return false;
        };
        let Some(world) = &mut self.inner else {
            return false;
        };
        match world
            .body_mut(record.body)
            .and_then(|mut body| body.add_impulse(to_oxi(impulse)))
        {
            Ok(()) => true,
            Err(err) => {
                eprintln!("Warning: physics apply_impulse({id:?}) failed: {err}");
                false
            }
        }
    }

    pub fn apply_impulse_at_point(&mut self, id: EntityId, impulse: Vec3, world_point: Vec3) -> bool {
        if !impulse.is_finite() || !valid_position(impulse) || !valid_position(world_point) {
            eprintln!("Warning: physics point impulse rejected: non-finite or out of range");
            return false;
        }
        let Some(record) = self.bodies.get(&id).copied() else {
            return false;
        };
        let Some(world) = &mut self.inner else {
            return false;
        };
        match world
            .body_mut(record.body)
            .and_then(|mut body| body.add_impulse_at_point(to_oxi(impulse), to_rvec(world_point)))
        {
            Ok(()) => true,
            Err(err) => {
                eprintln!("Warning: physics apply_impulse_at_point({id:?}) failed: {err}");
                false
            }
        }
    }

    /// Cast a ray against real Jolt shapes. Triggers are included as hits.
    pub fn raycast(
        &self,
        ray: &Ray,
        max_distance: f32,
        ignore: Option<EntityId>,
    ) -> Option<RayHit> {
        if !max_distance.is_finite() || max_distance <= 0.0 {
            return None;
        }
        if !valid_position(ray.origin) || !ray.direction.is_finite() {
            return None;
        }
        let direction = ray.direction.normalize_or_zero();
        if direction.length_squared() < 0.5 {
            return None;
        }
        let jolt = self.inner.as_ref()?;
        let ray_len = max_distance.min(limits::MAX_POSITION);
        let scaled_direction = direction * ray_len;
        if !scaled_direction.is_finite() {
            return None;
        }
        let cast = RayCast::new(to_rvec(ray.origin), to_oxi(scaled_direction));
        let filter = match ignore.and_then(|id| self.bodies.get(&id)).map(|r| r.body) {
            Some(body) => QueryFilter::new().exclude_body(body),
            None => QueryFilter::new(),
        };
        let hit = jolt.cast_ray(&cast, &filter).ok().flatten()?;
        let entity_id = self
            .body_to_entity
            .get(&hit.body)
            .copied()
            .or_else(|| {
                self.static_meshes
                    .iter()
                    .find(|record| record.body == hit.body)
                    .and_then(|record| record.owner)
            })
            .unwrap_or(EntityId(0));
        let distance = hit.distance.clamp(0.0, max_distance);
        let point = ray.origin + direction * distance;
        let normal_raw = from_oxi(hit.normal);
        let normal = normal_raw.normalize_or_zero();
        let normal = if normal.length_squared() > 0.5 {
            normal
        } else {
            -direction
        };
        Some(RayHit {
            entity_id,
            distance,
            point,
            normal,
        })
    }

    /// Add a static triangle-mesh body (ramp, terrain or GLB prop) from local
    /// vertex positions and triangle indices. The mesh is local to `position`
    /// and `rotation`. Returns an error string when Jolt rejects the mesh.
    #[allow(dead_code)] // Public static triangle-mesh API reserved for games.
    pub fn add_static_triangle_mesh(
        &mut self,
        vertices: &[[f32; 3]],
        triangles: &[[u32; 3]],
        position: Vec3,
        rotation: Quat,
        friction: f32,
        owner: Option<EntityId>,
    ) -> Result<(), String> {
        if vertices.is_empty() || triangles.is_empty() {
            return Err("triangle mesh needs vertices and triangles".to_string());
        }
        let Some(world) = &mut self.inner else {
            return Err("physics world is unavailable".to_string());
        };
        if !valid_position(position) {
            return Err("mesh position is non-finite or out of range".to_string());
        }
        let rotation = if rotation.is_finite() && rotation.length_squared() > 1e-12 {
            rotation.normalize()
        } else {
            return Err("mesh rotation is not a finite non-zero quaternion".to_string());
        };
        let mut oxi_vertices = Vec::with_capacity(vertices.len());
        for vertex in vertices {
            if !vertex.iter().all(|value| value.is_finite() && value.abs() <= limits::MAX_SHAPE_EXTENT) {
                return Err("mesh vertex is non-finite or beyond MAX_SHAPE_EXTENT".to_string());
            }
            oxi_vertices.push(to_oxi(Vec3::from_array(*vertex)));
        }
        let (shape, dropped) = Shape::new_mesh(&oxi_vertices, triangles)
            .map_err(|err| format!("Jolt rejected triangle mesh: {err}"))?;
        if !dropped.is_empty() {
            eprintln!(
                "Warning: triangle mesh physics dropped {} tiny/degenerate triangle(s)",
                dropped.count()
            );
        }
        let settings = BodySettings::new_static()
            .object_layer(LAYER_STATIC)
            .position(to_rvec(position))
            .rotation(to_jolt_quat(rotation))
            .friction(sanitize_friction(friction))
            .user_data(owner.map(|id| id.0).unwrap_or(0));
        let body = world
            .create_body(&shape, &settings)
            .map_err(|err| format!("Jolt rejected static mesh body: {err}"))?;
        self.static_meshes.push(StaticMeshRecord { body, owner });
        Ok(())
    }

    /// Create a fixed (weld) constraint between two entities at a world point.
    #[allow(dead_code)] // Public constraint builder reserved for games.
    pub fn create_fixed_constraint(
        &mut self,
        a: EntityId,
        b: EntityId,
        world_point: Vec3,
    ) -> Option<ConstraintHandle> {
        let (body_a, body_b) = self.constraint_bodies(a, b)?;
        if !valid_position(world_point) {
            eprintln!("Warning: fixed constraint rejected: invalid point");
            return None;
        }
        let settings = FixedConstraintSettings::new(
            to_rvec(world_point),
            to_oxi(Vec3::X),
            to_oxi(Vec3::Y),
        );
        let id = self
            .inner
            .as_mut()?
            .create_constraint(body_a, body_b, &settings)
            .map_err(|err| eprintln!("Warning: fixed constraint failed: {err}"))
            .ok()?;
        self.store_constraint(id.into(), a, b)
    }

    /// Create a ball/point constraint between two entities at a world point.
    #[allow(dead_code)] // Public constraint builder reserved for games.
    pub fn create_point_constraint(
        &mut self,
        a: EntityId,
        b: EntityId,
        world_point: Vec3,
    ) -> Option<ConstraintHandle> {
        let (body_a, body_b) = self.constraint_bodies(a, b)?;
        if !valid_position(world_point) {
            eprintln!("Warning: point constraint rejected: invalid point");
            return None;
        }
        let settings = PointConstraintSettings::new(to_rvec(world_point));
        let id = self
            .inner
            .as_mut()?
            .create_constraint(body_a, body_b, &settings)
            .map_err(|err| eprintln!("Warning: point constraint failed: {err}"))
            .ok()?;
        self.store_constraint(id.into(), a, b)
    }

    /// Create a hinge constraint. `axis` and `normal_axis` must be unit-length
    /// and perpendicular; `limits` is an optional `(min, max)` angle range.
    #[allow(dead_code)] // Public constraint builder reserved for games.
    pub fn create_hinge_constraint(
        &mut self,
        a: EntityId,
        b: EntityId,
        world_point: Vec3,
        axis: Vec3,
        normal_axis: Vec3,
        limits: Option<(f32, f32)>,
    ) -> Option<ConstraintHandle> {
        let (body_a, body_b) = self.constraint_bodies(a, b)?;
        if !valid_position(world_point) {
            eprintln!("Warning: hinge constraint rejected: invalid point");
            return None;
        }
        let axis = axis.normalize_or_zero();
        let normal_axis = normal_axis.normalize_or_zero();
        if axis.length_squared() < 0.5
            || normal_axis.length_squared() < 0.5
            || axis.dot(normal_axis).abs() > 1e-3
        {
            eprintln!("Warning: hinge constraint rejected: axes must be unit and perpendicular");
            return None;
        }
        let mut settings =
            HingeConstraintSettings::new(to_rvec(world_point), to_oxi(axis), to_oxi(normal_axis));
        if let Some((min, max)) = limits {
            if !min.is_finite() || !max.is_finite() || min > 0.0 || max < 0.0 || min < -std::f32::consts::PI || max > std::f32::consts::PI {
                eprintln!("Warning: hinge constraint rejected: invalid limits");
                return None;
            }
            settings = settings.limits(min, max);
        }
        let id = self
            .inner
            .as_mut()?
            .create_constraint(body_a, body_b, &settings)
            .map_err(|err| eprintln!("Warning: hinge constraint failed: {err}"))
            .ok()?;
        self.store_constraint(id.into(), a, b)
    }

    #[allow(dead_code)] // Public constraint API reserved for games.
    pub fn remove_constraint(&mut self, handle: ConstraintHandle) -> bool {
        let Some(record) = self.constraints.remove(&handle.raw) else {
            return false;
        };
        let Some(world) = &mut self.inner else {
            return true;
        };
        if let Err(err) = world.remove_constraint(record.internal) {
            eprintln!("Warning: physics remove_constraint failed: {err}");
        }
        true
    }

    #[allow(dead_code)] // Public constraint query reserved for games and tests.
    pub fn constraint_count(&self) -> usize {
        self.constraints.len()
    }

    #[allow(dead_code)] // Internal helper for the reserved public constraint builders.
    fn store_constraint(
        &mut self,
        internal: AnyConstraintId,
        a: EntityId,
        b: EntityId,
    ) -> Option<ConstraintHandle> {
        let handle = ConstraintHandle {
            raw: internal.to_raw(),
        };
        self.constraints.insert(
            handle.raw,
            ConstraintRecord {
                internal,
                a,
                b,
            },
        );
        Some(handle)
    }

    #[allow(dead_code)] // Internal helper for the reserved public constraint builders.
    fn constraint_bodies(&self, a: EntityId, b: EntityId) -> Option<(BodyId, BodyId)> {
        if a == b {
            eprintln!("Warning: constraint rejected: the two entities are the same");
            return None;
        }
        let body_a = self.bodies.get(&a)?.body;
        let body_b = self.bodies.get(&b)?.body;
        Some((body_a, body_b))
    }

    fn remove_body_internal(&mut self, id: EntityId) -> bool {
        let Some(record) = self.bodies.remove(&id) else {
            return false;
        };
        let handles: Vec<u32> = self
            .constraints
            .iter()
            .filter(|(_, constraint)| constraint.a == id || constraint.b == id)
            .map(|(raw, _)| *raw)
            .collect();
        for raw in handles {
            if let Some(constraint) = self.constraints.remove(&raw) {
                if let Some(world) = &mut self.inner {
                    if let Err(err) = world.remove_constraint(constraint.internal) {
                        eprintln!("Warning: physics remove_constraint failed: {err}");
                    }
                }
            }
        }
        self.body_to_entity.remove(&record.body);
        if let Some(world) = &mut self.inner {
            if let Err(err) = world.remove_body(record.body) {
                eprintln!("Warning: physics remove_body({id:?}) failed: {err}");
            }
        }
        true
    }

    fn reject_entity(&mut self, entity: &Entity, collider: Collider, reason: String) {
        eprintln!(
            "Warning: physics skipped entity {:?} ({}): {reason}",
            entity.id, entity.name
        );
        self.rejected.insert(
            entity.id,
            RejectedKey {
                collider,
                scale: entity.transform.scale,
                position: entity.transform.position,
                orientation: entity.transform.orientation,
            },
        );
    }

    fn log_init_error_once(&self) {
        if let Some(err) = &self.last_init_error {
            eprintln!("Warning: physics unavailable: {err}");
        }
    }

}

impl Drop for PhysicsWorld {
    fn drop(&mut self) {
        // Drop our maps first; the Jolt world removes constraints and bodies in
        // dependency order when it is dropped.
        self.constraints.clear();
        self.bodies.clear();
        self.body_to_entity.clear();
        self.static_meshes.clear();
        self.rejected.clear();
        self.inner = None;
    }
}

fn make_world(gravity_y: f32) -> Result<JoltWorld, String> {
    let mut layers = CollisionLayers::new(2);
    let static_layer = layers.add_object_layer(BroadPhaseLayer::NON_MOVING);
    let dynamic_layer = layers.add_object_layer(BroadPhaseLayer::MOVING);
    let trigger_layer = layers.add_object_layer(BroadPhaseLayer::MOVING);
    debug_assert_eq!(static_layer, LAYER_STATIC);
    debug_assert_eq!(dynamic_layer, LAYER_DYNAMIC);
    debug_assert_eq!(trigger_layer, LAYER_TRIGGER);
    layers
        .enable_collision(dynamic_layer, static_layer)
        .enable_collision(dynamic_layer, dynamic_layer)
        .enable_collision(trigger_layer, static_layer)
        .enable_collision(trigger_layer, dynamic_layer)
        .enable_collision(trigger_layer, trigger_layer);
    let settings = WorldSettings::default()
        .single_threaded()
        .gravity(JoltVec3::new(0.0, gravity_y, 0.0))
        .layers(layers)
        .max_bodies(MAX_BODIES);
    let mut world = JoltWorld::new(settings).map_err(|err| format!("{err:?}"))?;
    world.set_event_settings(default_event_settings());
    Ok(world)
}

fn warn_throttled(last: &mut Option<Instant>, message: String) {
    let now = Instant::now();
    let should_log = last
        .map(|previous| now.duration_since(previous).as_secs_f32() >= REPORT_WARN_INTERVAL_SECS)
        .unwrap_or(true);
    if should_log {
        *last = Some(now);
        eprintln!("Warning: Jolt physics {message}");
    }
}

fn warn_report_throttled(last: &mut Option<Instant>, report: oxijolt::StepReport) {
    let now = Instant::now();
    let should_log = last
        .map(|previous| now.duration_since(previous).as_secs_f32() >= REPORT_WARN_INTERVAL_SECS)
        .unwrap_or(true);
    if should_log {
        *last = Some(now);
        eprintln!(
            "Warning: Jolt step dropped contacts (manifold_cache_full={}, body_pair_cache_full={}, contact_constraints_full={})",
            report.manifold_cache_full,
            report.body_pair_cache_full,
            report.contact_constraints_full
        );
    }
}

fn validate_pose(entity: &Entity) -> Result<(Vec3, Quat), String> {
    let position = entity.transform.position;
    if !valid_position(position) {
        return Err("position is non-finite or outside MAX_POSITION".to_string());
    }
    let raw_rotation = match entity.transform.orientation {
        Some(q) => q,
        None => {
            let r = entity.transform.rotation;
            if !r.is_finite() {
                return Err("Euler rotation is non-finite".to_string());
            }
            Quat::from_euler(EulerRot::XYZ, r.x, r.y, r.z)
        }
    };
    if !raw_rotation.is_finite() || raw_rotation.length_squared() <= 1e-12 {
        return Err("orientation is non-finite or zero length".to_string());
    }
    let rotation = raw_rotation.normalize();
    if !rotation.is_finite() || (rotation.length_squared() - 1.0).abs() > 1e-4 {
        return Err("orientation is not a unit quaternion".to_string());
    }
    Ok((position, rotation))
}

fn build_shape(collider: Collider, scale: Vec3) -> Result<(Shape, Vec3), String> {
    if !scale.is_finite() {
        return Err("scale is non-finite".to_string());
    }
    let scale = scale.abs();
    if scale.min_element() <= 1e-4 {
        return Err("scale has a zero or near-zero axis".to_string());
    }
    match collider.shape {
        ColliderShape::Box {
            half_extents,
            offset,
        } => {
            let half = Vec3::from_array(half_extents).abs() * scale;
            validate_extent(half, "box half extent")?;
            let offset = Vec3::from_array(offset) * scale;
            if !offset.is_finite() || offset.abs().max_element() > limits::MAX_SHAPE_EXTENT {
                return Err("box offset is non-finite or too large".to_string());
            }
            let shape = Shape::new_box(to_oxi(half)).map_err(|err| format!("box shape: {err}"))?;
            Ok((shape, offset))
        }
        ColliderShape::Sphere { radius, offset } => {
            let radius = radius.abs() * scale.max_element();
            if !radius.is_finite() || radius <= 1e-4 || radius > limits::MAX_SHAPE_EXTENT {
                return Err("sphere radius must be positive and within MAX_SHAPE_EXTENT".to_string());
            }
            let offset = Vec3::from_array(offset) * scale;
            if !offset.is_finite() || offset.abs().max_element() > limits::MAX_SHAPE_EXTENT {
                return Err("sphere offset is non-finite or too large".to_string());
            }
            let shape =
                Shape::new_sphere(radius).map_err(|err| format!("sphere shape: {err}"))?;
            Ok((shape, offset))
        }
        ColliderShape::Capsule {
            half_height,
            radius,
            offset,
        } => {
            let radius = radius.abs() * scale.x.max(scale.z);
            let half_height = half_height.abs() * scale.y;
            if !radius.is_finite()
                || !half_height.is_finite()
                || radius <= 1e-4
                || half_height <= 1e-4
                || radius + half_height > limits::MAX_SHAPE_EXTENT
            {
                return Err("capsule dimensions must be positive and within MAX_SHAPE_EXTENT".to_string());
            }
            let offset = Vec3::from_array(offset) * scale;
            if !offset.is_finite() || offset.abs().max_element() > limits::MAX_SHAPE_EXTENT {
                return Err("capsule offset is non-finite or too large".to_string());
            }
            let shape =
                Shape::new_capsule(half_height, radius).map_err(|err| format!("capsule shape: {err}"))?;
            Ok((shape, offset))
        }
    }
}

fn validate_extent(extent: Vec3, label: &str) -> Result<(), String> {
    if !extent.is_finite()
        || extent.min_element() <= 1e-4
        || extent.max_element() > limits::MAX_SHAPE_EXTENT
    {
        return Err(format!("{label} must be positive and within MAX_SHAPE_EXTENT"));
    }
    Ok(())
}

fn valid_position(position: Vec3) -> bool {
    position.is_finite() && position.abs().max_element() <= limits::MAX_POSITION
}

fn sanitize_friction(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, limits::MAX_FRICTION)
    } else {
        0.5
    }
}

fn sanitize_restitution(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn sanitize_damping(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0).min(100.0)
    } else {
        0.05
    }
}

fn sanitize_velocity(value: Vec3, max_length: f32) -> Vec3 {
    if !value.is_finite() {
        return Vec3::ZERO;
    }
    let limit = max_length * 0.99;
    if value.length() > limit {
        value.normalize() * limit
    } else {
        value
    }
}

fn to_oxi(value: Vec3) -> JoltVec3 {
    JoltVec3::new(value.x, value.y, value.z)
}

fn from_oxi(value: JoltVec3) -> Vec3 {
    Vec3::new(value.x, value.y, value.z)
}

fn to_rvec(value: Vec3) -> RVec3 {
    RVec3::new(value.x as Real, value.y as Real, value.z as Real)
}

fn from_rvec(value: RVec3) -> Vec3 {
    Vec3::new(value.x as f32, value.y as f32, value.z as f32)
}

fn to_jolt_quat(value: Quat) -> JoltQuat {
    JoltQuat::from_xyzw(value.x, value.y, value.z, value.w)
}

fn from_oxi_quat(value: JoltQuat) -> Quat {
    Quat::from_xyzw(value.x, value.y, value.z, value.w)
}

/// Event settings used by the wrapper: report new and removed contacts, not
/// persisted contacts, so gameplay triggers fire once per overlap.
pub fn default_event_settings() -> EventSettings {
    EventSettings::default().contacts(true)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::transform::Transform;

    fn box_collider(half_extents: [f32; 3], is_static: bool) -> Collider {
        Collider {
            shape: ColliderShape::Box {
                half_extents,
                offset: [0.0, 0.0, 0.0],
            },
            is_static,
            is_trigger: false,
            use_gravity: false,
            mass: 1.0,
            friction: 0.5,
            restitution: 0.0,
            linear_damping: 0.05,
            angular_damping: 0.05,
            use_ccd: false,
        }
    }

    fn static_floor(min_x: f32, max_x: f32) -> Entity {
        let half_x = (max_x - min_x) * 0.5;
        let center_x = (min_x + max_x) * 0.5;
        Entity::new(
            Transform::from_translation_rotation_scale(
                Vec3::new(center_x, -0.25, 0.0),
                Vec3::ZERO,
                Vec3::ONE,
            ),
            0,
        )
        .with_name("floor")
        .with_collider(box_collider([half_x, 0.25, 4.0], true))
    }

    fn dynamic_cube(position: Vec3, scale: f32) -> Entity {
        let mut collider = box_collider([0.5, 0.5, 0.5], false);
        collider.use_gravity = true;
        Entity::new(
            Transform::from_translation_rotation_scale(
                position,
                Vec3::ZERO,
                Vec3::splat(scale),
            ),
            0,
        )
        .with_collider(collider)
    }

    #[test]
    fn off_center_drop_gains_angular_velocity_and_rotates() {
        let mut world = World::new();
        // Narrow ledge: the cube's center is just inside the edge, so gravity
        // creates a torque and tips it off.
        world.spawn_entity(static_floor(-0.5, 0.5));
        // Center of mass is past the ledge edge, so the cube must tip and fall.
        let cube = world.spawn_entity(dynamic_cube(Vec3::new(0.62, 1.2, 0.0), 0.5));
        let cube_id = world.entities()[cube].id;

        let mut physics = PhysicsWorld::new();
        physics.sync_from_world(&world);
        let mut max_angular_speed: f32 = 0.0;
        for _ in 0..120 {
            physics.step(&mut world, 1.0 / 60.0, 9.81);
            let entity = world.entity_by_id(cube_id).unwrap();
            max_angular_speed = max_angular_speed.max(entity.angular_velocity.length());
        }
        let entity = world.entity_by_id(cube_id).unwrap();
        assert!(entity.transform.position.is_finite());
        assert!(
            max_angular_speed > 0.2,
            "expected off-center contact to spin the cube, max angular speed was {max_angular_speed}"
        );
        let rotation = entity.transform.rotation_quat();
        let angle = rotation.angle_between(Quat::IDENTITY).abs();
        assert!(angle > 0.05, "expected a visible rotation, got {angle} rad");
    }

    #[test]
    fn stacked_boxes_settle_and_sleep() {
        let mut world = World::new();
        world.spawn_entity(static_floor(-5.0, 5.0));
        let mut ids = Vec::new();
        for layer in 0..3 {
            let cube = world.spawn_entity(dynamic_cube(
                Vec3::new(0.0, 0.5 + layer as f32 * 1.02, 0.0),
                1.0,
            ));
            ids.push(world.entities()[cube].id);
        }

        let mut physics = PhysicsWorld::new();
        physics.sync_from_world(&world);
        for _ in 0..600 {
            physics.step(&mut world, 1.0 / 60.0, 9.81);
        }
        for (layer, id) in ids.iter().enumerate() {
            let entity = world.entity_by_id(*id).unwrap();
            let p = entity.transform.position;
            assert!(p.is_finite(), "layer {layer} position is not finite: {p:?}");
            if let Some(collider) = &entity.collider {
                assert!(!collider.is_trigger);
            }
            let expected_y = 0.5 + layer as f32;
            assert!(
                (p.y - expected_y).abs() < 0.2,
                "layer {layer} sank or exploded: y={} expected~{expected_y}",
                p.y
            );
            assert!(
                p.x.abs() < 0.25 && p.z.abs() < 0.25,
                "layer {layer} drifted sideways: {p:?}"
            );
        }
        assert!(
            ids.iter().all(|id| physics.is_sleeping(*id)),
            "settled stack should go to sleep"
        );
    }

    #[test]
    fn impulse_at_point_rotates_box_but_center_impulse_does_not() {
        let mut world = World::new();
        let cube = world.spawn_entity(dynamic_cube(Vec3::ZERO, 1.0));
        let cube_id = world.entities()[cube].id;
        let mut physics = PhysicsWorld::new();
        physics.sync_from_world(&world);
        physics.step(&mut world, 1.0 / 60.0, 0.0);

        let impulse = Vec3::new(0.0, 0.0, 3.5);
        assert!(physics.apply_impulse_at_point(
            cube_id,
            impulse,
            Vec3::new(0.35, 0.15, 0.0)
        ));
        for _ in 0..30 {
            physics.step(&mut world, 1.0 / 60.0, 0.0);
        }
        let entity = world.entity_by_id(cube_id).unwrap();
        let angle = entity
            .transform
            .rotation_quat()
            .angle_between(Quat::IDENTITY)
            .abs();
        assert!(
            angle > 0.05,
            "off-center impulse must create real torque, angle={angle}"
        );
        assert!(
            entity.angular_velocity.length() > 0.05,
            "box should still spin after impulse, angular velocity={:?}",
            entity.angular_velocity
        );

        // A center impulse moves the body without generating torque.
        let mut world_center = World::new();
        let center_cube = world_center.spawn_entity(dynamic_cube(Vec3::ZERO, 1.0));
        let center_id = world_center.entities()[center_cube].id;
        let mut physics_center = PhysicsWorld::new();
        physics_center.sync_from_world(&world_center);
        physics_center.step(&mut world_center, 1.0 / 60.0, 0.0);
        assert!(physics_center.apply_impulse_at_point(center_id, impulse, Vec3::ZERO));
        for _ in 0..30 {
            physics_center.step(&mut world_center, 1.0 / 60.0, 0.0);
        }
        let center_entity = world_center.entity_by_id(center_id).unwrap();
        assert!(
            center_entity.angular_velocity.length() < 1e-3,
            "center impulse must not spin the box"
        );
    }

    #[test]
    fn trigger_emits_event_without_pushing_kinematic_or_dynamic_body() {
        let mut world = World::new();
        let trigger = world.spawn_entity(
            Entity::new(
                Transform::from_translation_rotation_scale(
                    Vec3::new(1.5, 0.0, 0.0),
                    Vec3::ZERO,
                    Vec3::ONE,
                ),
                0,
            )
            .with_name("trigger")
            .with_collider(Collider {
                shape: ColliderShape::Sphere {
                    radius: 1.0,
                    offset: [0.0, 0.0, 0.0],
                },
                is_static: true,
                is_trigger: true,
                use_gravity: false,
                ..Collider::default()
            }),
        );
        let mover = world.spawn_entity(dynamic_cube(Vec3::new(1.5, 0.0, 0.0), 0.5));
        world.entities_mut()[mover].collider.as_mut().unwrap().use_gravity = false;
        let trigger_id = world.entities()[trigger].id;
        let mover_id = world.entities()[mover].id;

        let mut physics = PhysicsWorld::new();
        physics.sync_from_world(&world);
        let events = physics.step(&mut world, 1.0 / 60.0, 9.81);
        let event = events
            .iter()
            .find(|event| event.is_trigger && event.b == mover_id)
            .expect("trigger overlap event");
        assert_eq!(event.a, trigger_id);
        let mover = world.entity_by_id(mover_id).unwrap();
        assert!(
            (mover.transform.position - Vec3::new(1.5, 0.0, 0.0)).length() < 1e-4,
            "sensor must not push the body: {:?}",
            mover.transform.position
        );
        assert!(
            mover.velocity.length() < 1e-4,
            "sensor gave velocity: {:?}",
            mover.velocity
        );
    }

    #[test]
    fn raycast_hits_rotated_box_and_despawn_removes_body() {
        let mut world = World::new();
        let mut transform = Transform::from_translation_rotation_scale(
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ONE,
        );
        transform.set_orientation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_4));
        let box_entity = world.spawn_entity(
            Entity::new(transform, 0).with_collider(box_collider([0.5, 0.5, 0.5], true)),
        );
        let box_id = world.entities()[box_entity].id;

        let mut physics = PhysicsWorld::new();
        physics.sync_from_world(&world);
        // Rotated 45 degrees around Y, the square boundary is |x| + |z| = 0.5*sqrt(2).
        // At x = 0.4 the surface is at z = 0.3071, so from z = 3 the hit distance is 2.6929.
        let ray = Ray::new(Vec3::new(0.4, 0.0, 3.0), Vec3::NEG_Z);
        let hit = physics
            .raycast(&ray, 10.0, None)
            .expect("rotated box should be hit");
        assert_eq!(hit.entity_id, box_id);
        let expected = 3.0 - (0.5 * 2.0_f32.sqrt() - 0.4);
        assert!(
            (hit.distance - expected).abs() < 0.03,
            "distance {} expected {expected}",
            hit.distance
        );
        assert!((hit.point.z - (expected - 3.0) * -1.0).abs() < 0.05);

        // Despawning the entity removes the body from Jolt; rays no longer hit it.
        assert!(world.despawn(box_id));
        physics.sync_from_world(&world);
        assert!(!physics.contains_entity(box_id));
        assert_eq!(physics.body_count(), 0);
        assert!(physics.raycast(&ray, 10.0, None).is_none());
    }

    #[test]
    fn collision_event_reports_contact_point_and_impact_speed() {
        let mut world = World::new();
        world.spawn_entity(static_floor(-5.0, 5.0));
        let cube = world.spawn_entity(
            Entity::new(
                Transform::from_translation_rotation_scale(
                    Vec3::new(0.0, 0.4, 0.0),
                    Vec3::ZERO,
                    Vec3::ONE,
                ),
                0,
            )
            .with_collider(box_collider([0.5, 0.5, 0.5], false))
            .with_velocity(Vec3::new(0.0, -5.0, 0.0)),
        );
        let cube_id = world.entities()[cube].id;
        let mut physics = PhysicsWorld::new();
        physics.sync_from_world(&world);
        let events = physics.step(&mut world, 1.0 / 60.0, 9.81);
        let event = events
            .iter()
            .find(|event| !event.is_trigger && (event.a == cube_id || event.b == cube_id))
            .expect("non-trigger contact event");
        let point = event.contact_point.expect("Jolt contact point");
        assert!(point.is_finite());
        assert!(point.y.abs() < 0.8, "contact point {point:?} near y=0");
        assert!(
            event.impact_speed > 4.0 && event.impact_speed < 7.0,
            "impact speed should reflect the pre-step closing velocity, got {}",
            event.impact_speed
        );
        for trigger_event in events.iter().filter(|event| event.is_trigger) {
            assert_eq!(trigger_event.impact_speed, 0.0);
        }
    }

    #[test]
    fn despawn_entity_removes_jolt_body_immediately() {
        let mut world = World::new();
        let box_entity = world.spawn_entity(
            Entity::new(Transform::default(), 0)
                .with_collider(box_collider([0.5, 0.5, 0.5], true)),
        );
        let box_id = world.entities()[box_entity].id;
        let mut physics = PhysicsWorld::new();
        physics.sync_from_world(&world);
        let ray = Ray::new(Vec3::new(0.0, 0.0, 3.0), Vec3::NEG_Z);
        assert!(physics.raycast(&ray, 10.0, None).is_some());

        // One call keeps world and Jolt in sync: no stale body and no ray hit.
        assert!(crate::physics::despawn_entity(&mut world, &mut physics, box_id));
        assert!(world.entity_by_id(box_id).is_none());
        assert!(!physics.contains_entity(box_id));
        assert_eq!(physics.body_count(), 0);
        assert!(physics.raycast(&ray, 10.0, None).is_none());
        assert!(!crate::physics::despawn_entity(&mut world, &mut physics, box_id));
    }

    #[test]
    fn despawned_floor_no_longer_collides() {
        let mut world = World::new();
        let floor = world.spawn_entity(static_floor(-5.0, 5.0));
        let floor_id = world.entities()[floor].id;
        let cube = world.spawn_entity(dynamic_cube(Vec3::new(0.0, 0.5, 0.0), 1.0));
        let cube_id = world.entities()[cube].id;

        let mut physics = PhysicsWorld::new();
        physics.sync_from_world(&world);
        assert!(world.despawn(floor_id));
        physics.sync_from_world(&world);
        for _ in 0..60 {
            physics.step(&mut world, 1.0 / 60.0, 9.81);
        }
        let entity = world.entity_by_id(cube_id).unwrap();
        assert!(
            entity.transform.position.y < -0.5,
            "cube should fall through without the floor, y={}",
            entity.transform.position.y
        );
    }

    #[test]
    fn capsule_body_drops_and_rests_on_floor() {
        let mut world = World::new();
        world.spawn_entity(static_floor(-5.0, 5.0));
        let capsule = world.spawn_entity(
            Entity::new(
                Transform::from_translation_rotation_scale(
                    Vec3::new(0.0, 2.0, 0.0),
                    Vec3::ZERO,
                    Vec3::ONE,
                ),
                0,
            )
            .with_collider(Collider {
                shape: ColliderShape::Capsule {
                    half_height: 0.5,
                    radius: 0.25,
                    offset: [0.0, 0.0, 0.0],
                },
                is_static: false,
                is_trigger: false,
                use_gravity: true,
                ..Collider::default()
            }),
        );
        let capsule_id = world.entities()[capsule].id;
        let mut physics = PhysicsWorld::new();
        physics.sync_from_world(&world);
        for _ in 0..180 {
            physics.step(&mut world, 1.0 / 60.0, 9.81);
        }
        let entity = world.entity_by_id(capsule_id).unwrap();
        // Total half height is cylinder half_height 0.5 + radius 0.25 = 0.75.
        assert!(
            (entity.transform.position.y - 0.75).abs() < 0.1,
            "capsule should rest on the floor, y={}",
            entity.transform.position.y
        );
        assert!(entity.transform.position.is_finite());
    }

    #[test]
    fn static_triangle_mesh_builder_and_constraints_work() {
        let mut world = World::new();
        let a = world.spawn_entity(dynamic_cube(Vec3::new(-0.6, 0.0, 0.0), 1.0));
        let b = world.spawn_entity(dynamic_cube(Vec3::new(0.6, 0.0, 0.0), 1.0));
        let a_id = world.entities()[a].id;
        let b_id = world.entities()[b].id;
        let mut physics = PhysicsWorld::new();
        physics.sync_from_world(&world);

        let vertices = [
            [-1.0, 0.0, -1.0],
            [1.0, 0.0, -1.0],
            [1.0, 0.0, 1.0],
            [-1.0, 0.0, 1.0],
        ];
        let triangles = [[0, 1, 2], [0, 2, 3]];
        physics
            .add_static_triangle_mesh(
                &vertices,
                &triangles,
                Vec3::new(0.0, -1.0, 0.0),
                Quat::IDENTITY,
                0.6,
                None,
            )
            .unwrap();

        let fixed = physics
            .create_fixed_constraint(a_id, b_id, Vec3::ZERO)
            .expect("fixed constraint");
        assert_eq!(physics.constraint_count(), 1);
        assert!(physics.remove_constraint(fixed));
        assert_eq!(physics.constraint_count(), 0);

        let point = physics
            .create_point_constraint(a_id, b_id, Vec3::ZERO)
            .expect("point constraint");
        assert_eq!(physics.constraint_count(), 1);
        assert!(physics.remove_constraint(point));

        let hinge = physics
            .create_hinge_constraint(a_id, b_id, Vec3::ZERO, Vec3::Y, Vec3::X, Some((-0.5, 0.5)))
            .expect("hinge constraint");
        assert_eq!(physics.constraint_count(), 1);
        assert!(physics.remove_constraint(hinge));
        assert_eq!(physics.constraint_count(), 0);

        // Removing an entity also removes its constraints cleanly.
        let _ = physics.create_point_constraint(a_id, b_id, Vec3::ZERO);
        assert!(physics.unregister_entity(a_id));
        assert_eq!(physics.constraint_count(), 0);
        // Remaining: dynamic box `b` plus the static triangle-mesh body.
        assert_eq!(physics.body_count(), 2);
    }
}
