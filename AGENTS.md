# AGENTS.md — rage engine rules

Read `docs/README.md` (and the matching docs page) before writing game or
engine code. Game-facing docs start at `docs/game-api.md`; the minimal starter
is `src/games/template.rs` (`cargo run --release -- --game template`).

## Non-negotiable invariants

- **Wayland only**: no X11 fallback. Keep `EventLoopBuilderExtWayland` and
  `winit` features `wayland`, `wayland-dlopen`, `wayland-csd-adwaita`.
- **Camera math**: do not replace `look_at_rh`, `perspective_rh_vk` or
  `orthographic_rh_vk` in `src/renderer/camera.rs`. They are custom right-handed
  Vulkan matrices (negated Y, depth `[0, 1]`) used by culling and shadows.
- `MAX_FRAMES_IN_FLIGHT = 2`; keep per-swapchain-image
  `render_finished: Vec<vk::Semaphore>`.
- Vulkan 1.1 shaders: `#version 450`, `glslc --target-env=vulkan1.1`,
  descriptor sets `0..=3`, push constants `<= 128` bytes, no storage usage on
  render targets, no `wideLines` reliance (`line_width = 1.0`). HDR target stays
  `COLOR_ATTACHMENT | SAMPLED`; do not add `STORAGE`.
- Destroy new Vulkan resources in reverse dependency order inside `Drop` after
  `device_wait_idle()`; debug smokes must show zero validation errors.
- **0 warnings** from `cargo build`; do not add crate-wide
  `#![allow(dead_code)]`. Add narrow commented `#[allow(dead_code)]` only for
  reserved public API.
- Do not add crates to `Cargo.toml` without approval.
- Jolt build lock: keep `.cargo/config.toml` (`JOLTC_PREBUILT = "off"` +
  relative `cmake/jolt-no-avx.cmake`) so plain `cargo build` stays SSE4.2-safe.
  `cmake` must be on `PATH` for native Jolt builds; AVX machines may override
  from the shell (for example `JOLTC_PREBUILT=on cargo build --release`).
- Preserve existing games and data: `orb-rush` is the default, `demo` behavior
  stays unchanged, old scene JSON must keep loading (`#[serde(default)]`, legacy
  `mesh_id`), and `Closed Green Book. by Viyan_Yeah_me - oj3R7trZ1T.glb` must
  keep loading in `demo` and `orb-rush`.
- Game physics: own one persistent `PhysicsWorld`; reset with
  `physics.reset(); physics.sync_from_world(&world);`. Gravity is positive
  downward. Do not call `renderer`/`window` creation from tests.

## Verification commands

```sh
./build_shaders.sh                 # glslc all shaders -> .spv
cargo build                        # must stay at 0 warnings
cargo test                         # all unit tests pass
timeout 4s ./target/debug/rage --game template
timeout 4s ./target/debug/rage --game demo       # book GLB loads
timeout 4s ./target/debug/rage --game orb-rush   # book GLB loads
./package.sh                       # needs cmake; checks dist/ and licenses
```

Smoke runs should reach the timeout (exit 124) with no Vulkan validation
errors. `./package.sh` writes `dist/rage-linux-wayland/`; confirm
`THIRD_PARTY_LICENSES.txt` exists there, optionally smoke-test
`dist/rage-linux-wayland/rage --game template` from `/tmp`, then remove `dist/`.

## Where things live

- `src/games/` — games; `src/games/mod.rs` registers `--game <name>`.
- `src/core/` — `Game` trait, `EngineContext`, `Time`, window/capture, paths.
- `src/scene/` — `World`, entities, `Transform`, environment, `Timer`, JSON.
- `src/physics/` — pure math (`mod.rs`) and Jolt `PhysicsWorld` (`jolt.rs`).
- `src/renderer/` — Vulkan passes, camera, config/presets, HUD, particles,
  `DebugDraw`; `src/audio/` — optional rodio audio.
- `shaders/` — GLSL sources and compiled `.spv`; `docs/` — API reference.
