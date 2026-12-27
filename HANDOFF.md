# HANDOFF

## Project goal

R-A-G-E is a minimal, modular, native Linux/Wayland 3D engine for Global Game
Jam 2027. Rust + Vulkan (`ash`) + `winit`, Wayland only, no X11 fallback, no GUI
or editor, no heavy ECS, no skeletal rigging or joint physics. Keep the code
small enough to extend quickly during a jam.

## Current state

Build, tests, and runtime smoke test pass:

- `cargo build`: succeeds with 22 dead-code warnings
- `cargo test`: 22 passed, 0 failed
- `timeout 4s ./target/debug/rage`: runs without Vulkan validation errors;
  loads the book GLB and renders until the timeout kills it

The repo has no commits yet; all files are untracked.

## Architecture and working features

- `src/core/`: `Game` trait (`init`, `update`, `fixed_update`, `render`,
  `on_focus_lost`), `EngineContext`, `asset_path`, fixed-step `Time`, window
  creation, `TitleUpdater`, cursor capture with compositor fallback.
- `src/renderer/`:
  - `vulkan_context.rs`: instance, Wayland surface, physical/logical device,
    debug-only validation layer with graceful fallback.
  - `swapchain.rs`: swapchain, depth image, framebuffers, resize support.
  - `pipeline.rs`: render pass and 4 pipelines (opaque/blend x cull-back/
    double-sided); alpha blend disables depth writes.
  - `buffers.rs`: vertex format, built-in cube/sphere/plane meshes, GPU buffer
    uploads, single-time command cleanup.
  - `camera.rs`: custom `look_at_rh` and `perspective_rh_vk` using
    `Mat4::from_cols`; Y negated for Vulkan, depth `[0, 1]`. Do not replace
    with glam's built-in look-at/perspective.
  - `mod.rs`: scene UBO (432 bytes), push constants (112 bytes), point lights
    (max 8), textures, sorted alpha-blended draws, per-image render-finished
    semaphores, reverse-order `Drop` after `device_wait_idle()`.
- `src/assets/`:
  - `mesh.rs`: auto-discovers first `.glb` (sorted) else `.gltf` in
    `assets/models/`; owned glTF/GLB loader with node transforms, vertex
    colors, base color textures, metallic/roughness, emissive strength,
    unlit, alpha modes, double-sided. Missing assets warn, do not panic.
  - `texture.rs`: `image` decode for PNG/JPEG, vertex upload, sampler and
    descriptor creation, white 1x1 fallback and checkerboard texture.
- `src/scene/`: `Entity` (name, transform, mesh_id, tint, visible, spin),
  `Transform`, `World`, `EnvironmentSettings`, `PointLight`, `GamePhase`,
  `Timer`, `SceneData` JSON save/load. Vector-backed, no ECS.
- `src/input/`: key/mouse pressed/held/released sets, mouse delta, scroll,
  focus-loss clearing.
- `src/audio/`: optional `rodio` mixer, looping music, one-shot SFX; missing
  device/files/codecs warn and don't panic.
- `src/physics/`: `Aabb`, `Ray`, `Sphere`, gravity helper. Math only.
- `src/main.rs`: `DemoGame` showcase and generic Wayland `ApplicationHandler`.
  Demo has floor, crates, spinner, orbs, auto-loaded book, 3 point lights, fog,
  scene save/load (`F5`/`F9`), reset (`R`), pause (`P`), cursor capture (`T`),
  audio (`M`/`N`), escape exit. Renderer/window init is wrapped in
  `catch_unwind` for graceful exit.
- `shaders/standard.vert`, `shaders/standard.frag` plus compiled `.spv` files.
  `build_shaders.sh` compiles all `shaders/*.vert` and `*.frag` with `glslc`.
- `Cargo.toml`: `ash`, `ash-window`, `glam` (serde), `gltf` with
  `KHR_materials_emissive_strength` and `KHR_materials_unlit`, `image`
  (png/jpeg), `rodio` (wav/vorbis/mp3/flac), `serde`, `serde_json`, Wayland-only
  `winit`.
- `README.md`: full project documentation.
- `assets/models/`: contains `Closed Green Book. by Viyan_Yeah_me - oj3R7trZ1T.glb`,
  used by demo; must keep working.

## Key files modified in recent work

- `src/main.rs`: removed unused import, typed grid loop as `i32`, added
  `catch_unwind` around window/renderer init.
- `src/assets/mesh.rs`: fixed `&primitive.material()` borrow; `BLEND` cutoff is
  now `None`; removed old alpha-cutout warning.
- `src/renderer/pipeline.rs`: fixed temporary slice lifetime errors using local
  binding arrays; added blend pipelines and destroy calls.
- `src/renderer/mod.rs`: added `Material.blend`; replaced single
  `render_finished` semaphore with one per swapchain image, recreated on
  resize; added back-to-front blended entity ordering.
- `src/assets/texture.rs` and `src/scene/transform.rs`: fixed two incorrect
  test expectations.
- `README.md`: rewritten with full project docs.
- `HANDOFF.md`: this file.

## Errors found and fixed

- Compile errors: `E0308` material borrow, `E0689` ambiguous integer `abs`,
  `E0716` temporary descriptor binding slices, unused `Window` import.
- Runtime Vulkan validation error
  `VUID-vkQueueSubmit-pSignalSemaphores-00067`: single render-finished binary
  semaphore reused across swapchain images. **Fix:** per-swapchain-image
  `render_finished: Vec<vk::Semaphore>`, recreated with swapchain and destroyed
  on resize/drop. Do not revert to one semaphore.
- Two unit tests had wrong expected values (checkerboard even-cell pixel was
  black; transformed point length was not 2.0). Tests fixed, not logic.

## Approaches tried that failed / do not repeat

- Using one `render_finished` semaphore for all swapchain images: fails
  validation when presenting different images.
- Borrowing `&[scene_binding]` directly inside `DescriptorSetLayoutCreateInfo`:
  temporary drops before layout creation; bind arrays to locals first.
- Existing tests for checkerboard/transform were wrong; verify math before
  changing implementation.

## Open issues / risks

- 22 `dead_code` warnings for intentionally provided engine API methods not
  used by the demo (e.g. `Timer`, some `World`/`Transform` helpers). Harmless.
- Top-level `catch_unwind` still lets the default panic hook print a message
  before the graceful exit message.
- Alpha-blended entities are sorted per entity, not per triangle.
- No transparency sorting inside a single multi-primitive mesh.
- One frame in flight (`// shortcut: one frame in flight; upgrade to
  per-frame sync objects if throughput matters.`).
- Interactive controls, pointer capture, and audio playback were not manually
  exercised in the smoke test (only startup/render loop was).
- `Cargo.lock` was updated by Cargo after adding `rodio`/other deps.

## Exact next task

No feature work is pending. Next agent should preserve the passing state:

1. Run `cargo build`, `cargo test`, and a short `timeout 4s ./target/debug/rage`
   smoke test after any edit.
2. Do not run Cargo unless allowed by the user; currently it is allowed.
3. If continuing development, pick the next engine feature from the user's
   spec; keep Wayland-only, no X11 fallback, no Cargo command restrictions
   unless the user reimposes them.
