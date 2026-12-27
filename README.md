# R-A-G-E

R-A-G-E is a small, native 3D engine for Linux/Wayland game jams. It is built in
Rust with Vulkan (`ash`) and `winit`, deliberately limited to Wayland with no
X11 fallback.

It provides a working renderer, game loop, scene model, asset loader, optional
audio and a sample game. The goal is a compact engine that a small team can
read and change quickly during a jam, without an editor, GUI framework or heavy
ECS dependency.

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
- Offers a vector-backed world with entities, transforms, tints, spin
  animation, game phases, timers, environment settings, point lights and JSON
  scene save/load.
- Handles keyboard, mouse, scroll and pointer capture input.
- Plays music and sound effects through `rodio` when an audio device is
  available; otherwise logs warnings and runs silently. Sound effects can be
  cached in memory, and master volume and mute are supported.
- Provides basic math/physics helpers: AABB, ray intersections, sphere tests
  and gravity.
- Includes a demo game demonstrating lights, fog, model loading, animated
  entities, pause, scene save/load, cursor capture and audio.

## Requirements

- Linux with a Wayland compositor
- Vulkan loader and a GPU with graphics and present queues
- Rust toolchain with edition 2024 support (tested with Rust 1.100.1)
- `glslc` from the Vulkan SDK or `shaderc`
- System development packages: `pkg-config`, `libasound2-dev`, `libudev-dev`
  and `libxkbcommon-dev` (needed by audio/Wayland dependencies)

## Build and run

Compile the shaders first. The executable reads
`shaders/standard.vert.spv` and `shaders/standard.frag.spv` at runtime.

```sh
./build_shaders.sh
cargo run --release
```

For a debug build with Vulkan validation layers enabled when available:

```sh
cargo run
```

Run the unit tests:

```sh
cargo test
```

Build a portable release folder with compiled shaders and assets:

```sh
./package.sh
```

The script compiles the shaders, runs `cargo build --release`, and stages
`rage`, `shaders/*.spv` and `assets/` in `dist/rage-linux-wayland/`. The
packaged binary works from any working directory because asset and shader
lookups check the executable directory after the working directory.

The tests cover math helpers, fixed timestep behavior, input state, physics
intersections, procedural meshes, texture generation, scene serialization,
scene file round-trips, asset path resolution and GPU struct sizes.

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
| `F` | Spawn a bouncing dynamic cube ahead of the camera |
| `E` | Raycast from the camera center and push dynamic hits |
| `F5` | Save scene JSON to `assets/scenes/demo_scene.json` |
| `F9` | Load scene JSON from `assets/scenes/demo_scene.json` |
| `M` | Toggle background music |
| `N` | Play one-shot sound effect |
| `V` | Toggle master audio mute |
| `Escape` | Exit |

On focus loss the demo releases pointer capture and the engine clears held
input state.

The demo scene contains a checkered floor, crates, a spinning center cube,
colored orbs, the auto-discovered model from `assets/models/`, three point
lights, fog and a moving camera. If `assets/scenes/demo_scene.json` exists at
startup, it is loaded instead of building the showcase. The demo draws a HUD
with the game badge, FPS, entity count, phase, last raycast hit, crosshair,
key hints and a centered pause banner.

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

If no audio device can be opened or a file is missing/cannot be decoded, the
engine logs a warning and continues silently.

Sound effects are cached as raw bytes in memory, so repeated `play_sfx` calls
decode from RAM. The audio API provides:

- `preload_sfx(relative_path) -> bool`
- `set_master_volume(volume)` / `master_volume() -> f32`
- `set_music_volume(volume)` / `set_sfx_volume(volume)`
- `toggle_mute() -> bool` / `is_muted() -> bool`

Volume values are clamped to `0.0..=2.0`. Mute silences active music
immediately and blocks new sound effects. Unmute restores the configured volume.

### HUD

The HUD is a single batched draw call that shares the main render pass. It uses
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

- environment settings (clear color, ambient, sun, fog and gravity)
- point lights
- game phase
- entities (name, tag, transform, mesh key, tint, visibility, spin velocity,
  collider, velocity, restitution and lifetime)

Example:

```json
{
  "environment": {
    "clear_color": [0.06, 0.08, 0.14, 1.0],
    "ambient_color": [0.22, 0.26, 0.34],
    "ambient_ground_factor": 0.35,
    "sun_direction": [0.45, 0.8, 0.35],
    "sun_color": [1.0, 0.95, 0.85],
    "sun_intensity": 1.1,
    "fog_enabled": false,
    "fog_color": [0.06, 0.08, 0.14],
    "fog_start": 14.0,
    "fog_end": 46.0,
    "gravity": 9.8
  },
  "point_lights": [],
  "phase": "playing",
  "entities": [
    {
      "name": "crate",
      "transform": {
        "position": [0.0, 0.5, 0.0],
        "rotation": [0.0, 0.0, 0.0],
        "scale": [1.0, 1.0, 1.0]
      },
      "mesh_id": 0,
      "tint": [1.0, 1.0, 1.0, 1.0],
      "visible": true,
      "spin": [0.0, 0.0, 0.0]
    }
  ]
}
```

## Shaders and GPU layout

Shader sources live in `shaders/`:

- `standard.vert`
- `standard.frag`
- `hud.vert`
- `hud.frag`

The standard pipeline uses:

- Set 0, binding 0: `SceneUBO`
  - view-projection matrix
  - camera position
  - sun direction and intensity
  - sun color
  - ambient color and ground factor
  - fog color/enabled flag and fog start/end
  - point light count and 8 point light records
- Set 1, binding 0: combined image sampler for albedo
- Vertex/fragment push constants (112 bytes):
  - model matrix
  - base color (multiplied by entity tint)
  - emissive color and unlit flag
  - specular strength, shininess, alpha cutoff and spare value

GPU structs are `#[repr(C)]` and use `vec4`/`[f32; 4]` fields instead of bare
`vec3` so std140 alignment is explicit. `SceneUbo` is 432 bytes,
`PointLightUniform` is 32 bytes and `PushConstants` is 112 bytes. Unit tests
assert those sizes.

The camera uses custom right-handed matrices with `Mat4::from_cols`:
`look_at_rh` and `perspective_rh_vk`. The Vulkan projection negates Y and maps
depth to `[0, 1]`.

## Engine architecture

| Module | Responsibility |
|--------|----------------|
| `src/core/` | `Game` trait, `EngineContext`, `asset_path`, window setup, pointer capture, fixed-step `Time` |
| `src/renderer/` | Vulkan context, swapchain, depth/framebuffers, pipelines, GPU buffers, camera, HUD, draw loop, resource cleanup |
| `src/assets/` | glTF/GLB mesh loading, procedural textures, GPU texture upload |
| `src/scene/` | `World`, `Entity`, `Transform`, lights, environment settings, phases, timers, scene JSON |
| `src/input/` | Keyboard, mouse and scroll state with per-frame pressed/released edges |
| `src/audio/` | Optional `rodio` mixer, looping music and one-shot sound effects |
| `src/physics/` | `Aabb`, `Ray`, `Sphere`, intersection helpers and gravity |
| `src/main.rs` | Generic Wayland event loop and the `DemoGame` sample |

### Game loop and API

Implement `crate::core::Game` and run it through the event loop in
`src/main.rs`:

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
- Two render-target attachments: sRGB swapchain color and `D32_SFLOAT` depth
- Five graphics pipelines sharing one render pass:
  - opaque, back-face culled
  - opaque, double-sided
  - alpha blend, back-face culled, depth writes disabled
  - alpha blend, double-sided, depth writes disabled
  - HUD overlay, depth test and write disabled, alpha blending, no culling
- Clockwise/counter-clockwise front-face testing uses
  `FrontFace::COUNTER_CLOCKWISE`
- Push constants are updated per draw; descriptor sets are rebound only when
  the texture changes
- Resize destroys and recreates swapchain, depth resources, framebuffers and
  command buffers; `0x0` window extents are ignored cleanly
- Validation layer `VK_LAYER_KHRONOS_validation` is requested in debug builds
  when available and skipped with a warning when unavailable
- Vulkan resources are destroyed in reverse dependency order after
  `device_wait_idle()` in `Drop`
- Per-swapchain-image render-finished semaphores avoid binary semaphore reuse
  hazards during presentation
- One frame in flight is used to keep synchronization simple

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
- `Timer` supports tick, pause, resume, reset, remaining time and progress

### Physics helpers

`src/physics/mod.rs` provides lightweight math only; there is no rigid-body
simulation:

- `Aabb` construction, point containment, intersection, expansion, union,
  translation and transform
- `Ray` point-at and intersections with AABB and sphere
- `Sphere` containment and AABB intersection
- `apply_gravity` for simple velocity integration

## Limitations

- Wayland-only; there is no X11 fallback.
- One frame in flight.
- No skeletal animation, skinning, angular inertia or joint physics.
- No per-triangle transparency sorting; blended entities are sorted
  back-to-front by entity position.
- No shadow mapping or image-based lighting.
- No GUI, editor or asset hot reload.
- No audio streaming/playlist management beyond music and one-shot effects.
- Fatal Vulkan/window initialization failures exit with an error message and
  caught panic instead of recovering; missing optional assets never panic.
