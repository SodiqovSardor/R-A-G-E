# Scene and assets

## `World` (`src/scene/world.rs`)

Fields: `entities: Vec<Entity>`, `environment: EnvironmentSettings`,
`point_lights: Vec<PointLight>`, `phase: GamePhase`.

| Method | Signature / behavior |
|--------|----------------------|
| `new` / `Default` | Empty world, default environment, phase `Playing`, next id 1 |
| `spawn` | `fn spawn(&mut self, transform: Transform, mesh_id: usize) -> usize` returns index |
| `spawn_entity` | `fn spawn_entity(&mut self, entity: Entity) -> usize` assigns a fresh `EntityId` |
| `despawn` | `fn despawn(&mut self, id: EntityId) -> bool` |
| `clear` | Clears entities and point lights |
| `entity` / `entity_mut` | Indexed `Option<&Entity>` / `Option<&mut Entity>` |
| `entity_by_id` / `entity_by_id_mut` | Lookup by monotonic `EntityId` |
| `find_by_name` / `find_by_tag` | First matching entity index |
| `entities` / `entities_mut` | Slice access |
| `add_point_light` | Pushes a `PointLight`, returns index (renderer uploads first 8) |
| `set_phase` / `is_playing` | Phase control; only `Playing` updates world animations |
| `update` | `fn update(&mut self, dt: f32) -> Vec<EntityId>` advances spin and lifetimes while playing; returns ids expired this call |
| `to_scene_data` / `to_scene_data_with` | Serialize; `_with` maps `mesh_id` to key |
| `from_scene_data` / `from_scene_data_with` | Deserialize; `_with` resolves non-builtin keys |
| `save_scene` / `save_scene_with` | Write JSON, creating parent directories |
| `load_scene` / `load_scene_with` | Read JSON and resolve mesh keys |

`update(dt)`: returns an empty vec unless `is_playing()`. Adds `entity.spin * dt`
to Euler `rotation`, subtracts `dt` from `lifetime`, removes entities whose
lifetime reached 0, and returns their `EntityId`s. Call `sync_from_world`/`step`
so Jolt drops despawned bodies, or use `physics::despawn_entity` for an
immediate one-call despawn + unregister.

`EntityId(pub u64)` is monotonic and never reused. `World::new()` starts at 1;
`Entity::new` starts with `EntityId(0)` and `spawn_entity` replaces it.

`Entity` fields: `id: EntityId`, `name: String`, `tag: String`,
`transform: Transform`, `mesh_id: usize`, `tint: [f32; 4]`, `visible: bool`,
`spin: Vec3`, `collider: Option<Collider>`, `velocity: Vec3`,
`angular_velocity: Vec3`, `restitution: f32`, `lifetime: Option<f32>`,
`material_override: Option<MaterialOverride>`, `skin_slot: Option<usize>`
(renderer skin palette slot; `None` keeps the static instanced path).

`MaterialOverride` fields (all `Option`, default `None`): `metallic: Option<f32>`
(`0..=1`), `roughness: Option<f32>` (`0..=1`/min 0.04 in shader),
`emissive: Option<[f32; 3]>` (linear HDR RGB replacing material emissive).
`None` fields keep the mesh material. Un-overridden entities render exactly like
before with no extra draw calls.

Builder methods on `Entity` (`Entity::new(transform, mesh_id)` starts with empty
name/tag, white tint, visible, no collider/velocity/lifetime):

```rust
.with_name(impl Into<String>)
.with_tag(impl Into<String>)
.with_tint([f32; 4])
.with_spin(Vec3)
.with_visible(bool)
.with_collider(Collider)
.with_velocity(Vec3)
.with_angular_velocity(Vec3)
.with_restitution(f32)
.with_lifetime(Option<f32>)
.with_material_override(MaterialOverride)
.with_skin_slot(usize)
```

`EntityData` (serialized form) defaults: `name = ""`, `tag = ""`,
`transform` required, `mesh_key = ""`, `tint = [1, 1, 1, 1]`, `visible = true`,
`spin = [0, 0, 0]`, `collider = None`, `velocity = [0, 0, 0]`,
`angular_velocity = [0, 0, 0]`, `restitution = 0.0`, `lifetime = None`,
`material_override = None`, `skin_slot = None`. Legacy `mesh_id` is accepted on read
(`legacy_mesh_id`) and never written.
`effective_mesh_key()` returns `mesh_key` if non-empty, else the legacy
`mesh_id` mapped through `builtin_mesh_key`, else `builtin:cube`.

## `Transform` (`src/scene/transform.rs`)

Fields: `position: Vec3` (default 0), `rotation: Vec3` (Euler XYZ radians,
default 0), `scale: Vec3` (default 1), `orientation: Option<Quat>` (serde
default `None`).

| Method | Signature | Notes |
|--------|-----------|-------|
| `from_position` | `fn from_position(position: Vec3) -> Self` | Default rotation/scale |
| `from_translation_rotation_scale` | `fn from_translation_rotation_scale(position: Vec3, rotation: Vec3, scale: Vec3) -> Self` | `orientation = None` |
| `euler_quat` | `fn euler_quat(&self) -> Quat` | `EulerRot::XYZ`, normalized or identity |
| `rotation_quat` | `fn rotation_quat(&self) -> Quat` | Uses valid `orientation`, else Euler |
| `set_orientation` | `fn set_orientation(&mut self, quat: Quat) -> bool` | Rejects non-finite/zero; stores normalized quat and syncs Euler |
| `model_matrix` | `fn model_matrix(&self) -> Mat4` | Scale * rotation quat * translation |
| `forward` | `fn forward(&self) -> Vec3` | `rotation_quat() * -Z` |
| `transform_bounds` | `fn transform_bounds(&self, min: Vec3, max: Vec3) -> (Vec3, Vec3)` | Transforms 8 corners with `model_matrix`; used for rotated culling |

Physics writes quaternion poses through `set_orientation`, so rendering and
culling follow `orientation` when present.

## Meshes and models

Built-in mesh keys: `builtin:cube` (id 0, `CUBE_MESH`), `builtin:sphere` (id 1,
`SPHERE_MESH`), `builtin:plane` (id 2, `PLANE_MESH`). Constants and helpers live
in `src/scene/entity.rs`: `MESH_KEY_CUBE`, `MESH_KEY_SPHERE`, `MESH_KEY_PLANE`,
`builtin_mesh_key(usize) -> Option<&'static str>`,
`builtin_mesh_id(&str) -> Option<usize>`.

`Renderer` model API:

| Method | Signature | Notes |
|--------|-----------|-------|
| `load_model` | `fn load_model(&mut self, relative_path: &str) -> Result<usize, String>` | Normalizes key, caches by key, returns first mesh id; all mesh ids are grouped under the key |
| `load_model_meshes` | `fn load_model_meshes(&mut self, relative_path: &str) -> Result<Vec<usize>, String>` | Loads/caches and returns every mesh id |
| `model_local_bounds` | `fn model_local_bounds(&self, relative_path: &str) -> Option<(Vec3, Vec3)>` | Local AABB `(min, max)` |
| `mesh_key` | `fn mesh_key(&self, mesh_id: usize) -> Option<&str>` | Model/normalized key for a mesh id |
| `resolve_mesh_key` | `fn resolve_mesh_key(&mut self, mesh_key: &str) -> Option<usize>` | Cached model key or `load_model`; `builtin:` keys return `None` |
| `register_skinned_mesh` | `fn register_skinned_mesh(&mut self, data: &SkinnedMeshData, skin_radius: f32) -> Result<usize, String>` | Uploads a dedicated skinned vertex buffer (default material), returns mesh id |
| `update_skin_palette` | `fn update_skin_palette(&mut self, slot: usize, joint_matrices: &[Mat4])` | Copies a mesh-local joint palette into user slot `0..MAX_SKIN_SLOTS`; out-of-range slots warn once; padded/truncated to `MAX_JOINTS_PER_SKIN`, non-finite -> identity |
| `mesh_rig` | `fn mesh_rig(&self, mesh_id: usize) -> Option<&SkinnedRigData>` | Skeleton + clips parsed for a glTF skinned mesh (`None` for static/procedural meshes) |

Model loader (`src/assets/mesh.rs`): `normalize_model_key(&str) -> String`
(strips `assets/`, backslashes, absolute asset root), `find_model_file(dir)`
(sorted first `.glb`, else `.gltf`, else `None`), `load_gltf_asset(&str) ->
Result<LoadedAsset, String>`, and compatibility `load_gltf_mesh`. Loaded data
keeps node transforms, normals, 0..=1 UVs, vertex colors, PBR factors and
base-color/normal/metallic-roughness/emissive/occlusion maps, unlit and alpha
modes. Missing/non-triangle primitives warn and are skipped.

`LoadedMesh` has `skinned: Option<LoadedSkinnedMesh>` (`mesh: SkinnedMeshData`,
`skeleton: Skeleton`, `clips: Vec<AnimationClip>`, `skin_radius: f32`).
`load_gltf_asset` parses the full node parent/child tree, glTF `skins`
(`joints` + `inverseBindMatrices`, default identity when missing), and
`animations` (`Translation`, `Rotation`, `Scale` channels with `Step`, `Linear`
and `CubicSpline`). Primitives whose node has a skin and which carry `JOINTS_0`
+ `WEIGHTS_0` (`u8`/`u16` joint indices, normalized `u8`/`u16`/`f32` weights)
become skinned meshes; vertices stay in mesh-local bind space (no node world
baking) and weights are re-normalized per vertex with a joint-0 weight-1
fallback for zero sums. Invalid joint indices clamp to 0; skins above
`MAX_JOINTS_PER_SKIN` (128) warn and truncate. Unskinned primitives use the
existing static path unchanged. `load_model` uploads skinned primitives to the
skinned vertex buffer and stores their rig in `Renderer::mesh_rig`.

## Skeletal animation (`src/assets/animation.rs`)

Pure-CPU pose evaluation and blending. `MAX_JOINTS_PER_SKIN = 128`.

- `Joint { name, parent: Option<usize>, rest: JointPose { translation,
  rotation, scale }, inverse_bind: Mat4 }`; `Skeleton { joints, children }`
  with `new`, `joint_count`, `parent`, `children_of`, `rest_poses`,
  `local_to_global(&[JointPose]) -> Vec<Mat4>` and `skin_palette(&[JointPose])
  -> Vec<Mat4>` (`global_joint * inverse_bind`, mesh-local). Invalid parents
  become roots; cycles are guarded.
- `Vec3Track` / `QuatTrack` store sorted finite keyframes, optional cubic
  in/out tangents, and `Interpolation::{Step, Linear, CubicSpline}`. glTF cubic
  tracks store `[in_tangent, value, out_tangent]` triplets; tangent terms scale
  by the segment duration `td = t_{k+1} - t_k` per glTF 2.0 Appendix C. Rotation
  linear blends use shortest-path `Quat::slerp`; results normalize safely.
  Tracks with <2 keyframes return a constant value; missing tangents fall back
  to linear.
- `AnimationClip { name, duration, translation_tracks, rotation_tracks,
  scale_tracks }` with `new`, `add_translation`/`add_rotation`/`add_scale`,
  `recompute_duration`, `sample(&Skeleton, time) -> Vec<JointPose>`.
- `Animator::new(skeleton, clips)` + `play(clip_index, looping)`,
  `crossfade(clip_index, duration, looping)` (linear translation/scale,
  shortest-path slerp rotation; <=0/NaN duration switches immediately),
  `set_speed`, `set_paused`, `update(dt)` (negative/NaN ignored, dt clamped to
  `0..=4.0` seconds), `joint_matrices() -> &[Mat4]`,
  `joint_world_positions(model) -> Vec<Vec3>`,
  `bone_world_matrix(joint_index, model) -> Option<Mat4>` (socket attachment),
  `skeleton()`, `clips()`, `current_clip()`, `clip_time()`, `is_looping()`,
  `is_paused()`, `speed()`. Empty clips / missing poses / invalid indices fall
  back safely.
- `procedural_rig() -> ProceduralRig { mesh, skeleton, clips, skin_radius }`
  builds a 3-bone waving/bobbing figure (torso -> upper arm -> forearm, 72
  vertices, 2-second looping `wave_bob` clip) with no asset files, used by the
  demo (`F6`) and tests. `compute_skin_radius(&Skeleton, &[SkinnedVertex]) ->
  f32` gives a conservative mesh-local radius covering animated limbs.
- `SkinnedRigData { skeleton, clips, skin_radius }` is the bundle returned by
  `Renderer::mesh_rig`.

At startup `Renderer::new` calls `load_default_model()`, which scans
`assets/models/`, loads the discovered file, and sets `has_model()`,
`model_mesh_ids()`, `model_scale()` (1.5 / largest extent) and `model_base_y()`
(grounded at y = -1). `demo` and `orb-rush` load
`Closed Green Book. by Viyan_Yeah_me - oj3R7trZ1T.glb` this way or by explicit
key. If an unknown mesh key fails to resolve during scene load, `World` logs a
warning and falls back to `builtin:cube`.

## Path helpers (`src/core/mod.rs`)

| Function | Behavior |
|----------|----------|
| `resolve_asset_path(relative, cwd, exe_dir, manifest_dir) -> PathBuf` | Absolute returned as-is. Relative checked as `<root>/assets/<rel>` (or `<root>/<rel>` if it already starts with `assets`) in order cwd, exe dir, then manifest default |
| `asset_path(relative: &str) -> PathBuf` | `resolve_asset_path` with current dir, exe dir, `CARGO_MANIFEST_DIR` |
| `shader_path(file_name: &str) -> PathBuf` | Checks cwd `shaders/`, exe `shaders/`, then manifest `shaders/` |
| `asset_exists(relative: &str) -> bool` | Quiet check through `asset_path` (`is_file()`) |
| `read_asset_bytes(relative_path: &str) -> Result<Vec<u8>, String>` | Reads through `asset_path` |
| `read_shader_bytes(relative_path: &str) -> Result<Vec<u8>, String>` | Reads compiled `.spv` through `shader_path` |
| `cache_path_in(filename, xdg_cache_home, local_app_data, home, fallback_dir) -> PathBuf` | Pure precedence helper: `XDG_CACHE_HOME`, `LOCALAPPDATA`, `HOME/.cache`, `<fallback_dir>/.cache`; empty env values skipped |
| `cache_path(filename: &str) -> PathBuf` | Uses env vars, exe dir, cwd; does not create the directory |

## Scene JSON

Current schema (`SceneData::to_json` / `World::save_scene`). Example with a
static floor, one dynamic cube, lighting and a collider:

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
    "gravity": 9.8,
    "shadow_resolution": 2048,
    "bloom_mip_count": 4,
    "exposure": 1.0,
    "fxaa_enabled": true
  },
  "point_lights": [
    {
      "position": [2.5, 3.0, 2.0],
      "color": [1.0, 0.82, 0.62],
      "intensity": 6.0,
      "radius": 12.0
    }
  ],
  "phase": "playing",
  "entities": [
    {
      "name": "floor",
      "tag": "arena",
      "transform": {
        "position": [0.0, -0.5, 0.0],
        "rotation": [0.0, 0.0, 0.0],
        "scale": [12.0, 1.0, 12.0]
      },
      "mesh_key": "builtin:plane",
      "tint": [0.34, 0.38, 0.46, 1.0],
      "visible": true,
      "spin": [0.0, 0.0, 0.0],
      "collider": {
        "shape": {"Box": {"half_extents": [0.5, 0.5, 0.5], "offset": [0.0, 0.0, 0.0]}},
        "is_static": true,
        "is_trigger": false,
        "use_gravity": false,
        "mass": 1.0,
        "friction": 0.5,
        "restitution": 0.0,
        "linear_damping": 0.05,
        "angular_damping": 0.05,
        "use_ccd": false
      }
    }
  ]
}
```

Backward compatibility: entity/environment/collider fields use
`#[serde(default)]` / default functions. Old files may omit `tag`, `mesh_key`
(using legacy `"mesh_id": 0|1|2`), `orientation`, `shadow_resolution`,
`bloom_mip_count`, `exposure`, `fxaa_enabled`, `velocity`, `angular_velocity`,
`restitution`, `lifetime`, `material_override` and the collider material fields. Missing values
use the defaults listed above. `GamePhase` is snake_case: `menu`, `playing`,
`paused`, `game_over`, `victory`.

`EnvironmentSettings` serde defaults: `shadow_resolution 2048`,
`bloom_mip_count 4`, `exposure 1.0`, `fxaa_enabled true`. Full defaults:
`clear_color [0.06, 0.08, 0.14, 1]`, `ambient_color (0.22, 0.26, 0.34)`,
`ambient_ground_factor 0.35`, `sun_direction normalize(0.45, 0.80, 0.35)`,
`sun_color (1.0, 0.95, 0.85)`, `sun_intensity 1.1`, `fog_enabled false`,
`fog_color (0.06, 0.08, 0.14)`, `fog_start 14.0`, `fog_end 46.0`,
`gravity 9.8`. `PointLight` defaults: `position (0, 1, 0)`, `color (1, 1, 1)`,
`intensity 1.0`, `radius 8.0`.
