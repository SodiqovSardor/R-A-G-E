# Changelog

## Milestone 1

### Monotonic entity IDs
- Added `EntityId(pub u64)` in `src/scene/entity.rs`.
- `World` now generates entity IDs from a counter. IDs stay unique and are never reused after `despawn`.
- Added `Entity.tag: String` and `Entity::with_tag`.
- Added `World::despawn(id: EntityId) -> bool`.
- Added `World::entity_by_id` and `World::entity_by_id_mut`.
- Added `World::find_by_tag(&str)`.
- Kept `World::find_by_name` and the existing spawn helpers.

### Cached multi-model loading
- Added stable built-in mesh keys: `builtin:cube`, `builtin:sphere`, `builtin:plane`.
- Added `mesh_keys: HashMap<String, usize>` on `Renderer`.
- Added `Renderer::mesh_key(id: usize) -> Option<&str>` for reverse lookup.
- Added `Renderer::load_model(&mut self, relative_path: &str) -> Result<usize, String>`.
  - Resolves paths with `asset_path`.
  - Returns the cached mesh ID when the model is already loaded.
  - Loads `.glb`/`.gltf` files and uploads meshes, materials, and textures.
  - Caches models under normalized keys such as `models/foo.glb`.
  - Logs a warning and returns `Err` for missing or broken models.
- Added `Renderer::resolve_mesh_key` to load model keys on demand.
- Added `normalize_model_key` in `src/assets/mesh.rs`.
- Auto-discovery now uses the cached loader. The demo still grounds and renders `Closed Green Book. by Viyan_Yeah_me - oj3R7trZ1T.glb`.

### Stable scene JSON asset keys
- Scene entities now serialize a `mesh_key: String` instead of an integer `mesh_id`.
- Added `EntityData` in `src/scene/entity.rs` for scene serialization.
- Added `tag` to serialized entities with `#[serde(default)]`.
- Older scene files with `mesh_id` still load through a legacy fallback.
- On load, model keys resolve through the renderer and load on demand.
- Failed mesh keys log a warning and fall back to `builtin:cube` instead of failing the scene.
- Updated `src/main.rs` so scene save and load use renderer mesh-key resolution.

### Unit tests
- Added tests for monotonic entity IDs.
- Added tests for `despawn`, `entity_by_id`, `entity_by_id_mut`, and `find_by_tag`.
- Added tests for `mesh_key` JSON round-trip and tag serialization.
- Added tests for older JSON files without `tag` and with legacy `mesh_id`.

### Verification
- `cargo build`: passed.
- `cargo test`: 26 passed, 0 failed.
- `timeout 4s ./target/debug/rage`: ran until timeout.
  - Loaded the book GLB: 2 meshes, 110 vertices, 192 indices.
  - Showed no Vulkan validation errors.
- Remaining warnings: 21 dead-code warnings for unused engine API methods.

### Constraints kept
- Wayland only. No X11 fallback.
- Kept custom `look_at_rh` and `perspective_rh_vk` in `src/renderer/camera.rs`.
- Kept per-swapchain-image `render_finished: Vec<vk::Semaphore>`.
- Kept demo asset and model auto-discovery working.
- Added no new crates to `Cargo.toml`.

## Milestone 2

### Entity physics and lifecycle fields
- Added `ColliderShape` with `Box` and `Sphere` variants.
- Added `Collider` with `shape`, `is_static`, `is_trigger`, and `use_gravity`.
- Added these fields to `Entity`: `collider`, `velocity`, `restitution`, `lifetime`.
- Added builder helpers: `with_collider`, `with_velocity`, `with_restitution`, `with_lifetime`.
- Added the new fields to `EntityData` with `#[serde(default)]` for backward compatibility.
- `World::update` now decrements lifetimes and despawns expired entities.

### Collision resolution, triggers, and raycasting
- Added world-space collider extraction helpers using entity transforms.
- Added `Aabb::minimum_translation_vector`.
- Added `Sphere::resolve_against_aabb` and `Sphere::resolve_against_sphere`.
- Added `CollisionEvent`.
- Added `step_physics` with gravity, solid collision resolution, restitution,
  dynamic-dynamic collisions, and trigger events.
- Added `RayHit` and `raycast_world` with closest-hit selection, ignore support,
  and max distance.
- Added `resolve_sphere_against_statics` for simple controller movement.

### Camera gameplay helpers
- Added `Camera::center_ray` and `Camera::screen_point_to_ray`.
- Added `Camera::look_at` and `Camera::follow_target`.
- Kept `look_at_rh` and `perspective_rh_vk` unchanged.

### DemoGame integration
- Added static box colliders to the floor and crates.
- Added trigger sphere colliders to the orbs.
- Added `fixed_update` calling `physics::step_physics` while playing.
- Added `F` to spawn a bouncing cube.
- Added `E` to raycast from the camera center and push dynamic hits.
- Kept all existing controls unchanged.

### Unit tests
- Added tests for MTV, sphere vs AABB, and sphere vs sphere resolution.
- Added raycast tests for closest hit, ignore, and max distance.
- Added physics tests for gravity landing, bouncing, triggers, and static
  sphere resolution.
- Added a test for lifetime despawn in `World::update`.
- Extended the old-JSON test for missing physics fields.
- Added camera ray tests for center pixel and Vulkan Y flip.

### Verification
- `cargo build`: passed.
- `cargo test`: 36 passed, 0 failed.
- `timeout 4s ./target/debug/rage`: ran until timeout.
  - Loaded the book GLB: 2 meshes, 110 vertices, 192 indices.
  - Showed no Vulkan validation errors.
- Remaining warnings: 21 dead-code warnings for unused engine API methods.

### Constraints kept
- Wayland only. No X11 fallback.
- Kept custom `look_at_rh` and `perspective_rh_vk` in `src/renderer/camera.rs`.
- Kept per-swapchain-image `render_finished: Vec<vk::Semaphore>`.
- Kept book GLB auto-discovery and grounding working.
- Kept old scene JSON files readable.
- Added no new crates to `Cargo.toml`.
