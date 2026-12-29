# Rendering, HUD, particles, DebugDraw and audio

## Render settings

`RenderConfig` (`src/renderer/config.rs`) fields:

| Field | Default (`Balanced`) | Range / note |
|-------|----------------------|--------------|
| `preset` | `RenderPreset::Balanced` | Last applied tier |
| `shadow_resolution` | `2048` | 0 = off, else clamped `256..=4096` |
| `bloom_mip_count` | `4` | `0..=5`; 0 = off |
| `max_particles` | `65_536` | Clamped `1..=1_048_576` |
| `use_compute_particles` | `true` | False forces CPU/no particles |
| `depth_collision_enabled` | `true` | Needs a valid scene depth image |
| `fxaa_enabled` | `true` | Combined with `environment.fxaa_enabled` |

`RenderConfig::sanitized()` clamps the fields above. `RenderConfig::default()`
equals `RenderPreset::Balanced.render_config()`.

`RenderPreset` (`label()` -> `"LOW"`, `"BALANCED"`, `"ULTRA"`; `next()` cycles
Low -> Balanced -> Ultra -> Low):

| Preset | shadow | bloom mips | max particles | depth collision | FXAA |
|--------|--------|------------|---------------|-----------------|------|
| `Low` | 1024 | 2 | 16,384 | false | false |
| `Balanced` | 2048 | 4 | 65,536 | true | true |
| `Ultra` | 4096 | 5 | 131,072 | true | true |

All presets keep `use_compute_particles: true`.

`EnvironmentSettings` (`src/scene/world.rs`) fields/defaults:

| Field | Default | Serde |
|-------|---------|-------|
| `clear_color` | `[0.06, 0.08, 0.14, 1.0]` | required |
| `ambient_color` | `(0.22, 0.26, 0.34)` | required |
| `ambient_ground_factor` | `0.35` | required |
| `sun_direction` | `normalize(0.45, 0.80, 0.35)` | required |
| `sun_color` | `(1.0, 0.95, 0.85)` | required |
| `sun_intensity` | `1.1` | required |
| `fog_enabled` | `false` | required |
| `fog_color` | `(0.06, 0.08, 0.14)` | required |
| `fog_start` / `fog_end` | `14.0` / `46.0` | required |
| `gravity` | `9.8` | required |
| `shadow_resolution` | `2048` | default |
| `bloom_mip_count` | `4` | default |
| `exposure` | `1.0` | default |
| `fxaa_enabled` | `true` | default |

Effective values per frame: hotkey override first, then an explicit scene value
that differs from `EnvironmentSettings::default()`, then the active preset.
`fxaa = fxaa_override.unwrap_or(config.fxaa_enabled && environment.fxaa_enabled)`.
`exposure` is used when finite and `> 0`, clamped to `<= 16.0`, else `1.0`.
Presets apply when `apply_render_preset` / `cycle_render_preset` is called, not
every frame.

## Renderer controls (`src/renderer/mod.rs`)

| Method | Signature | Effect |
|--------|-----------|--------|
| `apply_render_preset` | `fn apply_render_preset(&mut self, preset: RenderPreset)` | Applies tier, resizes active particle limits, clears shadow/bloom/FXAA overrides |
| `cycle_render_preset` | `fn cycle_render_preset(&mut self) -> RenderPreset` | Next tier and apply |
| `render_preset` | `fn render_preset(&self) -> RenderPreset` | Active tier |
| `render_config` / `render_config_mut` | `fn render_config(&self) -> RenderConfig` / `fn render_config_mut(&mut self) -> &mut RenderConfig` | Read/write config |
| `fxaa_enabled` | `fn fxaa_enabled(&self) -> bool` | Last effective telemetry value |
| `set_fxaa_enabled` | `fn set_fxaa_enabled(&mut self, enabled: bool)` | Sets FXAA override |
| `toggle_fxaa` | `fn toggle_fxaa(&mut self)` | Flips current effective FXAA |
| `toggle_bloom` | `fn toggle_bloom(&mut self)` | Override 0 mips or default 4 mips |
| `cycle_shadow_resolution` | `fn cycle_shadow_resolution(&mut self)` | Override 2048 -> 4096 -> off -> 2048 |
| `set_shadow_resolution` | `fn set_shadow_resolution(&mut self, resolution: Option<u32>)` | `None` clears override; 0 off; else `256..=4096` |
| `telemetry` | `fn telemetry(&self) -> Telemetry` | Live frame stats copy |
| `window_size` | `fn window_size(&self) -> (u32, u32)` | Current render target size |
| `resize` | `fn resize(&mut self, width: u32, height: u32)` | Recreates surface-dependent resources; `0` extents ignored |
| `draw_world` | `fn draw_world(&mut self, world: &World)` | Draws world entities, environment, point lights |
| `draw_frame` | `fn draw_frame(&mut self, entities: &[Entity])` | Draws entities with default environment and no lights |
| `toggle_instanced_stress_field` / `stress_field_enabled` | `fn ... -> bool` | 5120-instance shadowed cube stress test (`INSTANCE_STRESS_COUNT`) |

High-level passes: directional shadow map (texel-snapped orthographic, 9-tap
rotated Poisson PCF, radius 1.5 texels), procedural sky + analytic sky-IBL
specular in `standard.frag`, PBR with metallic/roughness/normal/emissive/
occlusion maps and unlit support, HDR target (linear filtering reported for
bloom), bloom chain, ACES tone mapping with inline FXAA in `post.frag`, then
`DebugDraw` and HUD on the swapchain pass. Opaque draws sort by
(static/skinned, pipeline, material, mesh); alpha-blend draws sort
back-to-front.

## Skeletal skinning path

Static/instanced meshes keep the lean `Vertex` layout, device-local buffers,
instancing and `standard`/`shadow` pipelines; no skinning branch is present in
`standard.vert`. Skinned meshes use a dedicated `SkinnedVertex` layout, the
`standard_skinned` (8 material variants) and `shadow_skinned`/
`shadow_skinned_double_sided` pipelines, and a per-frame host-visible joint
palette SSBO. `MAX_SKIN_SLOTS = 32` user slots plus one reserved identity slot
handle unbound/fallback skinned draws (`renderer::MAX_SKIN_SLOTS`).

Game API:

```rust
pub fn register_skinned_mesh(&mut self, data: &SkinnedMeshData, skin_radius: f32) -> Result<usize, String>
pub fn update_skin_palette(&mut self, slot: usize, joint_matrices: &[Mat4])
pub fn mesh_rig(&self, mesh_id: usize) -> Option<&SkinnedRigData>
```

Typical use: register or load a skinned mesh, spawn an `Entity` with
`.with_skin_slot(slot)`, and each frame call
`renderer.update_skin_palette(slot, animator.joint_matrices())`. Skinned draws
are batched by `(skinned, pipeline, material, mesh, slot)` in both the shadow
and HDR passes; the palette slot is selected with a dynamic SSBO offset aligned
to `min_storage_buffer_offset_alignment`. Frustum and shadow-caster culling for
skinned entities uses a conservative sphere padded by `skin_radius` (from the
skeleton reach) so swinging limbs never pop out of view.

## Particles

`Renderer` wrappers:

```rust
pub fn emit_particle_burst(&mut self, position: Vec3, count: u32, color: [f32; 4], speed: f32, life: f32)
pub fn set_particle_emitter(&mut self, emitter: Option<Emitter>)
pub fn particles_mut(&mut self) -> &mut ParticleSystem
```

`ParticleSystem` public API: `is_enabled()`, `active_capacity()`,
`set_render_limits(capacity: u32, depth_collision_enabled: bool)` (clamps to
allocated storage), `set_emitter(Option<Emitter>)`, `emit_burst(position,
count, color, speed, life)`, `alive_readback(slot_index)`,
`depth_frame_valid()`, `workgroup_size()`, `dispatch_groups()`,
`indirect_buffer`, `descriptor_sets`, `update_depth_view`,
`notify_surface_recreated`.

GPU storage is allocated once for `max(Ultra.max_particles, config.max_particles)`
(currently 131,072). Runtime presets call `set_render_limits` without
reallocating. At most `PARTICLE_MAX_SPAWN_PER_FRAME = 4096` spawns per frame;
burst counts are clipped to active capacity and pending room. Workgroup size is
`min(256, max_compute_work_group_invocations).min(1024)`. GPU particles need
`config.use_compute_particles`, a compute-capable queue, at least 2 storage
buffers per stage, workgroup limits and a storage range that fits the state
buffer. Otherwise they are disabled and emit calls are safe no-ops.

`Emitter` fields/defaults: `position (0, 1, 0)`, `color [2.5, 1.2, 0.4, 1.0]`,
`emission_rate 60.0`, `speed 3.0`, `life 1.2`, `size 0.12`.

Depth collision fallback: enabled only when `depth_collision_enabled`, the depth
image is valid and resolution is non-zero. After a surface recreate,
`notify_surface_recreated` clears the per-frame-slot validity flags, so each
frame slot skips depth collision for its first frame with the new depth image
(particles otherwise use floor/bounds collision).

`Telemetry` fields: `draw_calls: u32`, `culled_entities: u32`,
`triangles: u64`, `particle_capacity: u32`, `particles_alive: u32`,
`shadow_resolution: u32`, `bloom_mips: u32`, `exposure: f32`,
`gpu_particles_enabled: bool`, `fxaa_enabled: bool`, `hdr_format: vk::Format`.
Alive counts come from the previous frame's mapped readback for the same parity
slot (non-stalling, no GPU wait).

## HUD (`src/renderer/hud.rs`)

Constants: `ATLAS_COLS = 16`, `ATLAS_ROWS = 6`, `CELL_SIZE = 8`,
`ATLAS_WIDTH = 128`, `ATLAS_HEIGHT = 48`, `WHITE_CELL_INDEX = 95`,
`FONT_FIRST_CHAR = 32`, `FONT_LAST_CHAR = 126`, `MAX_HUD_QUADS = 4096`,
`VERTICES_PER_QUAD = 6`. The atlas is a procedural 8x8-cell bitmap with 5x7
ASCII glyphs 32..=126 and a solid white cell. It is uploaded with nearest
filtering and clamp-to-edge.

Access with `ctx.renderer.hud_mut()` (and `hud()` for reads). API:

```rust
pub fn new() -> Self
pub fn clear(&mut self)
pub fn vertices(&self) -> &[HudVertex]
pub fn quad_count(&self) -> usize
pub fn overflowed(&self) -> bool
pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4])
pub fn rect_outline(&mut self, x: f32, y: f32, w: f32, h: f32, thickness: f32, color: [f32; 4])
pub fn bar(&mut self, x: f32, y: f32, w: f32, h: f32, fill_ratio: f32, bg_color: [f32; 4], fill_color: [f32; 4])
pub fn crosshair(&mut self, screen_w: f32, screen_h: f32, size: f32, gap: f32, thickness: f32, color: [f32; 4])
pub fn text(&mut self, x: f32, y: f32, scale: f32, color: [f32; 4], text: &str)
pub fn text_shadow(&mut self, x: f32, y: f32, scale: f32, color: [f32; 4], text: &str)
pub fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, fill_color: [f32; 4], outline_color: [f32; 4])
pub fn text_centered(&mut self, screen_w: f32, y: f32, scale: f32, color: [f32; 4], text: &str)
pub fn text_shadow_centered(&mut self, screen_w: f32, y: f32, scale: f32, color: [f32; 4], text: &str)
pub fn measure_text(&self, scale: f32, text: &str) -> (f32, f32)
```

Coordinates are screen pixels, top-left origin, Y down. Unknown chars render as
`?`; `\n` starts a new line. Text draws one quad per non-space glyph; spaces
advance the cursor. Quads past 4096 are dropped and set `overflowed()`.
`text_shadow` draws a black 0.7-alpha copy offset by `max(scale, 1.0)` then the
colored text. `panel` draws a translucent fill rect plus a crisp 1 px outline
(5 quads). `text_centered` / `text_shadow_centered` center text horizontally in
`screen_w` using `measure_text`. The HUD is drawn in the swapchain pass after
tone mapping/FXAA and after `DebugDraw`, so it stays sharp and untonemapped.

## DebugDraw (`src/renderer/debug_draw.rs`)

Constants: `MAX_DEBUG_LINES = 16_384`, `MAX_DEBUG_VERTICES = 32_768`.
Color legend: static `[0.58, 0.62, 0.68, 0.42]` (grey), sleeping dynamic
`[0.32, 0.95, 0.42, 0.85]` (green), active dynamic
`[1.0, 0.56, 0.18, 0.92]` (orange), trigger
`[0.25, 0.88, 1.0, 0.72]` (cyan).

Access with `ctx.renderer.debug_draw_mut()`. API:

```rust
pub fn new() -> Self
pub fn clear(&mut self)
pub fn vertices(&self) -> &[DebugVertex]
pub fn line_count(&self) -> usize
pub fn is_empty(&self) -> bool
pub fn overflowed(&self) -> bool
pub fn line(&mut self, start: Vec3, end: Vec3, color: [f32; 4])
pub fn wire_box(&mut self, center: Vec3, half_extents: Vec3, rotation: Quat, color: [f32; 4])
pub fn wire_sphere(&mut self, center: Vec3, radius: f32, color: [f32; 4])
pub fn wire_capsule(&mut self, center: Vec3, half_height: f32, radius: f32, rotation: Quat, color: [f32; 4])
pub fn wire_ray(&mut self, origin: Vec3, direction: Vec3, length: f32, color: [f32; 4])
pub fn draw_physics_world(&mut self, world: &World, physics: &PhysicsWorld)
pub fn draw_skeleton(&mut self, animator: &Animator, model: Mat4, color: [f32; 4])
```

`draw_physics_world` draws every collider registered in Jolt, using the colors
above and rotation/scale-aware wires. `draw_skeleton` draws parent->child bone
lines plus a tiny three-axis cross at every joint, transformed by the entity
`model` matrix (enable the demo's `F3` DebugDraw with `F6` skinned figure ON).
The renderer uploads and draws once per
frame in the swapchain pass after post and before HUD: `LINE_LIST`, depth test
off, alpha blending on, `line_width = 1.0` (no `wideLines` dependency). When
empty, it uploads and draws nothing. Overflow drops extra lines and sets
`overflowed()`.

## Audio (`src/audio/mod.rs`)

Optional rodio mixer. Missing audio devices, files or decoders log warnings and
return `false`/no-op; they never panic. Defaults: master 1.0, music 0.7, SFX 0.9,
not muted.

```rust
pub fn new() -> Self
pub fn is_available(&self) -> bool
pub fn is_music_playing(&self) -> bool
pub fn current_music_path(&self) -> Option<&str>
pub fn master_volume(&self) -> f32
pub fn set_master_volume(&mut self, volume: f32)   // finite clamped 0..=2, else 0
pub fn set_music_volume(&mut self, volume: f32)
pub fn set_sfx_volume(&mut self, volume: f32)
pub fn is_muted(&self) -> bool
pub fn toggle_mute(&mut self) -> bool
pub fn preload_sfx(&mut self, relative_path: &str) -> bool
pub fn preload_sfx_optional(&mut self, relative_path: &str) -> bool
pub fn spatial_params(source_pos: Vec3, listener_pos: Vec3, listener_right: Vec3, ref_distance: f32, max_distance: f32) -> (f32, f32)
pub fn play_sfx(&mut self, path: impl AsRef<Path>, volume: f32) -> bool
pub fn play_sfx_at(
    &mut self, path: impl AsRef<Path>, volume: f32,
    source_pos: Vec3, listener_pos: Vec3, listener_right: Vec3,
    ref_distance: f32, max_distance: f32,
) -> bool
pub fn play_sfx_varied(
    &mut self, path: impl AsRef<Path>, volume: f32,
    cooldown_key: Option<&str>, cooldown_secs: f32, pitch_variation: f32,
) -> bool
pub fn play_music(&mut self, path: impl AsRef<Path>, volume: f32, looped: bool) -> bool
pub fn stop_music(&mut self)
```

- `preload_sfx` caches raw bytes by resolved asset path; `play_sfx*` use the
  cache and otherwise read and cache on demand. Relative paths resolve through
  `core::asset_path`.
- `preload_sfx_optional` checks `core::asset_exists` first and returns `false`
  silently for a missing optional file (no warning, no cache entry); existing
  files are cached like `preload_sfx`.
- Per-entity PBR overrides (`Entity::material_override`) ride on `InstanceData`
  (`surface_override` / `emissive_override`); un-overridden entities use the
  mesh material with zero extra draw calls. `renderer::MAX_POINT_LIGHTS = 8` is
  the point-light cap per frame.
- `spatial_params` returns `(gain, pan)`: gain is `0..=1` with inverse-distance
  rolloff clamped at 1, smooth far fade to zero at `max_distance`, and
  `(1.0, 0.0)` at zero distance; pan is `-1..=1` (`-1` left, `+1` right) from
  the offset dot normalized `listener_right`. Invalid inputs return
  `(0.0, 0.0)`; bad `ref_distance` falls back to 1.0, bad `max_distance` to
  `ref_distance * 100`.
- `play_sfx_at` computes `spatial_params`, returns `false` when gain `<= 1e-4`,
  and plays with `volume * gain`. Panning uses rodio 0.23's
  `ChannelVolume` mixer with equal-power left/right gains (`cos`/`sin` of
  `(pan + 1) * PI/4`); it does not use rodio's `Spatial` source, so distance
  attenuation is not applied twice.
- `play_sfx_varied` enforces an optional per-key cooldown (`Some(key)`;
  `None = always play`; cooldown map clears above 128 keys), adds deterministic
  pitch variation from an incrementing counter: `step = ((n * 37 % 101) / 100)
  * 2 - 1`, pitch = `1 + step * clamp(abs(variation), 0, 0.25)`. Final playback
  pitch is clamped `0.25..=4.0`.
- Mute: music volume becomes 0; SFX playback returns `true` early without
  queueing sound. Final SFX gain is `volume.max(0) * sfx_volume * master_volume`
  and is skipped if non-finite or `<= 0`.
- Music: `play_music` stops current music, clamps volume `0..=2`, loops with
  `Decoder::new_looped` when `looped`, and stores the path. `stop_music` stops
  and clears the path. `Drop` stops music.
