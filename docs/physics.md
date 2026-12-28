# Physics

`src/physics/jolt.rs` wraps `oxijolt` **2.0.1+jolt-5.7.0** (Jolt Physics 5.7)
and links Jolt/joltc statically. Each `PhysicsWorld` owns an independent Jolt
world with its own event settings. `src/physics/mod.rs` re-exports
`PhysicsWorld` and `ConstraintHandle`, and keeps pure-math helpers.

Gravity sign convention: `world.environment.gravity` is a **positive downward**
magnitude. `step(world, dt, gravity)` converts it with `-gravity.abs()`.

## `PhysicsWorld` public API

```rust
pub fn new() -> Self
pub fn is_available(&self) -> bool
pub fn init_error(&self) -> Option<&str>
pub fn reset(&mut self)
pub fn body_count(&self) -> usize
pub fn active_body_count(&self) -> usize
pub fn contains_entity(&self, id: EntityId) -> bool
pub fn is_sleeping(&self, id: EntityId) -> bool
pub fn register_entity(&mut self, entity: &Entity) -> bool
pub fn unregister_entity(&mut self, id: EntityId) -> bool
pub fn sync_from_world(&mut self, world: &World)
pub fn step(&mut self, world: &mut World, fixed_dt: f32, gravity: f32) -> Vec<CollisionEvent>
pub fn apply_impulse(&mut self, id: EntityId, impulse: Vec3) -> bool
pub fn apply_impulse_at_point(&mut self, id: EntityId, impulse: Vec3, world_point: Vec3) -> bool
pub fn raycast(&self, ray: &Ray, max_distance: f32, ignore: Option<EntityId>) -> Option<RayHit>
pub fn add_static_triangle_mesh(
    &mut self, vertices: &[[f32; 3]], triangles: &[[u32; 3]],
    position: Vec3, rotation: Quat, friction: f32, owner: Option<EntityId>,
) -> Result<(), String>
pub fn create_fixed_constraint(&mut self, a: EntityId, b: EntityId, world_point: Vec3) -> Option<ConstraintHandle>
pub fn create_point_constraint(&mut self, a: EntityId, b: EntityId, world_point: Vec3) -> Option<ConstraintHandle>
pub fn create_hinge_constraint(
    &mut self, a: EntityId, b: EntityId, world_point: Vec3,
    axis: Vec3, normal_axis: Vec3, limits: Option<(f32, f32)>,
) -> Option<ConstraintHandle>
pub fn remove_constraint(&mut self, handle: ConstraintHandle) -> bool
pub fn constraint_count(&self) -> usize
```

`last_step_ms: f32` is a public field on `PhysicsWorld`, not a method.
`default_event_settings()` is also public: `EventSettings::default().contacts(true)`
(new/removed contacts).

## Colliders (`src/scene/entity.rs`)

`Collider` fields and serde defaults:

| Field | Default | Notes |
|-------|---------|-------|
| `shape` | `Box { half_extents: [0.5, 0.5, 0.5], offset: [0, 0, 0] }` | `ColliderShape::Box`, `Sphere`, `Capsule` |
| `is_static` | `false` | Static = immovable body |
| `is_trigger` | `false` | Sensor; reports overlap without push-out |
| `use_gravity` | `true` | Only for dynamic non-triggers |
| `mass` | `1.0` (`#[serde(default = "default_mass")]`) | kg; `<= 0` or non-finite lets Jolt use shape density |
| `friction` | `0.5` | Clamped `0..=limits::MAX_FRICTION` |
| `restitution` | `0.0` | Clamped `0..=1`; body uses `max(collider.restitution, entity.restitution)` |
| `linear_damping` | `0.05` | Clamped `0..=100` |
| `angular_damping` | `0.05` | Clamped `0..=100` |
| `use_ccd` | `false` | Jolt `MotionQuality::LinearCast` |

Shapes:

```rust
pub enum ColliderShape {
    Box { half_extents: [f32; 3], offset: [f32; 3] },
    Sphere { radius: f32, offset: [f32; 3] },
    Capsule { half_height: f32, radius: f32, offset: [f32; 3] },
}
```

Scale is multiplied into the shape: Box half extents by `scale`, Sphere radius
by max scale axis, Capsule radius by `max(scale.x, scale.z)` and half height by
`scale.y`. Offsets are scaled too. Shape dimensions must be positive and fit
`oxijolt::limits::MAX_SHAPE_EXTENT`.

Object layers (`make_world`): `LAYER_STATIC` (0), `LAYER_DYNAMIC` (1),
`LAYER_TRIGGER` (2). Collision masks: dynamic-static, dynamic-dynamic,
trigger-static, trigger-dynamic and trigger-trigger. Triggers use `BodySettings`
static (if `is_static`) or kinematic plus `sensor(true)`; non-trigger static
uses static; all others use dynamic. `MAX_BODIES = 4096`.

## Lifecycle and safety rules

- **Persistent world**: keep one `PhysicsWorld` in the game. Do not construct
  one per frame. `new` / `reset` create a fresh Jolt world; `Drop` clears maps
  and drops the Jolt world.
- `sync_from_world(&World)` reconciles bodies: removes bodies whose entity is
  gone, removes bodies when a collider is removed, rebuilds bodies when
  `Collider` or `transform.scale` changed, and pushes externally edited
  positions/rotations/velocities of non-static, non-trigger bodies into Jolt.
  Static/trigger bodies also follow pose edits. This runs automatically at the
  start of `step`, but call it explicitly after spawning/respawning so raycasts
  and impulses see new bodies immediately.
- `register_entity` returns `false` (logs a warning) for no collider, Jolt
  unavailable, non-finite pose/scale, zero/near-zero scale, bad shape or
  out-of-range position. Rejected entities are cached by
  (collider, scale, position, orientation) to avoid duplicate warnings.
- `unregister_entity` removes the body and every constraint attached to it.
- `step`: negative/non-finite `fixed_dt` returns early. `dt` is clamped to
  `JoltWorld::MIN_DELTA_TIME..MAX_DELTA_TIME`. Gravity changes are applied with
  `set_gravity`. Returns new `CollisionEvent`s (not persisted contacts). Trigger
  entities are normalized to `event.a`. Writes entity position, quaternion
  orientation (`set_orientation`), Euler rotation mirror, linear velocity and
  angular velocity back into the world. Each event carries the first Jolt
  manifold point midpoint as `contact_point` (world metres, `None` when no
  point) and `impact_speed` (relative closing speed along the normal from Jolt
  body velocities before the step, m/s, `>= 0`; 0 for trigger contacts).
- `physics::despawn_entity(&mut World, &mut PhysicsWorld, EntityId) -> bool`
  (free function in `src/physics/mod.rs`) calls `World::despawn` and
  `physics.unregister_entity` together, so no stale Jolt body remains for
  raycasts or impulses in the same frame.
- Warnings: failed gravity updates and rejected steps are throttled to once per
  `REPORT_WARN_INTERVAL_SECS = 2.0` seconds. Non-complete `StepReport`s log a
  throttled warning naming `manifold_cache_full`, `body_pair_cache_full` and
  `contact_constraints_full`.
- Input guards use `oxijolt::limits`: positions `MAX_POSITION`, extents
  `MAX_SHAPE_EXTENT`, mass `MIN_MASS..MAX_MASS`, accelerations
  `MAX_ACCELERATION`, velocities `0.99 * MAX_LINEAR_VELOCITY` /
  `MAX_ANGULAR_VELOCITY`. Non-finite impulses are rejected with a warning.

## Gameplay helpers

- `apply_impulse`: center impulse without torque. Returns `false` for invalid
  impulse, unknown entity or Jolt failure.
- `apply_impulse_at_point`: applies real torque at `world_point`.
- `raycast(&ray, max_distance, ignore)`: Jolt ray cast against all bodies
  including triggers. `ignore` excludes that entity's body. `max_distance`
  clamped to `limits::MAX_POSITION`. Hits map bodies to `EntityId`; static
  triangle meshes map to their `owner` or `EntityId(0)`. Returns `RayHit {
  entity_id, distance, point, normal }`.
- `add_static_triangle_mesh`: static triangle mesh at `position`/`rotation`
  (quat must be finite, non-zero), `friction` clamped; drops tiny/degenerate
  triangles with a warning; returns `Err(String)` on invalid input/Jolt
  rejection.
- Constraints: fixed (weld), point (ball) and hinge at a world point. Hinge
  axes are normalized and must be perpendicular; optional `(min, max)` limits
  must satisfy `min <= 0 <= max`, each within `[-PI, PI]`. Removing an entity
  removes its constraints first. `ConstraintHandle` is copyable and hashable.
- Queries: `is_sleeping(id)`, `contains_entity(id)`, `body_count()`,
  `active_body_count()`, `last_step_ms`.

## Pure-math helpers (`src/physics/mod.rs`)

- `Aabb { min, max }`: `new`, `from_min_max`, `from_center_half_extents`,
  `from_points`, `center`, `half_extents`, `size`, `is_valid`,
  `contains_point`, `intersects`, `expand_point`, `union`, `translated`,
  `transformed(Mat4)`, `minimum_translation_vector(&Aabb)`.
- `Ray { origin, direction }`: `new` normalizes direction, `point_at`,
  `intersect_aabb`, `intersect_sphere`.
- `Sphere { center, radius }`: `new`, `contains_point`, `intersects_aabb`,
  `resolve_against_aabb`, `resolve_against_sphere`.
- `apply_gravity(position: &mut Vec3, velocity: &mut Vec3, gravity: f32, dt: f32)`
  does `velocity.y -= gravity * dt; position += velocity * dt`.
- Collider helpers: `WorldColliderShape` (`Box(Aabb)` / `Sphere(Sphere)`),
  `entity_world_shape(&Entity) -> Option<WorldColliderShape>`,
  `collider_world_aabb`, `collider_world_sphere`. Capsules are conservatively
  approximated as boxes here; Jolt uses true capsules.
- `CollisionEvent { a, b, is_trigger, normal, penetration, contact_point,
  impact_speed }` (`penetration` metres, `contact_point` world metres,
  `impact_speed` m/s), `RayHit { entity_id, distance, point, normal }`.
- `raycast_world(world, ray, max_distance, ignore) -> Option<RayHit>` pure-math
  raycast against entity colliders.
- `resolve_sphere_against_statics(world, center, radius) -> (Vec3, bool)` pushes
  a sphere out of solid static colliders and reports grounded.
- Legacy `step_physics(world, fixed_dt, gravity) -> Vec<CollisionEvent>` builds
  a temporary Jolt world, steps once and drops it. Use a persistent
  `PhysicsWorld` in new game code.
