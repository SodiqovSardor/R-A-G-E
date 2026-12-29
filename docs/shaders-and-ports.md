# Shaders, GPU layout and ports

## Shader rules (`shaders/`)

- Sources are GLSL `#version 450`, compiled with
  `glslc --target-env=vulkan1.1 <shader> -o <shader>.spv` by
  `./build_shaders.sh` (all `*.vert`, `*.frag`, `*.comp`). Missing `glslc` is
  an error; the script does not run from `build.rs`.
- Descriptor sets stay in the `0..=3` range; current shaders use sets `0` and
  `1`. Set 0 carries per-frame scene/particle/post/hud data; set 1 carries
  material maps and the particle scene depth image. Set 0 binding `3` is a
  `STORAGE_BUFFER_DYNAMIC` (vertex stage) joint palette for skinned vertex
  shaders; binding range is one slot (`128 * 64 = 8192` bytes raw) and the
  dynamic offset is `slot * align_up(8192, min_storage_buffer_offset_alignment)`.
  All `scene_set_layout` binds pass one dynamic offset (`0` for static/sky).
- Push constants are at most 128 bytes and 16-byte aligned. Current max is 64
  bytes. Sizes: standard 64, shadow 64, post 32, HUD 8, debug line 64
  (`BloomPushConstants` declares 16 bytes but the bloom layout range is 32).
- Render targets use `COLOR_ATTACHMENT | SAMPLED` or depth attachment only;
  no storage usage on render targets (`HdrTarget` comment in `post.rs`). All
  storage buffers are particle/compute SSBOs and instance SSBOs.
- Do not rely on optional `wideLines`: all graphics pipelines set
  `line_width(1.0)`. `fill_mode_non_solid` is enabled only when reported.
- The opaque/material path avoids per-pixel `discard` except the alpha-mask
  pipeline specialization (`layout(constant_id = 0) const int ALPHA_MASK`), used
  only for `mask` materials. Opaque pipelines compile `ALPHA_MASK = 0`.
- Standard shader pipeline variants: 8 material pipelines from
  `(blend, mask, double_sided)` (`standard_pipeline(blend, mask, double_sided)`),
  plus 8 skinned variants (`standard_skinned_pipeline(blend, mask,
  double_sided)` using `standard_skinned.vert` + `standard.frag`),
  shadow, shadow double-sided, `shadow_skinned`,
  `shadow_skinned_double_sided`, sky, particle draw, post, bloom
  downsample/upsample, HUD and debug line. Compute: particle sim and finalize.
- Skinned vertex shaders do linear blend skinning
  (`skin = sum(w_i * palette[joint_i])`), transform position by
  `model * skin`, and transform normals with the guarded inverse-transpose of
  the upper 3x3 of `model * skin`. `standard_skinned.vert` emits the same
  outputs as `standard.vert`, including `flat` `surface_override`
  (location 5) and `emissive_override` (location 6) so `MaterialOverride` works
  on skinned meshes and `standard.frag` is reused unchanged.
- File list: `standard.vert/.frag`, `standard_skinned.vert`,
  `shadow.vert/.frag`, `shadow_skinned.vert`, `sky.vert/.frag`,
  `particle.vert/.frag`, `particle_sim.comp`, `particle_finalize.comp`,
  `fullscreen.vert`, `bloom_downsample.frag`, `bloom_upsample.frag`,
  `post.frag`, `hud.vert/.frag`, `debug_line.vert/.frag`.

## GPU struct sizes (size assertions in tests; `Vertex` from its field layout)

| Struct | Size (bytes) | Where |
|--------|--------------|-------|
| `Vertex` | 44 | `renderer/buffers.rs` (`pos/color/normal` f32x3 + `uv` f32x2) |
| `SkinnedVertex` | 76 | `renderer/buffers.rs` (`Vertex` fields + `joints` u32x4 at 44 + `weights` f32x4 at 60) |
| `InstanceData` | 112 | `renderer/mod.rs` (`model` 64, `tint` 16, `surface_override` 16, `emissive_override` 16) |
| `PushConstants` | 64 | `renderer/mod.rs` (vertex + fragment) |
| `ShadowPushConstants` | 64 | `renderer/mod.rs` (vertex) |
| `PostPushConstants` | 32 | `renderer/mod.rs` (fragment; also bloom range) |
| `PointLightUniform` | 32 | `renderer/mod.rs` |
| `SceneUbo` | 592 | `renderer/mod.rs` |
| `HudPushConstants` | 8 | `renderer/hud.rs` |
| `HudVertex` | 32 | `renderer/hud.rs` |
| `Particle` | 64 | `renderer/particles.rs` (std430 record) |
| `ParticleUniform` | 256 | `renderer/particles.rs` (std140 block) |
| `DebugVertex` | 28 | `renderer/debug_draw.rs` |
| `DebugPushConstants` | 64 | `renderer/debug_draw.rs` |

Pipeline push-constant range constants (`renderer/pipeline.rs`):
`PUSH_CONSTANT_SIZE = 64`, `SHADOW_PUSH_CONSTANT_SIZE = 64`,
`POST_PUSH_CONSTANT_SIZE = 32`, `HUD_PUSH_CONSTANT_SIZE = 8`,
`DEBUG_PUSH_CONSTANT_SIZE = 64`. `SceneUbo` has `MAX_POINT_LIGHTS` (8)
`PointLightUniform`s; extra point lights are serialized but not rendered.
`renderer::MAX_POINT_LIGHTS = 8` is the public constant matching the shaders'.

Joint palette layout: per-slot `mat4 joint_matrices[128]` (`std430`, mat4
stride/alignment 16/64); raw slot size `MAX_JOINTS_PER_SKIN * 64 = 8192` bytes
(`MAX_JOINTS_PER_SKIN = 128`). Per-frame palette buffer holds
`MAX_SKIN_SLOTS + 1 = 33` slots (32 user + 1 identity fallback), each at an
`align_up(8192, min_storage_buffer_offset_alignment)` stride. Skinned vertex
attributes: locations `0..3` match static `Vertex`; location `4` is
`R32G32B32A32_UINT` joints, location `5` is `R32G32B32A32_SFLOAT` weights.
`MAX_FRAMES_IN_FLIGHT = 2` gives one palette buffer per parity slot.

`InstanceData` layout (`std430` in `standard.vert`, `standard_skinned.vert`,
`shadow.vert`, `shadow_skinned.vert`): `mat4
model`, `vec4 tint`, `vec4 surface_override` (`x` metallic override, `y`
roughness override, negative keeps the material value; `z` emissive override
flag; `w` unused), `vec4 emissive_override` (linear HDR rgb). `standard.vert`
passes `surface_override`/`emissive_override` with `flat` outputs at locations
5 and 6; `standard.frag` applies them after material texture sampling. Both
vertex shaders declare the full 112-byte struct so instance strides match.
Un-overridden entities write `[-1, -1, 0, 0]` / `[0, 0, 0, 0]`.

## Capability checks and fallbacks

- Physical device selection requires a queue family with `GRAPHICS` and
  present support. It prefers a family that also has `COMPUTE`; otherwise it
  uses graphics+present and sets `queue_supports_compute = false`.
- `VulkanContext` exposes `queue_supports_compute`, `sampler_anisotropy_supported`,
  `max_anisotropy`, `limits: DeviceLimits` (`min_uniform_buffer_offset_alignment`,
  `min_storage_buffer_offset_alignment`, `max_compute_work_group_invocations`,
  `max_compute_work_group_count[3]`, `max_per_stage_descriptor_storage_buffers`,
  `max_storage_buffer_range`) and `optional_features: OptionalFeatures`.
- `OptionalFeatures` (`sampler_anisotropy`, `fill_mode_non_solid`, `depth_clamp`,
  `draw_indirect_first_instance`) are enabled only when reported by
  `get_physical_device_features`.
- Depth format order: `D32_SFLOAT`, `D24_UNORM_S8_UINT`, `D16_UNORM`. Requires
  `DEPTH_STENCIL_ATTACHMENT` (and `SAMPLED_IMAGE` for shadow reads); falls back
  to the first attachment-capable format, else `D32_SFLOAT`.
- HDR color format order: `R16G16B16A16_SFLOAT`, `R32G32B32A32_SFLOAT`,
  `R16G16B16A16_UNORM`, `R8G8B8A8_UNORM`. Requires
  `COLOR_ATTACHMENT | SAMPLED_IMAGE`; reports `linear_filter` for bloom
  samplers (nearest fallback without it).
- Swapchain format preference: `B8G8R8A8_SRGB`, `R8G8B8A8_SRGB`, any sRGB
  format, else the first reported; empty list defaults to `B8G8R8A8_SRGB`.
- Swapchain image count is clamped with `clamp_image_count(min, max, wanted)`
  (`max == 0` means unbounded). Present mode prefers `MAILBOX`, then `FIFO`,
  then the first reported (empty defaults to `FIFO`). Composite alpha prefers
  `OPAQUE`, `PRE_MULTIPLIED`, `POST_MULTIPLIED`, `INHERIT`.
- Compute particles require `config.use_compute_particles`,
  `queue_supports_compute`, `max_per_stage_descriptor_storage_buffers >= 2`,
  `max_compute_work_group_invocations >= 1`, `max_compute_work_group_count[0] > 0`
  and state buffer bytes `<= max_storage_buffer_range`; otherwise the particle
  system is constructed disabled.
- Validation layers (`VK_LAYER_KHRONOS_validation`) are requested in debug
  builds when available and skipped with a warning otherwise.

## Surface-dependent recreate seam

`Renderer::resize(width, height)` sets `window_size`, ignores zero extents,
updates camera aspect, then calls `recreate_surface_dependent()`.

- `destroy_surface_dependent()`: after `device_wait_idle()`, destroys
  `render_finished` semaphores, bloom chains, HDR targets and the swapchain.
- `recreate_surface_dependent()`: recreates the swapchain, one
  `render_finished` semaphore per swapchain image (kept as
  `Vec<vk::Semaphore>`), per-parity `HdrTarget` and `BloomChain`, updates post
  descriptor sets and particle depth views, calls
  `particles.notify_surface_recreated()`, and invalidates
  `depth_collision_valid`.
- `MAX_FRAMES_IN_FLIGHT = 2` is fixed; frames hold per-parity scene UBO,
  instance/vertex buffers and semaphores/fences. `Renderer::Drop` waits idle,
  saves the pipeline cache, then destroys resources in reverse dependency order
  (surface-dependent targets, shadow targets, particles, frame resources,
  meshes, font, textures, staging, sampler, pipeline, descriptor pool, command
  pool).

## Packaging and licenses

`./package.sh` stages:

```text
dist/rage-linux-wayland/
  rage
  shaders/*.spv
  assets/...
  THIRD_PARTY_LICENSES.txt
```

The script requires `cmake`, runs `./build_shaders.sh` and
`cargo build --release`, and copies the license file. Jolt and joltc are linked
statically (no extra Jolt `.so`); the only extra non-system runtime library is
`libstdc++`. `THIRD_PARTY_LICENSES.txt` is generated from `Cargo.lock` plus
installed crate metadata/license files: all locked crates, `oxijolt`
2.0.1+jolt-5.7.0 (MIT OR Apache-2.0), Jolt Physics 5.7 / joltc (MIT,
Copyright 2021 Jorrit Rouwe), and Symphonia crates (MPL-2.0, with the
source-availability note). It includes MIT and Apache-2.0 license texts.

Loose files on disk (not an archive or embedded bundle): the packaged binary
looks next to the working directory, then the executable directory, then the
build manifest directory for assets and shaders.

## Known limitations

- Linux/Wayland only; there is no X11 fallback.
- Loose files on disk; no asset packing or embedding layer yet.
- Skeletal animation supports up to `MAX_JOINTS_PER_SKIN = 128` joints per
  skin, 32 user skin palette slots + 1 identity slot, and one influence set
  (`JOINTS_0`/`WEIGHTS_0`, 4 weights per vertex). Morph targets, IK, state
  machines, root motion helpers and multi-set (`JOINTS_1`) skinning are not
  implemented. Skins above the joint cap are clamped with a warning.
- The repository ships no audio files (`assets/` currently has the book model
  only). Audio calls for missing files warn and return `false`; real playback
  needs user-supplied files in `assets/audio/`.
- No editor, GUI framework or ECS dependency; worlds are vector-backed.
