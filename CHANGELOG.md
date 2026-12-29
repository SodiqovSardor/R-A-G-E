# Changelog

## 2026-12-29 — Phase D: glTF skeletal animation, CPU poses, GPU skinning

### Added
- `src/assets/animation.rs`: `Skeleton` (`Joint`, parent/child tree, rest poses,
  `local_to_global`, `skin_palette`), `JointPose`, `Vec3Track` / `QuatTrack`
  with `Step`, `Linear` and `CubicSpline` (glTF `[in_tangent, value,
  out_tangent]` triplets, tangent terms scaled by segment duration `td`),
  `AnimationClip`, and `Animator` (`play`, `crossfade`, `set_speed`,
  `set_paused`, `update` with dt guards, `joint_matrices`,
  `joint_world_positions`, `bone_world_matrix`). Shortest-path `Quat::slerp`
  crossfades; empty clips, single keys, non-unit quaternions and missing
  inverse binds are guarded.
- `procedural_rig()`: pure-CPU 3-bone waving/bobbing figure (torso + arm +
  forearm, 72 vertices, 2 s looping clip) used by the demo `F6` toggle and
  tests; `compute_skin_radius` for conservative skinned culling.
- glTF loader (`src/assets/mesh.rs`): parses node parent/child tree, `skins`
  (`joints`, `inverseBindMatrices`, default identity), `animations`
  (`Translation`/`Rotation`/`Scale`), and `JOINTS_0`/`WEIGHTS_0` (`u8`/`u16`
  joints, normalized `u8`/`u16`/`f32` weights re-normalized with zero-sum
  joint-0 fallback). `MAX_JOINTS_PER_SKIN = 128` cap warns and truncates;
  invalid joint/buffer indices are clamped safely. Static meshes keep the
  existing path unchanged.
- Skinned GPU path: 76-byte `SkinnedVertex` (base fields + `u32x4` joints +
  `f32x4` weights) in device-local buffers, per-frame host-visible joint
  palette SSBO (`MAX_FRAMES_IN_FLIGHT = 2`), `MAX_SKIN_SLOTS = 32` user slots +
  1 identity slot, dynamic descriptor set 0 binding `3`
  (`STORAGE_BUFFER_DYNAMIC`, vertex stage) with per-slot slices aligned to
  `min_storage_buffer_offset_alignment`.
- Skinned shaders `standard_skinned.vert` (linear blend skinning, guarded
  inverse-transpose normals, `flat` `surface_override`/`emissive_override`
  matching `standard.frag`) and `shadow_skinned.vert` (depth-only animated
  shadows), with `standard_skinned_pipeline`, `shadow_skinned` and
  `shadow_skinned_double_sided` pipelines. Static `standard.vert`/`shadow.vert`
  have no skinning branch.
- Renderer API: `register_skinned_mesh(&SkinnedMeshData, skin_radius)`,
  `update_skin_palette(slot, &[Mat4])`, `mesh_rig(mesh_id)` returning
  `SkinnedRigData { skeleton, clips, skin_radius }`. Skinned meshes batch by
  `(skinned, pipeline, material, mesh, slot)` in shadow and HDR passes; culling
  uses conservative skeleton-reach spheres.
- `Entity.skin_slot: Option<usize>` / builder `with_skin_slot`, serialized
  with `#[serde(default)]` (old scene JSON still loads with `None`).
- `DebugDraw::draw_skeleton(animator, model, color)`: parent->child bone lines
  plus tiny joint axis crosses.
- Demo `F6`: toggles the procedural skinned figure beside the book pedestal
  (off by default; default view unchanged). `F3` DebugDraw also shows the
  animated skeleton. Sound/key hints updated.

### Changed
- `docs/scene-and-assets.md`, `docs/rendering-and-audio.md`,
  `docs/shaders-and-ports.md`, `docs/README.md`, `README.md` updated for
  skeletal data, renderer API, descriptor/SSBO layout, GPU sizes and keys.
  Removed the old "no skeletal animation" limitation; documented the 128-joint
  and 4-weight-per-vertex limits instead.
- Inspected dependency: `gltf` 1.4.1 in `Cargo.lock` with default features
  (`import`, `utils`, `names`) enabled; no new crates added.

### Verification
- `./build_shaders.sh`: all shaders including `standard_skinned.vert` and
  `shadow_skinned.vert` compile under `glslc --target-env=vulkan1.1`.
- `cargo build`: 0 warnings.
- `cargo test`: 122 passed, 0 failed (113 previous + 9 new tests).
- Debug smokes (`--game demo`, `monolith`, `template`, `orb-rush`): 4 s each,
  exit 124, zero Vulkan validation errors, book GLB loaded in all runs.
- Forced-skinned `--game demo` smoke (temporary default toggle ON, reverted):
  4 s, exit 124, zero validation errors, skinned PBR + shadow pipelines
  exercised with the procedural rig.
- `./package.sh`: exit 0, 0 build warnings,
  `dist/rage-linux-wayland/THIRD_PARTY_LICENSES.txt` present and both new
  `.spv` shaders staged; packaged `--game demo` smoke from `/tmp` ran 4 s
  (exit 124) with zero validation errors; `dist/` removed.
- Not checked interactively: on-screen look of the skinned figure, its moving
  shadows/reflections, skeleton wireframe appearance, and HUD key-hint layout.

## 2026-12-28 — Engine follow-up: review sharp edges from Prototype 1

### Added
- Per-entity PBR overrides: `MaterialOverride { metallic, roughness, emissive }`
  on `Entity` / `EntityData` (`#[serde(default)]`, builder
  `with_material_override`). Passed through `InstanceData` (112 bytes,
  `surface_override` + `emissive_override`) to `standard.vert/frag` with `flat`
  overrides; un-overridden entities keep the mesh material and draw batching.
- `renderer::MAX_POINT_LIGHTS = 8`, used by `SceneUbo`, light upload and MONOLITH.
- `CollisionEvent::contact_point: Option<Vec3>` (world metres) and
  `impact_speed: f32` (relative closing speed along the normal from pre-step
  Jolt velocities, m/s; 0 for triggers).
- `World::update` now returns expired `EntityId`s, plus
  `physics::despawn_entity(&mut World, &mut PhysicsWorld, EntityId)` for one-call
  despawn + Jolt unregister.
- `Input::consume_key_pressed`, `Game::on_escape(&mut self, &mut EngineContext)
  -> bool` (defaults to `handles_escape()`), and
  `EngineContext::set_cursor_captured(bool)` to keep window and input capture in
  sync.
- `Camera::roll` and `Camera::offset: CameraOffset` (`pitch`, `yaw`, `roll`,
  `fov`, `position`) applied in view/projection/rays without changing base
  fields.
- `core::asset_exists`, `Audio::preload_sfx_optional` (silent `false` on missing
  optional files), and `Hud::panel`, `Hud::text_centered`,
  `Hud::text_shadow_centered`.

### Changed
- `src/games/monolith.rs` migrated to the new APIs: metallic/roughness pillars,
  HDR emissive cores, optional SFX preload (no missing-wav spam), contact-point
  impact audio with `impact_speed`, `despawn_entity`, additive camera recoil,
  `Hud::panel`/`text_centered`, synchronized cursor capture, and Escape pause
  during play with Escape exit on Menu/Victory/GameOver.
- `docs/prototype-1-friction.md` marks fixed items resolved and lists remaining
  design limits; `docs/` pages updated for the new APIs and GPU layout.
- `template`, `demo` and `orb-rush` behavior is unchanged; old scene JSON loads
  with `material_override = None`.

### Verification
- `./build_shaders.sh`: all shaders compile under `glslc --target-env=vulkan1.1`.
- `cargo build`: 0 warnings.
- `cargo test`: 113 passed, 0 failed (101 previous + 12 new tests).
- Debug smokes (`--game monolith`, `template`, `demo`, `orb-rush`): 4 seconds,
  exit 124, zero Vulkan validation lines, zero `monolith_*.wav` warnings, book
  GLB loaded in all runs.
- `./package.sh`: exit 0, 0 build warnings, `THIRD_PARTY_LICENSES.txt` present;
  packaged `--game monolith` ran 4 seconds from `/tmp` with exit 124, zero
  validation lines and zero wav warnings; `dist/` removed.
- Not checked interactively: live play feel, HUD layout on screen, real audio
  playback, and per-material appearance on screen.

## 2026-12-28 — Prototype 1: MONOLITH (`--game monolith`)

### Added
- `src/games/monolith.rs`: three-stage first-person physics-knockdown game
  (ARCH / GATE / CITADEL) with menu, playing, stage clear, pause, victory and
  game-over states. Owns a `World`, a persistent `PhysicsWorld` and the camera.
  - Left click fires a CCD sphere projectile; `E` raycasts with Jolt and
    applies a point impulse at the hit. Both cost one shot.
  - Cores shatter by falling below the pedestal or by speed threshold, award
    combo-multiplied score, emit a particle burst and show a toast.
  - Stage 2 uses `create_hinge_constraint` for a swinging pendulum barrier;
    all stage loads rebuild world, lights, bodies and the constraint cleanly.
  - `WASD` ring movement + `Space` jump, mouse look, `Escape` pause with pointer
    release, focus-loss pause, `R` stage/run restart, `F2` preset cycle,
    `F3` DebugDraw toggle (off by default), `V` mute, shot recoil, minimal HUD.
  - Silent-when-missing spatial audio hooks for `monolith_fire.wav`,
    `monolith_pulse.wav`, `monolith_impact.wav`, `monolith_shatter.wav` and
    `monolith_clear.wav` via `preload_sfx`, `play_sfx_at` and
    `play_sfx_varied`.
  - 7 pure-CPU tests for stage spawns, constraint registration, reset cleanup,
    shatter/combo scoring, stage-to-victory flow, out-of-ammo game over,
    score rollback on restart and pause/focus-loss behavior.
- `docs/prototype-1-friction.md`: honest log of API friction from building on
  the frozen engine (no engine changes were needed).
- `GameChoice::Monolith` and `--game monolith` parsing in `src/games/mod.rs`
  and `src/main.rs`; parsing test extended.
- README mentions MONOLITH and its controls; docs index links the friction log.

### Verification
- `cargo build`: 0 warnings.
- `cargo test`: 101 passed, 0 failed (94 previous + 7 monolith tests).
- Debug smokes (`--game monolith`, `template`, `demo`, `orb-rush`): 4 seconds,
  exit 124, zero Vulkan validation errors; book GLB loads in demo/orb-rush.
- `./package.sh`: passed; `dist/rage-linux-wayland/THIRD_PARTY_LICENSES.txt`
  present; packaged `--game monolith` ran 4 seconds from `/tmp` with zero
  validation errors; `dist/` removed.
- Not checked interactively: live play feel, shatter/collision tuning across
  all stages, HUD layout on screen, and real audio playback (asset files are
  still absent).

## 2026-12-28 — Engine docs, AGENTS.md and starter template

### Added
- `docs/` API reference (6 pages, read from live source): `README.md` (tree,
  frame pipeline, commands), `game-api.md`, `scene-and-assets.md`, `physics.md`,
  `rendering-and-audio.md`, `shaders-and-ports.md`.
- Root `AGENTS.md` with engine invariants and verification commands for AI
  coding agents.
- `src/games/template.rs` (`--game template`): minimal starter with a persistent
  `PhysicsWorld`, static floor, dynamic cube, sun + point light, `WASD` +
  `Space`/`Shift` movement, mouse look, `Escape` pause toggle that releases the
  pointer, focus-loss pause, clean `R` reset, `V` mute, minimal HUD and tests.
- `Game::handles_escape(&self) -> bool` (default `false`) so the runner's Escape
  handling stays unchanged for `demo`/`orb-rush` while the template handles
  Escape as pause. `GameChoice::Template` and `--game template` parsing added.
- README pointer to `docs/`, `AGENTS.md` and `--game template`; corrected the
  stale shader/GPU size and scene JSON notes.

### Verification
- `cargo build`: 0 warnings.
- `cargo test`: 94 passed, 0 failed (91 previous + 3 template tests; parsing
  test extended).
- `--game template`, `--game demo`, `--game orb-rush` debug smokes: 4 seconds,
  book GLB loads in demo/orb-rush, zero Vulkan validation errors.
- `./package.sh`: passed; `dist/rage-linux-wayland/THIRD_PARTY_LICENSES.txt`
  present; packaged `--game template` ran from `/tmp`; `dist/` removed.

## 2026-12-28 — Phase C polish (SSE4.2 build, visuals, audio, debug draw)

### Build and licensing
- Added `.cargo/config.toml` with `JOLTC_PREBUILT = "off"` and the relative
  `cmake/jolt-no-avx.cmake` toolchain file (no `force = true`). Plain
  `cargo build` and `cargo test` now build Jolt from source and avoid AVX
  `SIGILL` on SSE4.2-only CPUs. AVX machines can override from the shell.
- `package.sh` checks for `cmake` early with an install hint and copies
  `THIRD_PARTY_LICENSES.txt` into `dist/rage-linux-wayland/`.
- Added `THIRD_PARTY_LICENSES.txt` from `Cargo.lock` and installed crate
  metadata and license files. It covers all locked crates plus oxijolt,
  Jolt Physics/joltc (MIT) and Symphonia (MPL-2.0 source-availability note).
- Audited compiler warnings: removed dead private fields (`DrawItem::distance_sq`,
  `ShadowTarget::is_dummy`, unused `RenderPreset::ALL`), added narrow commented
  `#[allow(dead_code)]` attributes on reserved public engine APIs, and reached
  0 warnings from 34 in the baseline build.

### Rendering
- Shared the procedural sky gradient and sun lobe between `sky.frag` and
  `standard.frag`; added analytic sky-IBL specular reflections with
  roughness-squared blur, `F_schlick_roughness`, occlusion, roughness >= 0.045,
  `dot(N, V)` guards, correct `kD = (1-F) * (1-metallic)` and no IBL on unlit
  materials. No new bindings or textures.
- Replaced grid shadow PCF with a rotated 9-tap Poisson disk using
  interleaved gradient noise, radius 1.5 texels, UV bounds checks and edge fade.
- Added inline post-ACES FXAA to `post.frag`: tone-mapped neighbor samples,
  perceptual luma, uniform push-constant branch and no double gamma.
  `PostPushConstants` is now 32 bytes (<=128, 16-byte aligned).
- Added `RenderPreset` (`Low`, `Balanced`, `Ultra`) on `RenderConfig` for shadow
  resolution, bloom mips, particle capacity, depth collision and FXAA. Runtime
  preset changes adjust active particle capacity and depth collision without
  reallocating storage. Added `EnvironmentSettings::fxaa_enabled` with
  `#[serde(default)]` (default true; old scene JSON loads unchanged).

### Audio
- Added pure-CPU `Audio::spatial_params` with clamped inverse-distance rolloff,
  equal-power `pan` in `-1..=1`, smooth far fade and zero-distance guard.
- Added `play_sfx_at` using rodio 0.23's `ChannelVolume` stereo pan mixer with
  computed gain (avoiding double distance attenuation from `Spatial`) and
  `play_sfx_varied` with per-key cooldowns and deterministic pitch variation.
- Wired silent-when-missing hooks into Demo punch/spawn and Orb Rush
  pickup/zap without changing existing audio methods.

### DebugDraw and demo controls
- Added `src/renderer/debug_draw.rs` and `shaders/debug_line.vert/frag`:
  single-draw `LINE_LIST` overlay in the swapchain pass before the HUD, depth
  test off, `line_width = 1.0`, double-buffered mapped vertex buffers, cap
  16,384 lines/32,768 vertices, overflow guard, and zero draw/upload when empty.
  Helpers: `clear`, `line`, `wire_box` (rotation-aware), `wire_sphere`,
  `wire_capsule`, `wire_ray`, `draw_physics_world` with green sleeping dynamic,
  orange active dynamic, cyan trigger and grey static colliders.
- Demo `F2` cycles `RenderPreset`, `F3` toggles physics DebugDraw (and shows the
  last `E` raycast hit line/normal for ~1 second), `F4` toggles FXAA. HUD shows
  preset/FXAA/debug state and updated key hints.
- Added tests for `spatial_params`, cooldowns, preset settings, DebugDraw
  geometry/overflow, GPU struct sizes and old scene JSON without `fxaa_enabled`.

### Verification
- `./build_shaders.sh`: passed for all shaders, including debug line shaders.
- Plain `cargo build`: passed with 0 warnings.
- `cargo test`: 91 passed, 0 failed.
- Debug smokes for `--game demo` and `--game orb-rush`: ran 4 seconds each,
  loaded the book GLB, zero Vulkan validation errors.
- `./package.sh`: passed; `dist/rage-linux-wayland/THIRD_PARTY_LICENSES.txt`
  present. Both packaged games ran 4 seconds from `/tmp`, loaded the book GLB,
  and printed no Vulkan validation errors. `dist/` was removed afterward.
- Not checked interactively: visual appearance of IBL/FXAA/PCF, F2/F3/F4 key
  presses, debug line overlay on screen, and audio playback with real files
  and an audio device (the audio asset files are absent in this workspace).

## 2026-12-28 — Jolt rigid-body physics

### Added
- Real 3D rigid-body physics with `oxijolt` 2.0.1 (`jolt-5.7.0`): boxes, spheres, capsules and static triangle meshes.
- Real torque, inertia, friction, restitution, damping and CCD (`use_ccd`).
- `PhysicsWorld` wrapper (`src/physics/jolt.rs`) with entity/body mapping, static/dynamic/trigger layers, sensors, throttled step warnings, safe input guards, `reset` and clean `Drop`.
- Jolt raycasts, `apply_impulse`, `apply_impulse_at_point`, and fixed/point/hinge constraints.
- Optional unit-quaternion orientation on `Transform`; old scene JSON still loads.
- Rotated world-space AABB culling for tumbling bodies.
- Demo `O` key: spawns a 3-layer pyramid of 14 physics cubes.
- Demo HUD physics line: step time, body count and active body count.

### Changed
- `DemoGame` and `OrbRushGame` own persistent `PhysicsWorld` instances. `R` and `F9` rebuild them cleanly.
- Demo `F` spawns a tumbling CCD cube. Demo `E` punches at the exact Jolt raycast hit point.
- Legacy `step_physics` is now a compatibility shim over a temporary Jolt world; pure-math helpers stay available.

### Fixed
- Tumbling and rotated entities are no longer falsely culled by frustum culling.
- Trigger overlaps report events without pushing bodies.
- Despawned and lifetime-expired entities no longer collide or block raycasts.

### Build notes
- Jolt and `joltc` link statically into `rage`; no extra `.so` is needed.
- The prebuilt x86_64 Jolt archive uses AVX. On CPUs without AVX (this machine has SSE4.2 only), build from source with:

```sh
JOLTC_PREBUILT=off CMAKE_TOOLCHAIN_FILE="$PWD/cmake/jolt-no-avx.cmake" cargo build --release
```

- A plain `cargo build` can switch back to the AVX prebuilt archive on this CPU and crash with `SIGILL`. Use the command above or run the release binary built with it.
- Tests: 82 passed. Packaged smokes for `demo` and `orb-rush` passed with zero Vulkan validation errors.
- Not checked: interactive key presses and the new HUD row in a live window.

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

## Milestone 3

### HUD and bitmap text
- Added `src/renderer/hud.rs` with a procedural 8x8 ASCII bitmap font atlas
  for printable ASCII 32..=126 and one solid white cell.
- Added `shaders/hud.vert` and `shaders/hud.frag`.
- Added a batched HUD draw list: `clear`, `rect`, `rect_outline`, `bar`,
  `crosshair`, `text`, `text_shadow`, and `measure_text`.
- Added a host-visible HUD vertex buffer with a 4096-quad cap and a safe
  overflow guard.
- Added `GpuBuffer::new_mapped` for host-visible mapped buffers with a chosen
  usage flag. `GpuBuffer::new_uniform` now uses it.
- Added `GpuTexture::from_data_nearest` for nearest filtering and clamped
  coordinates. The HUD font atlas uses this sampler.
- Added a HUD graphics pipeline sharing the main render pass, with depth test
  and write disabled, no culling, alpha blending, dynamic viewport/scissor,
  and a dedicated font descriptor set layout.
- Rendered the HUD batch after the 3D draws inside the same render pass.
- Added `Renderer::window_size`, `Renderer::hud`, and `Renderer::hud_mut`.
- Loaded HUD shaders through the portable `shader_path` lookup.
- Destroyed HUD shaders, pipeline, layout, descriptor set layout, font
  texture, and vertex buffer in `Renderer::drop`.
- Added HUD unit tests for quad generation, bar clamping, text handling,
  measurement, atlas size and white cell, and overflow guard.

### Audio caching, volume, and mute
- Added an in-memory raw sound-effect byte cache using `Arc<[u8]>`.
- Sound effects now decode from memory on repeated plays.
- Added `preload_sfx`, `master_volume`, `toggle_mute`, and `is_muted`.
- Volume setters clamp values to `0.0..=2.0`.
- Mute silences active music immediately and blocks new sound effects.
- Added audio tests for volume clamping, mute, and preload caching.

### Portable paths and packaging
- Added `resolve_asset_path` and `asset_path` to check the working directory,
  then the executable directory, then the project manifest directory.
  Absolute paths stay unchanged.
- Added `shader_path` with the same lookup order for `shaders/*.spv`.
- Updated pipeline shader loading to use `shader_path`.
- Updated model auto-discovery to use `asset_path("models")`.
- Updated `normalize_model_key` to strip a `/assets/` path segment from
  packaged model paths.
- Added `package.sh` to compile shaders, build release, and stage the binary,
  shaders, and assets in `dist/rage-linux-wayland/`.
- Added `dist/` to `.gitignore`.
- Added asset path fallback tests for working directory, executable directory,
  manifest directory, and absolute paths.

### DemoGame integration
- Added `V` to toggle master audio mute.
- Preloaded the demo sound effect at startup.
- Added a HUD with the badge, FPS, entity count, phase, last raycast hit,
  crosshair, key hints, and a pause banner.
- Added a last-raycast-hit label that updates after each `E` raycast.
- Kept all existing controls working.

### Verification
- `./build_shaders.sh`: passed.
- `cargo build`: passed.
- `cargo test`: 46 passed, 0 failed.
- `timeout 4s ./target/debug/rage`: ran until timeout with zero Vulkan
  validation errors and loaded the book GLB.
- `./package.sh`: built and staged the release folder.
- Packaged smoke test from `/tmp`: run and checked with zero Vulkan validation
  errors and loaded the book GLB.
- Removed `dist/` after the smoke test to keep the repo clean.

### Constraints kept
- Wayland only. No X11 fallback.
- Kept custom `look_at_rh` and `perspective_rh_vk`.
- Kept per-swapchain-image `render_finished: Vec<vk::Semaphore>`.
- Kept book GLB auto-discovery and grounding.
- Kept old scene JSON readable.
- Added no new crates to `Cargo.toml`.

## Milestone 4

### Runner and game separation
- Moved `DemoGame` unchanged into `src/games/demo.rs`.
- Added `src/games/mod.rs` with `demo`, `orb_rush`, a `GameChoice` enum, and
  `--game` argument parsing. The default game is `orb-rush`; `--game demo`
  selects `DemoGame`.
- Kept `src/main.rs` as a minimal Wayland `ApplicationHandler` runner that
  selects the game and runs it through `run_game`.
- Kept the custom `look_at_rh` and `perspective_rh_vk` functions unchanged.
- Kept the per-swapchain-image `render_finished: Vec<vk::Semaphore>`.

### Orb Rush game
- Added `src/games/orb_rush.rs` with a 60-second first-person arena game.
- Added `Menu`, `Playing`, `Paused`, `Victory` and `GameOver` phases.
  - `Menu`: slow orbiting camera and a HUD title card.
  - `Playing`: `WASD` movement, mouse look, `Space` jump, gravity and sphere
    resolution through `resolve_sphere_against_statics`.
  - `Paused`: releases pointer capture and shows a pause banner.
  - `Victory`: reached after collecting 10 orbs.
  - `GameOver`: reached when the 60-second timer ends.
- Added glowing orb entities with trigger sphere colliders and attached point
  lights. Orbs respawn at free spawn points after pickup.
- Added patrolling hazard cubes with dynamic box colliders. `Left Click` or `E`
  raycasts from the camera and zaps hazards for score and bonus time.
- Added a landmark pedestal with the book GLB loaded through
  `Renderer::load_model_meshes` and placed with `model_local_bounds`.
- Added a HUD with score, orb count, zap count, countdown `Hud::bar`,
  crosshair, mute indicator, event text, pause banner, and end screens with
  final score and time left.
- Added `V` mute, optional `pickup.wav` and `hit.wav` hooks, and optional
  music. Missing audio files stay silent.
- `R` or `Enter` resets the world, entities, lights, timer, player and score.
  Focus loss pauses a running game and releases pointer capture.
- Rebuilding the world replaces the old world, so reset does not leak
  entities. Lights are rebuilt from the static lights plus current orbs.
- Added pure-CPU tests for default arena state, reset counts, phase
  transitions, orb pickup and respawn, and hazard zap scoring and bonus time.

### Engine helper changes
- Added `Timer::add_time(seconds)` to extend the timer duration for bonus time.
  Added a unit test.
- Added `Renderer::load_model_meshes(relative_path)` to load a model and return
  every mesh id in it.
- Added `Renderer::model_local_bounds(relative_path)` to return the local
  bounds of a loaded model.

### Verification
- `cargo build`: passed with 19 dead-code warnings.
- `cargo test`: 54 passed, 0 failed.
- `timeout 4s ./target/debug/rage --game demo`: ran until timeout with zero
  Vulkan validation errors and loaded the book GLB.
- `timeout 4s ./target/debug/rage --game orb-rush`: ran until timeout with zero
  Vulkan validation errors and loaded the book GLB.
- `./package.sh`: built and staged `dist/rage-linux-wayland/`.
- Packaged smoke tests from `/tmp` for `--game orb-rush` and `--game demo`: ran
  until timeout with zero Vulkan validation errors and loaded the book GLB from
  the packaged assets folder.
- Removed `dist/` after the smoke tests.

### Constraints kept
- Wayland only. No X11 fallback.
- Kept custom `look_at_rh` and `perspective_rh_vk`.
- Kept per-swapchain-image `render_finished: Vec<vk::Semaphore>`.
- Kept `DemoGame` and the book GLB working.
- Kept old scene JSON readable.
- Added no new crates to `Cargo.toml`.

## Overdrive Phase A

### Low-overhead core
- Added two frames in flight with per-frame fences, command buffers, instance
  buffers, scene UBOs, particle slots and per-parity offscreen targets.
- Added pipeline cache load/save keyed by vendor, device and pipeline cache
  UUID, with atomic temp-and-rename writes and a 40-byte header.
- Meshes now upload to device-local memory through a reusable staging buffer.
- Added frustum culling with padded AABBs for off-screen shadow casters.
- Opaque draws sort by pipeline, material and mesh; draws batch into instanced
  draws through a per-frame instance SSBO.
- Added optional device features only when supported: sampler anisotropy, fill
  mode non-solid, depth clamp and draw indirect first instance.
- Depth fallback order is `D32_SFLOAT`, `D24_UNORM_S8_UINT`, `D16_UNORM`.
- Swapchain uses image count clamping, composite alpha selection, MAILBOX with
  FIFO fallback, and prefers a queue family that supports graphics and compute.

### PBR, shadows and post
- Standard shader now uses Cook-Torrance PBR with metallic/roughness, normal,
  emissive and occlusion maps and fallback 1x1 textures.
- Added directional PCF shadow map (2048/4096/off) with texel snapping and
  `sampler2D` + 3x3 manual comparison with UV edge fade.
- Added procedural sky pass, `R16G16B16A16_SFLOAT` HDR target with linear
  filter check, 0..5 mip bloom chain and ACES tone-mapped composite.
- HUD renders after tone mapping in the swapchain pass.
- Added `RenderConfig` and serialized environment settings for shadow
  resolution, bloom mip count and exposure.

### Compute particles and telemetry
- Added compute particle system with double-buffered SSBOs, ring spawn buffer,
  atomic compaction, indirect draw command buffer and explicit barriers.
- Added optional GPU depth collision and clean fallback when compute or
  required limits are unavailable.
- Added `emit_particle_burst`, `set_particle_emitter` and `active_capacity`.
- Added `Telemetry` read from the previous completed frame: draw calls, culled
  entities, triangles, particle capacity/alive, shadow resolution, bloom mips
  and exposure.
- Added demo controls: `B` bloom, `L` shadow resolution, `[`/`]` exposure, `K`
  spark burst, `I` 5120-instance shadowed cube stress field.
- Demo HUD shows FPS, frame time, draw calls, triangles, culled count, shadow
  resolution, bloom mips, exposure, particle counts and stress field state.

### Seams and portability
- Added `read_asset_bytes`, `read_shader_bytes` and `cache_path` in
  `src/core/mod.rs`.
- Added `destroy_surface_dependent` / `recreate_surface_dependent` helpers.
- Shaders target Vulkan 1.1 with `#version 450`, sets 0..=3, <=128-byte push
  constants and no storage usage on render targets.
- `build_shaders.sh` compiles `.vert`, `.frag` and `.comp` with
  `glslc --target-env=vulkan1.1`.

### Tests and verification
- `./build_shaders.sh`: passed.
- `cargo build`: passed with 30 warnings (mostly unused engine API items).
- `cargo test`: 71 passed, 0 failed.
- `timeout 4s ./target/debug/rage`: ran until timeout with zero Vulkan
  validation errors and loaded the book GLB; also tested with the stress field
  and spark bursts active (forced temporarily, then reverted).
- `timeout 4s ./target/debug/rage --game orb-rush`: ran until timeout with zero
  Vulkan validation errors and loaded the book GLB.
- `./package.sh`: passed and staged `dist/rage-linux-wayland/`.
- Packaged smoke tests from `/tmp` for `--game demo` and `--game orb-rush`:
  ran until timeout with zero Vulkan validation errors and loaded the book GLB
  from the packaged assets folder. Removed `dist/` after the smoke tests.
- Runtime formats on this machine: swapchain `B8G8R8A8_SRGB`, depth
  `D32_SFLOAT`, HDR `R16G16B16A16_SFLOAT`, linear bloom filter supported.
- GPU struct sizes: SceneUbo 592, ParticleUniform 256, Particle 64,
  PushConstants 64, InstanceData 80, PostPushConstants 16,
  ShadowPushConstants 64, HudPushConstants 8, HudVertex 32,
  PointLightUniform 32.
- Optional features used only when supported: sampler anisotropy, fill mode
  non-solid, depth clamp, draw indirect first instance. Pipeline cache is keyed
  by vendor, device and pipeline cache UUID.
- Fixed from smoke testing: particle buffers now request `TRANSFER_DST`, and
  the descriptor pool now sets `FREE_DESCRIPTOR_SET` so bloom sets can be freed.
- Not checked: the demo HUD layout and new key bindings were not inspected in
  a live window.

### Constraints kept
- Wayland only. No X11 fallback.
- Kept custom `look_at_rh` and `perspective_rh_vk`.
- Kept per-swapchain-image `render_finished: Vec<vk::Semaphore>`.
- Kept `DemoGame`, Orb Rush and the book GLB working.
- Kept old scene JSON readable.
- Added no new crates to `Cargo.toml`.


## Jolt Physics Integration

### Quaternion orientation and rotated culling
- Added optional `Transform.orientation: Option<Quat>` with `#[serde(default)]`.
  `position`, Euler `rotation` and `scale` keep the same JSON shape.
- `Transform::rotation_quat` uses the normalized quaternion when it is finite
  and non-zero, otherwise it falls back to Euler `rotation`.
- `model_matrix()` follows the same rule. `set_orientation` stores a unit
  quaternion and syncs the Euler field.
- Added `Transform::transform_bounds`, which transforms all eight local AABB
  corners. Renderer frustum culling and shadow-caster padding use it, so
  tumbling boxes are not falsely culled.
- Added `Entity.angular_velocity` and `EntityData.angular_velocity` with
  `#[serde(default)]`; `World::from_scene_data_with` restores it.

### Collider shapes and material fields
- Added `ColliderShape::Capsule { half_height, radius, offset }`.
- Added `Collider` fields `mass`, `friction`, `restitution`,
  `linear_damping`, `angular_damping` and `use_ccd`, all with serde defaults
  (1.0, 0.5, 0.0, 0.05, 0.05, false) so old scene JSON still loads.
- `Collider::default()` provides a dynamic unit cube collider.
- Added `Entity::with_angular_velocity`.

### PhysicsWorld (`src/physics/jolt.rs`)
- Added `oxijolt` 2.0.1 (`jolt-5.7.0`), default `prebuilt` feature kept in
  `Cargo.toml`.
- Added a `PhysicsWorld` wrapper with `EntityId <-> BodyId` maps and
  `Static`, `Dynamic` and `Trigger` object layers.
- Body shapes map to Jolt box, sphere and capsule primitives; scaled collider
  offsets and quaternions are applied to the body center.
- Added a static triangle-mesh builder `add_static_triangle_mesh`.
- Added persistent-body API: `register_entity`, `unregister_entity`,
  `sync_from_world`, `step`, `reset`, clean `Drop`, `contains_entity`,
  `is_sleeping`, `body_count`, `active_body_count` and `last_step_ms`.
- `step` writes positions, quaternion orientation, linear velocity and
  angular velocity back to entities; static bodies are not overwritten.
- Contact events map Jolt `ContactEvent::Added` to `CollisionEvent`. Sensors
  report `is_trigger: true` and cause zero push-out. Events use per-world
  event settings, so parallel tests do not share listener state.
- `StepReport` drops log a throttled warning.
- Input guards reject non-finite data, zero-scale shapes, zero-length
  quaternions, non-positive dimensions and poses outside `oxijolt::limits`
  with a warning instead of panicking; rejected entities are retried only
  when their transform or collider changes.
- Added `apply_impulse`, `apply_impulse_at_point`, Jolt `raycast` with ignore
  support, and fixed, point and hinge constraint helpers with removal/count.
- `step_physics` is now a compatibility shim that creates a temporary
  `PhysicsWorld`; pure-math helpers (`Aabb`, `Ray`, `Sphere`,
  `raycast_world`, `resolve_sphere_against_statics`, `collider_world_*`,
  `apply_gravity`) remain available.
- Added capsule support to `entity_world_shape` for the pure-math fallback.

### DemoGame and Orb Rush
- `DemoGame` owns a persistent `PhysicsWorld`; `init`, `R` and `F9` reset and
  resync it, and expired lifetime entities are removed by the next sync/step.
- `F` spawns a tumbling cube with initial angular velocity, restitution and
  `use_ccd: true`.
- `E` uses Jolt raycasts and `apply_impulse_at_point` at the exact hit point
  for real corner torque.
- Added `O`: spawns a 3-layer pyramid of 14 physics cubes (9 + 4 + 1) in the
  free center area. Pressing `O` replaces the previous pyramid so bodies do
  not spawn inside each other.
- HUD adds a physics line: `PHYS <ms>  BODIES <n>  ACTIVE <n>`. Phase, hit
  and mute rows moved down to make room; bottom key hints include `O` and
  `E punch`.
- Kept all existing demo controls, HUD telemetry, audio/scene keys, book GLB
  loading and Phase A effects.
- `OrbRushGame` now owns a persistent `PhysicsWorld` that resets in
  `reset_state`. Hazard cubes use angular velocity instead of Euler-only spin.

### Tests
- Added Jolt tests for off-center drop rotation, settling/sleeping stacked
  boxes, off-center vs center point impulses, sensor overlap with zero
  push-out, rotated raycast accuracy, despawn removal (raycast and floor
  collision), capsule resting, static triangle-mesh creation and fixed/point/
  hinge constraints.
- Added a frustum test where a rotated AABB crosses the near plane while the
  unrotated AABB is culled.
- Extended the old scene JSON test with an old-style collider and checks for
  default mass/friction/restitution/damping/CCD, `orientation: None` and zero
  `angular_velocity`.
- Updated the legacy one-step bounce test tolerance to Jolt's penetration
  slop; the trigger event order keeps the trigger as `a`.

### Build, linking and environment
- Exact version: `oxijolt 2.0.1+jolt-5.7.0` (`oxijolt-sys` same version,
  `joltc` commit `1be4b9dcb566d61c450ca557029f0b3be705952a`, Jolt commit
  `78f09c1ca2748e8c2b6eb1d94396e93d6a89f08d`).
- The x86_64 Linux prebuilt archive from `oxijolt-sys` uses AVX instructions.
  On this machine's CPU (SSE4.2 only, no AVX) it crashed with `SIGILL` at
  startup (`vxorps` in Jolt's static initializer), and CMake was not installed.
- Built Jolt from source with CMake 3.31.6 (local `/tmp` install) and
  `JOLTC_PREBUILT=off CMAKE_TOOLCHAIN_FILE=$PWD/cmake/jolt-no-avx.cmake`.
  Added `cmake/jolt-no-avx.cmake`, which disables AVX/AVX2/AVX512/FMADD/
  F16C/LZCNT/TZCNT and keeps SSE4.1/SSE4.2. `Cargo.toml` still uses the
  default `prebuilt` feature; the toolchain file is only needed on CPUs
  without AVX or when forcing a native build.
- `ldd dist/rage-linux-wayland/rage`: `libstdc++.so.6`, `libasound.so.2`,
  `libgcc_s.so.1`, `libm.so.6`, `libc.so.6` plus vdso/dynamic loader. No
  `joltc.so` or extra Jolt `.so` is required; Jolt/joltc link statically into
  `rage`.
- License note: `oxijolt` is MIT OR Apache-2.0; Jolt Physics is MIT
  (Copyright 2021 Jorrit Rouwe). No `THIRD_PARTY_LICENSES` file exists in the
  repository; README now records this note.

### Verification
- `cargo test`: 82 passed, 0 failed.
- `cargo build`: passed with 34 warnings (unused engine API methods/fields;
  includes unused starter physics constraint helpers in non-test builds).
- Debug smokes (`timeout 4s ./target/debug/rage --game demo` and
  `--game orb-rush`) with the native no-AVX build: ran until timeout, zero
  Vulkan validation errors, book GLB loaded (`2 mesh(es), 110 vertices, 192
  indices`) in both games. A later plain rebuild switched the debug binary
  back to the AVX prebuilt archive, which crashes on this CPU; use the
  no-AVX command above.
- `./package.sh`: passed with the native no-AVX toolchain; packaged
  `dist/rage-linux-wayland/`.
- Packaged smokes from `/tmp` for both games: ran until timeout, zero Vulkan
  validation errors, book GLB loaded from packaged assets. Removed `dist/`
  after smoke tests.
- Not checked: interactive key presses (`F`, `E`, `O`, `R`, `F9`, `P`) and the
  new HUD row were not inspected in a live window; physics behavior is
  covered by unit tests, and smoke tests only cover startup and stepping.
