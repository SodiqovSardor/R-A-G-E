# rage docs

Short, code-accurate reference for building games on the rage engine. Every
signature, default and size here was read from the current `src/` tree.

| Page | Covers |
|------|--------|
| [game-api.md](game-api.md) | `Game` trait, runner, `Camera`, `Timer`, new-game checklist |
| [scene-and-assets.md](scene-and-assets.md) | `World`, entities, `Transform`, mesh/model loading, skeletal animation/skinning, scene JSON |
| [physics.md](physics.md) | `PhysicsWorld` (Jolt 5.7), colliders, queries, constraints, math helpers |
| [rendering-and-audio.md](rendering-and-audio.md) | presets, render controls, particles, HUD, `DebugDraw`, `Audio` |
| [shaders-and-ports.md](shaders-and-ports.md) | shader rules, GPU struct sizes, capability fallbacks, packaging |
| [prototype-1-friction.md](prototype-1-friction.md) | API friction found while building MONOLITH on the frozen engine |

## Repository tree

```text
src/
  main.rs            Wayland event loop, --game selection, App runner
  core/              mod.rs (Game trait, EngineContext, path helpers)
                     time.rs (Time, fixed steps), window.rs (Wayland window, capture)
  input/             key/mouse/scroll state, mouse delta, focus-loss clearing
  scene/             entity.rs, transform.rs, world.rs (World, EnvironmentSettings, Timer)
  assets/            mesh.rs (glTF/GLB loader + skin parsing), animation.rs
                     (skeleton, clips, Animator, procedural rig), texture.rs
                     (image decode, GpuTexture)
  physics/           mod.rs (pure math helpers), jolt.rs (PhysicsWorld wrapper)
  audio/             Audio (rodio mixer, SFX cache, spatial helpers, music)
  renderer/          Vulkan context, swapchain, pipeline, buffers, camera, HUD,
                     particles, post (HDR + bloom), shadow, DebugDraw, config
  games/             mod.rs (GameChoice), demo.rs, orb_rush.rs, monolith.rs,
                     template.rs
shaders/             GLSL sources + compiled .spv files
cmake/               jolt-no-avx.cmake (SSE4.2 Jolt build toolchain)
assets/              runtime files (currently assets/models/<book>.glb)
docs/                this reference
```

## Frame pipeline

Runner order in `src/main.rs` (`WindowEvent::RedrawRequested`):

1. `ctx.time.tick()`
2. Up to `MAX_FIXED_SUBSTEPS` (5) calls to `Game::fixed_update(ctx, fixed_dt)`.
3. `Game::update(ctx)`.
4. Exit if `ctx.exit_requested`.
5. `Game::render(ctx)` (usually `ctx.renderer.draw_world(&self.world)`).
6. `ctx.input.end_frame()`, then request the next redraw.

Renderer order in `Renderer::draw_scene`:

1. Build visible draw lists (rotated world AABB frustum culling; skinned
   entities use conservative skeleton-reach spheres; opaque sort by
   static/skinned pipeline/material/mesh, blend sorted back-to-front). Build
   shadow casters.
2. **Shadow pass**: depth-only directional map, instanced batches (static
   `shadow` pipelines and skinned `shadow_skinned` pipelines with per-slot
   joint palettes).
3. **Compute particles**: simulation + compaction/indirect write (runs before
   the HDR pass so depth collision reads the previous depth state; skipped when
   GPU particles are unsupported).
4. **HDR pass**: procedural sky, then opaque / alpha-mask / alpha-blend PBR
   geometry (static `standard` or skinned `standard_skinned` pipelines, sharing
   per-frame instance and joint palette SSBOs), then additive particle
   billboards.
5. **Bloom**: downsample then upsample chain, `0..=5` mips.
6. **Swapchain pass**: fullscreen post (bloom add, exposure, ACES, inline
   post-ACES FXAA), then `DebugDraw` line overlay, then batched HUD.

GPU resources are destroyed in reverse dependency order inside `Drop` after
`device_wait_idle()`.

## Commands

```sh
# compile all shaders/*.vert, *.frag, *.comp to sibling .spv (needs glslc)
./build_shaders.sh

# debug build + tests (uses SSE4.2 Jolt build from .cargo/config.toml)
cargo build
cargo test

# run games (orb-rush is the default)
cargo run --release -- --game orb-rush
cargo run --release -- --game monolith
cargo run --release -- --game demo
cargo run --release -- --game template
cargo run                      # debug, validation layers when available

# packaged release folder (needs cmake on PATH)
./package.sh                   # -> dist/rage-linux-wayland/
```

### Jolt build lock (SSE4.2, no AVX)

`.cargo/config.toml` sets:

```toml
[env]
JOLTC_PREBUILT = "off"
CMAKE_TOOLCHAIN_FILE = { value = "cmake/jolt-no-avx.cmake", relative = true }
```

`cmake/jolt-no-avx.cmake` disables AVX, AVX2, AVX512, FMA, F16C, LZCNT and
TZCNT and enables SSE4.1/SSE4.2. `oxijolt` links Jolt/joltc statically into the
binary. `cmake` (3.20+; tested with 3.31.6) must be on `PATH` for a native Jolt
build. AVX machines can override the environment from the shell, for example:

```sh
JOLTC_PREBUILT=on cargo build --release
```

`./package.sh` checks for `cmake` early and exits with an install hint when it
is missing. It runs `./build_shaders.sh`, `cargo build --release`, then stages
`rage`, `shaders/*.spv`, `assets/` and `THIRD_PARTY_LICENSES.txt` into
`dist/rage-linux-wayland/`.
