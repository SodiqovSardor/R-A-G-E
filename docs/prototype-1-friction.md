# Prototype 1 friction log — MONOLITH

Notes from building `src/games/monolith.rs` on the then-frozen engine. A
follow-up engine pass fixed every concrete sharp edge logged below without
breaking existing games, scene JSON or shader rules. The remaining open items
are design limits, not blockers.

## Resolved

| Original sharp edge | Fix |
|---------------------|-----|
| `preload_sfx` logged one warning per missing optional file at startup. | Added `core::asset_exists` and `Audio::preload_sfx_optional`; MONOLITH uses it for all five optional hooks, so smoke runs stay quiet. Existing `preload_sfx` still warns. |
| `World::update` removed lifetime-expired entities while their Jolt body survived until the next sync. | `World::update` now returns the expired `EntityId`s, and `physics::despawn_entity(&mut World, &mut PhysicsWorld, EntityId)` despawns + unregisters in one call with no stale rayc hits. |
| `Game::handles_escape` was all-or-nothing, so Escape could not pause in play and exit on menus. | Added `Game::on_escape(&mut self, &mut EngineContext) -> bool` (defaults to `handles_escape()`). MONOLITH pauses/resumes during play and returns `false` on Menu/Victory/GameOver so Escape exits; `template`, `demo` and `orb-rush` behave as before. |
| `Input::key_pressed` stayed set across fixed substeps and `update`, so one Space press could be seen twice. | Added `Input::consume_key_pressed`; MONOLITH consumes the jump edge in `fixed_update` and uses it for Space to advance StageClear. |
| No per-entity material API; metallic pillars and emissive cores were faked with bright tint. | Added `Entity::material_override: Option<MaterialOverride>` (`metallic`, `roughness`, `emissive`), serialized with `#[serde(default)]`, passed through `InstanceData` (112 bytes) to `standard.vert/frag`. Un-overridden entities keep the mesh material with no extra draw calls. |
| No HUD layout helpers; every screen re-centered text and drew rect + outline by hand. | Added `Hud::panel` (fill + 1 px outline), `Hud::text_centered` and `Hud::text_shadow_centered`. MONOLITH migrated to them. |
| `Camera` had no roll or additive recoil/shake fields; the game had to add and undo base pitch/FOV. | Added `Camera::roll` and `Camera::offset: CameraOffset` (`pitch`, `yaw`, `roll`, `fov`, `position`) applied in `view_projection`/`forward`/`center_ray`; base fields stay clean. MONOLITH writes recoil only to `offset`. |
| `CollisionEvent` had no contact point or impact magnitude. | Added `contact_point: Option<Vec3>` (first Jolt manifold point midpoint, world metres) and `impact_speed: f32` (relative closing speed along the normal from pre-step Jolt body velocities, m/s; 0 for triggers). MONOLITH uses both for impact audio. |
| Games had to remember `physics.unregister_entity` after `World::despawn`. | Added `physics::despawn_entity(&mut World, &mut PhysicsWorld, EntityId)`. MONOLITH uses it when shattering cores. |
| The 8 point-light cap was implicit in the renderer and shaders. | Exported `renderer::MAX_POINT_LIGHTS = 8` and used it in `SceneUbo`, upload and MONOLITH's light rebuild. |
| Cursor capture was manual on window + `Input`, easy to drift. | Added `EngineContext::set_cursor_captured(bool)` which updates the Wayland window and `ctx.input` together. The runner focus-loss path and MONOLITH use it. |
| No quiet asset probe existed. | Added `core::asset_exists(&str) -> bool` (backed by `asset_path`). |

## Remaining design limits (open)

- `GamePhase` has no `StageClear` variant. MONOLITH still keeps an internal
  `Mode` and leaves `world.phase` at `Playing` during `StageClear`, gating
  physics in its own `fixed_update`.
- `PhysicsWorld::create_hinge_constraint` needs both bodies registered first,
  and on `physics.reset()` stored `ConstraintHandle`s become invalid, so the
  game must rebuild them every stage load.
- The bitmap font cell is `8 * scale` px (glyph 5x7 inside it), so small
  scale-1 labels are coarse and text widths jump in 8 px steps. There is still
  no word-wrap helper.
- `preload_sfx` and other audio calls still log warnings on missing files;
  use `preload_sfx_optional` when a file is truly optional.
- No editor/GUI layer; HUD layout remains manual pixel placement.
