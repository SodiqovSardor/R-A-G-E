# R-A-G-E

R-A-G-E is a small, native 3D engine for Linux/Wayland game jams. It is built in
Rust with Vulkan (`ash`) and `winit`, deliberately limited to Wayland with no
X11 fallback.

It provides a working renderer, game loop, scene model, asset loader, optional
audio, a small demo and playable games called Orb Rush and Monolith. The goal is a
compact engine that a small team can read and change quickly during a jam,
without an editor, GUI framework or heavy ECS dependency.

The code-accurate API reference lives in `docs/` (start at `docs/README.md`).
`AGENTS.md` lists the engine invariants and verification commands for AI
coding agents. `src/games/template.rs` is the minimal starter game
(`--game template`).

## What it does

- Opens a Wayland window with a Vulkan swapchain, depth buffer and resizable
  surface.
- Draws 3D meshes with a forward PBR-like shader: sun light, hemispheric
  ambient light, up to 8 point lights, specular highlights, emissive/unlit
  materials and distance fog.
- Renders opaque, alpha-mask and alpha-blended materials. Blend materials use
  alpha blending with depth writes disabled and are sorted back-to-front per
  entity.
- Supports double-sided materials through a separate pipeline.
- Provides built-in cube, UV sphere and plane meshes, plus a white fallback
  texture and a checkerboard floor texture.
- Draws a batched 2D HUD overlay with a procedural 8x8 bitmap font, colored
  rectangles, bars, outlines, crosshairs and text.
- Auto-discovers and loads a `.glb` or `.gltf` model from `assets/models/`.
- Loads PNG/JPEG textures and glTF base-color textures.
- Supports glTF skeletal animation: skins/joints, inverse bind matrices,
  translation/rotation/scale clips with Step, Linear and CubicSpline
  interpolation, CPU pose blending/crossfade, GPU linear blend skinning
  (`standard_skinned.vert`) with animated shadows (`shadow_skinned.vert`), and
  zero extra cost on static/instanced meshes. A procedural 3-bone rig is built
  in code for the demo.
- Offers a vector-backed world with entities, transforms, tints, spin
  animation, game phases, timers, environment settings, point lights and JSON
  scene save/load.
- Handles keyboard, mouse, scroll and pointer capture input.
- Plays music and sound effects through `rodio` when an audio device is
  available; otherwise logs warnings and runs silently. Sound effects can be
  cached in memory, and master volume and mute are supported. Spatial helpers
  add distance rolloff, stereo pan, per-key cooldowns and pitch variation.
- Runs real 3D rigid-body physics with `oxijolt` (Jolt Physics 5.7): boxes,
  spheres, capsules and static triangle meshes, real torque/inertia, friction,
  restitution, damping, CCD, sensors/triggers, raycasts, fixed/point/hinge
  constraints, sleeping stacks and quaternion orientation.
- Keeps pure-math helpers for AABB, ray intersections, sphere tests and
  gravity, which Orb Rush uses for its player controller.
- Renders analytic sky-IBL specular reflections, rotated 9-tap Poisson PCF
  shadows, inline post-ACES FXAA and named `RenderPreset` quality tiers.
- Provides a lean wireframe `DebugDraw` overlay for physics colliders and
  raycasts, plus toggleable FXAA and preset controls in the demo.
- Includes Orb Rush, a 60-second first-person arena test game, Monolith (a
  three-stage physics-knockdown prototype), and a demo game showing lights,
  fog, model loading, animated entities, pause, scene save/load, cursor
  capture and audio.
- Keeps the Wayland runner separate from the games. Add a new game file in
  `src/games/` and select it from `src/main.rs`.

## Requirements

- Linux with a Wayland compositor
- Vulkan loader and a GPU with graphics and present queues
- Rust toolchain with edition 2024 support (tested with Rust 1.100.1;
  `oxijolt` requires Rust 1.88.0 or newer)
- `glslc` from the Vulkan SDK or `shaderc`
- System development packages: `pkg-config`, `libasound2-dev`, `libudev-dev`
  and `libxkbcommon-dev` (needed by audio/Wayland dependencies)
- `oxijolt` 2.0.1 (`jolt-5.7.0`) uses its default `prebuilt` feature when
  possible. On CPUs without AVX (or when using `JOLTC_PREBUILT=off`), a
  native Jolt build needs CMake 3.20+, GCC/Clang and `libstdc++`. The
  prebuilt Jolt archive for x86_64 uses AVX instructions; CPUs that only
  support SSE4.2 must build Jolt from source. The repository
  `.cargo/config.toml` sets `JOLTC_PREBUILT=off` and the SSE4.2 CMake
  toolchain by default, so plain `cargo build` and `cargo test` are safe on
  this CPU. AVX machines can override the values from the shell.

## Build and run

Compile the shaders first. The executable reads
`shaders/standard.vert.spv` and `shaders/standard.frag.spv` at runtime.

```sh
./build_shaders.sh
cargo run --release
```

Plain `cargo build` and `cargo test` use the committed `.cargo/config.toml`
to build Jolt from source with the SSE4.2 toolchain (`cmake/jolt-no-avx.cmake`).
Make sure `cmake` 3.31.x is on `PATH`. AVX machines can override the settings
from the shell, for example to use the prebuilt archive:

```sh
JOLTC_PREBUILT=on cargo build --release
```

`oxijolt` links Jolt and `joltc` statically into the `rage` executable; no
extra Jolt `.so` file is needed in `dist/rage-linux-wayland/`. The only
non-system runtime library added by physics is `libstdc++` (the standard C++
runtime). `oxijolt` is licensed under MIT OR Apache-2.0; bundled
Jolt Physics is MIT licensed (Copyright 2021 Jorrit Rouwe). Symphonia is
licensed MPL-2.0. `THIRD_PARTY_LICENSES.txt` lists the runtime crates and
license texts; `./package.sh` copies it into `dist/rage-linux-wayland/`.

Orb Rush starts by default. Select a game with `--game`:

```sh
cargo run --release -- --game orb-rush
cargo run --release -- --game monolith
cargo run --release -- --game demo
cargo run --release -- --game template
```

For a debug build with Vulkan validation layers enabled when available:

```sh
cargo run
cargo run -- --game demo
```

Run the unit tests:

```sh
cargo test
```

Build a portable release folder with compiled shaders and assets:

```sh
./package.sh
```

The script requires `cmake` on `PATH` and fails early with an install hint
when it is missing. It compiles the shaders, runs `cargo build --release`, and
stages `rage`, `shaders/*.spv`, `assets/` and `THIRD_PARTY_LICENSES.txt` in
`dist/rage-linux-wayland/`. The packaged binary works from any working
directory because asset and shader lookups check the executable directory
after the working directory.

The tests cover math helpers, fixed timestep behavior, input state, physics
intersections, Jolt rigid-body behavior (off-center torque, sleeping stacks,
point impulses, triggers without push-out, rotated raycasts, despawn cleanup,
capsules/triangle meshes and constraints), quaternion transforms and rotated
frustum bounds, old scene JSON defaults, procedural meshes, texture
generation, HUD drawing, audio caching and mute, scene serialization, scene
file round-trips, asset path resolution, GPU struct sizes, frustum culling,
orthographic projection, draw sort keys, cache path selection, format/limit
fallbacks, particle layout, pipeline cache encoding, game selection parsing
and Orb Rush state transitions and reset logic.

## Shader compilation

`build_shaders.sh` compiles every `shaders/*.vert` and `shaders/*.frag` file to
a sibling `.spv` file using `glslc`. It exits with an error if `glslc` is
missing or no shader sources are found.

```sh
./build_shaders.sh
```

The build script does not run automatically from `build.rs`. Re-run it whenever
a shader source changes.

## Demo controls

| Input | Action |
|-------|--------|
| `W` `A` `S` `D` | Move camera |
| Mouse | Look around (hold left mouse button when pointer lock is unavailable) |
| `Space` / `Shift` | Move up / down |
| `T` | Toggle pointer capture |
| `R` | Rebuild the demo showcase |
| `P` | Pause or resume world updates |
| `F` | Spawn a tumbling rigid-body cube ahead of the camera (CCD on) |
| `E` | Jolt raycast from the camera center; punch dynamic hits at the exact hit point (real torque) |
| `O` | Spawn a 3-layer pyramid of 14 rigid-body cubes (9 + 4 + 1) |
| `F2` | Cycle `RenderPreset`: Low -> Balanced -> Ultra |
| `F3` | Toggle wireframe `DebugDraw` physics colliders (with last `E` raycast hit line/normal for ~1s) |
| `F4` | Toggle inline FXAA |
| `F6` | Toggle the procedural 3-bone animated skinned figure beside the book pedestal (shows moving PBR/sky-IBL reflections and moving shadows; `F3` draws its skeleton) |
| `F5` | Save scene JSON to `assets/scenes/demo_scene.json` |
| `F9` | Load scene JSON from `assets/scenes/demo_scene.json` |
| `M` | Toggle background music |
| `N` | Play one-shot sound effect |
| `V` | Toggle master audio mute |
| `B` | Toggle bloom (0 or 4 mips) |
| `L` | Cycle shadow resolution: 2048 -> 4096 -> off |
| `[` / `]` | Decrease / increase exposure |
| `K` | Spawn an HDR spark burst from GPU compute particles |
| `I` | Toggle the 5120-instance shadowed cube stress field |
| `Escape` | Exit |

On focus loss the demo releases pointer capture and the engine clears held
input state.

The demo scene contains a checkered floor, crates, a spinning center cube,
colored orbs, the auto-discovered model from `assets/models/`, three point
lights, fog and a moving camera. If `assets/scenes/demo_scene.json` exists at
startup, it is loaded instead of building the showcase. The demo owns a
persistent `PhysicsWorld`; `R` and `F9` rebuild it cleanly, and expired
lifetime entities are removed from Jolt. The HUD shows the game badge, FPS,
entity count, particle/telemetry data, physics step time and body/awake
counts, phase, last raycast hit, crosshair, key hints and a centered pause
banner. `F6` toggles the procedural skinned 3-bone waving/bobbing figure beside
the book pedestal (off by default); `F3` also draws its animated skeleton. `F` cubes and `O` pyramid cubes stay active until they settle and
fall asleep; `E` applies an off-center impulse at the hit point so corner hits
spin and flip bodies.

## Orb Rush

Orb Rush is a first-person arena game used to test the engine subsystems before
the game jam. Collect 10 glowing orbs before the 60-second timer ends. Each orb
touches the player sphere and uses a trigger collider. Zapped hazard cubes add
score and extra time.

The arena has a floor, walls, crates, a pedestal with the book GLB loaded via
`Renderer::load_model`, moving point lights for the orbs, and patrolling hazard
cubes. The `Menu` phase orbits the camera over the arena. `Playing` uses
first-person movement, gravity and jumping. `Paused` releases pointer capture.
`Victory` and `GameOver` stop movement and show the final score and time left.
`R` or `Enter` resets the world, lights, timer, player and entities. Focus loss
pauses a running game.

| Input | Action |
|-------|--------|
| `Enter` | Start from the menu; play again after `Victory` or `GameOver` |
| `W` `A` `S` `D` | Move |
| Mouse | Look around (hold left mouse button when pointer lock is unavailable) |
| `Space` | Jump |
| `Left Click` / `E` | Raycast-zap a hazard cube for +5 score and +2 seconds |
| `P` | Pause or resume |
| `R` | Restart from `Paused`, `Victory` or `GameOver` |
| `V` | Toggle master audio mute |
| `B` | Toggle bloom (0 or 4 mips) |
| `L` | Cycle shadow resolution: 2048 -> 4096 -> off |
| `[` / `]` | Decrease / increase exposure |
| `K` | Spawn an HDR spark burst from GPU compute particles |
| `I` | Toggle the 5120-instance shadowed cube stress field |
| `Escape` | Exit |

## Monolith

Monolith (`--game monolith`) is a minimalist, high-contrast 3D physics-
knockdown game built only on the existing engine APIs. A dark gallery floor
and pedestal hold three handcrafted stages: `ARCH` (two pillars and a lintel
over one core, 5 shots), `GATE` (a frame with a hinged pendulum barrier
between two cores, 7 shots) and `CITADEL` (a stacked colonnade with cross
beams and three cores, 9 shots). Glowing cores shatter when they fall below
the pedestal or take a strong hit; a short combo window multiplies score.

| Input | Action |
|-------|--------|
| `Enter` | Start from the menu; advance from stage clear; restart after victory/game over |
| `W` `A` `S` `D` | Move on a bounded ring around the pedestal |
| Mouse | Look around (left click captures the pointer if needed) |
| `Space` | Jump while playing; also advances from stage clear |
| `Left Click` | Fire a fast CCD kinetic orb (1 shot) |
| `E` | Jolt raycast pulse with a point impulse at the hit (1 shot) |
| `Escape` | Pause or resume; releases pointer capture on pause |
| `R` | Restart the current stage; full run restart from victory/game over |
| `F2` | Cycle `RenderPreset`: Low -> Balanced -> Ultra |
| `F3` | Toggle wireframe `DebugDraw` physics overlay (off by default) |
| `V` | Toggle master audio mute |

`RenderPreset::Balanced` is applied on start. Every stage load and reset
replaces the world, rebuilds lights, resets the persistent `PhysicsWorld` and
re-registers the Stage 2 hinge constraint, so no entities, lights, bodies or
constraints leak. Optional spatial SFX hooks use `assets/audio/monolith_fire.wav`,
`monolith_pulse.wav`, `monolith_impact.wav`, `monolith_shatter.wav` and
`monolith_clear.wav`; missing files stay silent. `docs/prototype-1-friction.md`
records the API friction found while building it.

## Assets

`asset_path` resolves relative paths under an `assets/` directory and returns
absolute paths unchanged. It checks the current working directory first, then
the directory of the running executable, then the project root. Paths beginning
with `assets/` are also accepted.

Compiled shaders use the same lookup order for `shaders/*.spv` files, so a
packaged release can start from any working directory.

Missing optional assets log warnings and fall back without panicking.

### Models

Put one `.glb` or `.gltf` file in `assets/models/`. The engine scans that
directory and chooses the first `.glb` by sorted filename, otherwise the first
`.gltf`.

The loader extracts:

- all triangle primitives and their node transforms
- positions, normals, UVs, vertex colors and indices
- base color factor and base color texture
- metallic/roughness values converted to specular strength and shininess
- emissive factor and `KHR_materials_emissive_strength`
- `KHR_materials_unlit`
- `OPAQUE`, `MASK` and `BLEND` alpha modes
- double-sided material flags

Non-triangle primitives are skipped with a warning. Missing normals are
computed as flat normals. The loaded asset bounds are used to normalize the
demo model's scale and place it on the floor.

### Textures

PNG and JPEG files are decoded with `image`. glTF textures stored in a buffer
view or referenced by URI are also supported. If a texture fails to load, the
white fallback texture is used.

### Audio

Optional files:

- `assets/audio/music.ogg` for background music (also supports wav, mp3 and
  flac through `rodio` features)
- `assets/audio/select.wav` for the demo sound effect
- `assets/audio/pickup.wav` and `assets/audio/hit.wav` for Orb Rush

If no audio device can be opened or a file is missing/cannot be decoded, the
engine logs a warning and continues silently.

Sound effects are cached as raw bytes in memory, so repeated `play_sfx` calls
decode from RAM. The audio API provides:

- `preload_sfx(relative_path) -> bool`
- `set_master_volume(volume)` / `master_volume() -> f32`
- `set_music_volume(volume)` / `set_sfx_volume(volume)`
- `toggle_mute() -> bool` / `is_muted() -> bool`
- `Audio::spatial_params(source_pos, listener_pos, listener_right, ref_distance, max_distance) -> (gain, pan)`
- `play_sfx_at(path, volume, source_pos, listener_pos, listener_right, ref_distance, max_distance) -> bool`
- `play_sfx_varied(path, volume, cooldown_key, cooldown_secs, pitch_variation) -> bool`

Volume values are clamped to `0.0..=2.0`. Mute silences active music
immediately and blocks new sound effects. Unmute restores the configured volume.
`spatial_params` is pure CPU math with smooth clamped rolloff, equal-power
stereo pan and a zero-distance guard. `play_sfx_at` applies that gain and pan
through rodio's `ChannelVolume` mixer; using `ChannelVolume` keeps the exact
computed gain and avoids adding rodio `Spatial`'s own inverse-square attenuation
twice. `play_sfx_varied` adds a per-key cooldown and small pitch variation so
rapid physics impacts do not clip or sound robotic.

### HUD

The HUD is a single batched draw call in the swapchain pass, after tone mapping/FXAA and `DebugDraw`. It uses
one procedural 8x8 ASCII bitmap font atlas with a solid white cell for shapes.

Access the draw list through `Renderer::hud_mut()` and clear it each frame:

- `clear()`
- `rect(x, y, w, h, color)`
- `rect_outline(x, y, w, h, thickness, color)`
- `bar(x, y, w, h, fill_ratio, bg_color, fill_color)`
- `crosshair(screen_w, screen_h, size, gap, thickness, color)`
- `text(x, y, scale, color, text)`
- `text_shadow(x, y, scale, color, text)`
- `measure_text(scale, text) -> (f32, f32)`

Coordinates are in pixels with a top-left origin. Text supports newlines and
clamps unknown characters to `?`. The batch holds up to 4096 quads; extra quads
are dropped without panicking.

### Scenes

Scenes are saved as pretty-printed JSON. A scene stores:

- environment settings (clear color, ambient, sun, fog, gravity, shadow
  resolution, bloom mips, exposure and FXAA)
- point lights
- game phase
- entities (name, tag, transform with optional quaternion orientation, mesh
  key, tint, visibility, spin velocity, collider, velocity, angular velocity,
  restitution and lifetime)

See `docs/scene-and-assets.md` for the full schema. Old scene JSON still loads:
missing fields use serde defaults and the legacy `"mesh_id"` integer is mapped
to `builtin:cube` / `builtin:sphere` / `builtin:plane`. A current entity uses:

```json
{
  "name": "crate",
  "tag": "stack",
  "transform": {
    "position": [0.0, 0.5, 0.0],
    "rotation": [0.0, 0.0, 0.0],
    "scale": [1.0, 1.0, 1.0]
  },
  "mesh_key": "builtin:cube",
  "tint": [1.0, 1.0, 1.0, 1.0],
  "visible": true,
  "spin": [0.0, 0.0, 0.0]
}
```

## Shaders and GPU layout

Shader sources live in `shaders/` (see `docs/shaders-and-ports.md` for the full
rules and GPU struct table): `standard.vert/.frag`, `shadow.vert/.frag`,
`sky.vert/.frag`, `particle.vert/.frag`, `particle_sim.comp`,
`particle_finalize.comp`, `fullscreen.vert`, `bloom_downsample.frag`,
`bloom_upsample.frag`, `post.frag`, `hud.vert/.frag` and
`debug_line.vert/.frag`.

The standard pipeline uses:

- Set 0: `SceneUBO` (binding 0), instanced `Instance` SSBO (binding 1) and
  shadow map sampler (binding 2)
- Set 1: material samplers (binding 0 albedo, 1 normal, 2 metallic-roughness,
  3 emissive, 4 occlusion)
- Vertex/fragment push constants (64 bytes): `base_color`, `emissive_unlit`,
  `surface_params` and `extra` (`vec4` fields)

GPU structs are `#[repr(C)]` and use `vec4`/`[f32; 4]` fields so std140
alignment is explicit. Unit tests assert sizes: `SceneUbo` 592 bytes,
`PointLightUniform` 32, `PushConstants` 64, `ShadowPushConstants` 64,
`PostPushConstants` 32, `InstanceData` 80, `HudVertex` 32, `Particle` 64,
`ParticleUniform` 256, `DebugVertex` 28 and `DebugPushConstants` 64.

The camera uses custom right-handed matrices with `Mat4::from_cols`:
`look_at_rh`, `perspective_rh_vk` and `orthographic_rh_vk`. The Vulkan
projections negate Y and map depth to `[0, 1]`.

## Engine architecture

| Module | Responsibility |
|--------|----------------|
| `src/core/` | `Game` trait, `EngineContext`, `asset_path`, window setup, pointer capture, fixed-step `Time` |
| `src/renderer/` | Vulkan context, swapchain, depth/framebuffers, pipelines, GPU buffers, camera, HUD, draw loop, resource cleanup |
| `src/assets/` | glTF/GLB mesh loading, procedural textures, GPU texture upload |
| `src/scene/` | `World`, `Entity`, `Transform`, lights, environment settings, phases, timers, scene JSON |
| `src/input/` | Keyboard, mouse and scroll state with per-frame pressed/released edges |
| `src/audio/` | Optional `rodio` mixer, looping music and one-shot sound effects |
| `src/physics/` | `Aabb`, `Ray`, `Sphere`, pure-math helpers, `PhysicsWorld` Jolt wrapper in `jolt.rs` |
| `src/games/` | `demo.rs` (`DemoGame`), `orb_rush.rs` (`OrbRushGame`), `monolith.rs` (`MonolithGame`), `template.rs` (`TemplateGame`) and `--game` selection |
| `src/main.rs` | Minimal Wayland `ApplicationHandler` runner and game selection |

### Game loop and API

Implement `crate::core::Game`, add the game to `src/games/`, and select it in
`src/main.rs`. The runner passes `--game <name>` from `std::env::args`; the
default is `orb-rush`, `--game monolith` runs `MonolithGame`, `--game demo` runs
`DemoGame` and `--game template` runs the minimal starter game. `src/games/template.rs` is the clean base for a new
game: persistent `PhysicsWorld`, pause/focus-loss handling, clean `R` reset,
minimal HUD and commented audio/particle/`DebugDraw` hooks.

```rust
pub trait Game {
    fn init(&mut self, _ctx: &mut EngineContext) {}
    fn update(&mut self, _ctx: &mut EngineContext) {}
    fn fixed_update(&mut self, _ctx: &mut EngineContext, _fixed_dt: f32) {}
    fn render(&mut self, _ctx: &mut EngineContext) {}
    fn on_focus_lost(&mut self, _ctx: &mut EngineContext) {}
}
```

`EngineContext` provides:

- `renderer: Renderer` — Vulkan renderer, camera and model info
- `window: Arc<Window>` — Wayland window
- `input: Input` — current input state
- `time: Time` — frame delta, raw delta, FPS and fixed-step accumulator
- `audio: Audio` — music and sound effect playback
- `exit_requested: bool` — set to true to exit after the current update

The default event loop uses `ControlFlow::Poll`, ticks time, consumes fixed
timesteps, calls `update`, checks exit, calls `render`, ends the input frame and
requests another redraw.

### Rendering details

- Vulkan `ash` with `ash-window`
- Two frames in flight with per-frame instance buffers, scene UBOs and
  per-parity offscreen targets
- Device-local meshes uploaded through a reusable staging buffer
- Optional pipeline cache saved to the cache directory with a device UUID key
- Output passes: shadow map -> HDR scene (sky, PBR, particles) -> bloom -> ACES
  tone-mapped composite with inline FXAA -> DebugDraw line overlay -> HUD on
  the sRGB swapchain
- glTF Cook-Torrance PBR with metallic/roughness, normal, emissive and
  occlusion maps, plus alpha-mask specialization; analytic sky-IBL specular
  reflections share the procedural sky gradient and sun lobe with the sky dome
- Directional 9-tap Poisson PCF shadow map rotated by interleaved gradient
  noise, with texel snapping, explicit UV bounds checks and smooth edge fade
- Procedural sky, `R16G16B16A16_SFLOAT` HDR target when supported, 0..5 bloom
  mips, exposure control, inline tone-mapped FXAA and named `RenderPreset`
  tiers (`Low`, `Balanced`, `Ultra`)
- Wireframe `DebugDraw` overlay: one `LINE_LIST` draw in the swapchain pass,
  depth test off, alpha blended, double-buffered mapped vertex buffers, capped
  at 16,384 lines/32,768 vertices
- Compute particles: double-buffered SSBOs, atomic compaction, indirect draw
  and optional depth collision; computed in a Vulkan compute queue when present
- Frustum culling, sorted opaque draws, draw batching and instancing through a
  per-frame instance SSBO
- Telemetry from the previous completed frame: FPS, frame time, draw calls,
  culled entities, triangles and particle capacity/alive counts
- Optional device features are enabled only when supported: sampler anisotropy,
  fill mode non-solid, depth clamp and draw indirect first instance
- Depth uses `D32_SFLOAT`, `D24_UNORM_S8_UINT` or `D16_UNORM` in that fallback
  order; HDR prefers `R16G16B16A16_SFLOAT` and checks linear filtering
- Swapchain image count clamp, composite alpha selection, MAILBOX preferred
  with FIFO fallback, and graphics+compute queue preference
- Eight standard material pipelines (blend x mask x double-sided) plus shadow, sky, particle, fullscreen,
  bloom downsample/upsample, post, debug-line and HUD pipelines
- Resize destroys and recreates surface-dependent targets, framebuffers,
  descriptor sets and command buffers; `0x0` extents are ignored cleanly
- Validation layer `VK_LAYER_KHRONOS_validation` is requested in debug builds
  when available and skipped with a warning when unavailable
- Vulkan resources are destroyed in reverse dependency order after
  `device_wait_idle()` in `Drop`
- Per-swapchain-image render-finished semaphores avoid binary semaphore reuse
  hazards during presentation

### World and scene helpers

`World` stores `entities`, `environment`, `point_lights` and `phase`.

- `World::spawn` / `spawn_entity` add entities
- `find_by_name`, `entity`, `entity_mut`, `entities` and `entities_mut` access
  them
- `add_point_light` adds up to 8 rendered lights; extra lights are serialized
  but not uploaded
- `set_phase` switches between `Menu`, `Playing`, `Paused`, `GameOver` and
  `Victory`
- `update(dt)` advances entity spin only while the phase is `Playing`
- `save_scene` / `load_scene` handle JSON files and create parent directories
- `Timer` supports tick, pause, resume, reset, `add_time`, remaining time and
  progress

### Physics

`src/physics/jolt.rs` wraps `oxijolt` 2.0.1 (`jolt-5.7.0`) with a
`PhysicsWorld` that maps `EntityId` to Jolt `BodyId` values. `src/physics/mod.rs`
re-exports it and keeps the pure-math helpers used by Orb Rush.

- `PhysicsWorld::sync_from_world` adds/removes bodies to match a `World`;
  `register_entity` and `unregister_entity` manage single bodies.
- `reset` creates a fresh Jolt world for `R`/`F9`; `Drop` tears down bodies,
  constraints and the Jolt world cleanly. Each world has its own event
  settings, so tests can create independent worlds in parallel.
- `step(world, fixed_dt, gravity)` advances Jolt, writes positions,
  quaternions, linear velocity and angular velocity back to entities, and
  returns `CollisionEvent`s. Triggers/sensors report `is_trigger: true`
  without physical push-out. A non-complete `StepReport` logs a throttled
  warning. `last_step_ms`, `body_count` and `active_body_count` feed the HUD.
- Layers are `Static`, `Dynamic` and `Trigger`. Dynamic bodies collide with
  static and dynamic bodies; triggers overlap all layers as sensors.
- `Collider` supports `Box`, `Sphere` and `Capsule` shapes, plus static
  `add_static_triangle_mesh(vertices, triangles, ...)` for ramps and props.
  Material fields are `mass`, `friction`, `restitution`, `linear_damping`,
  `angular_damping` and `use_ccd` (Jolt linear-cast motion quality).
- `apply_impulse(id, impulse)` and `apply_impulse_at_point(id, impulse,
  world_point)` apply linear force or real off-center torque.
- `raycast(&ray, max_distance, ignore)` uses Jolt queries against rotated
  shapes, including sensors.
- Constraint helpers: `create_fixed_constraint`, `create_point_constraint`
  and `create_hinge_constraint` (with optional angle limits); remove them
  with `remove_constraint(handle)`. Removing an entity removes its
  constraints first.
- Bad poses/shapes (non-finite values, zero scale, zero-length quaternions,
  dimensions outside `oxijolt::limits`) are logged and skipped safely.
  Quaternion orientation lives on `Transform.orientation`; rendering and
  frustum culling use it when set, falling back to Euler `rotation`.

Pure-math compatibility helpers in `src/physics/mod.rs`:

- `Aabb` construction, point containment, intersection, expansion, union,
  translation and transform
- `Ray` point-at and intersections with AABB and sphere
- `Sphere` containment and AABB intersection
- `apply_gravity` for simple velocity integration
- `raycast_world`, `resolve_sphere_against_statics` and `collider_world_*`
- `step_physics` is a compatibility shim that creates a temporary
  `PhysicsWorld` and steps it once; new game code should own a persistent
  `PhysicsWorld` instead.

## Limitations

- Wayland-only; there is no X11 fallback.
- Skeletal animation is limited to 128 joints per skin, 32 user skin palette
  slots (+1 identity slot), and one 4-weight influence set per vertex. Morph
  targets, IK, state machines and joint editors are not included.
- Physics constraints are code-driven, with no ragdoll or joint editor.
- No per-triangle transparency sorting; blended entities are sorted
  back-to-front by entity position.
- No image-based lighting, SSR or global illumination.
- No GUI, editor or asset hot reload.
- No audio streaming/playlist management beyond music and one-shot effects.
- Fatal Vulkan/window initialization failures exit with an error message and
  caught panic instead of recovering; missing optional assets never panic.
