# Prototype 1 friction log — MONOLITH

Notes from building `src/games/monolith.rs` on the frozen engine. No engine
files were changed; every item below was worked around inside the game file.

## Real bugs / sharp edges

- None blocked the build, the tests, or the runtime. The items below are the
  sharp edges that cost time or needed defensive code.
- `preload_sfx` logs one warning per missing file at startup. Five absent
  `monolith_*.wav` files produce five log lines in every smoke run. Playback
  stays silent and `preload_sfx` returns `false`, so the hooks are safe, but
  the startup log is noisy for optional audio.
- `World::update` removes lifetime-expired entities immediately, while the
  matching Jolt body is removed only on the next `sync_from_world`/`step`.
  Any raycast before that sync can hit an expired orb. MONOLITH calls
  `sync_from_world` after firing and `unregister_entity` when a core shatters.
- `PhysicsWorld::create_hinge_constraint` needs both bodies registered first,
  and rejects bad axes/limits with a log line and `None`. On reset the old
  constraints vanish with `physics.reset()`, so the game must rebuild its
  stored `ConstraintHandle` every stage load (done in `reset_stage`).
- `GamePhase` has no `StageClear` variant. MONOLITH keeps an internal `Mode`
  and leaves `world.phase` at `Playing` during `StageClear`, gating physics in
  the game's own `fixed_update`. Works, but the engine phase and the visible
  phase can differ.
- `Game::handles_escape()` is all-or-nothing. Because MONOLITH returns `true`,
  Escape cannot fall back to the runner's exit on `Menu`/`Victory`/`GameOver`;
  the player closes the window instead. A per-phase or "not handled" return
  would be cleaner.
- `Input::key_pressed` edges stay set for the whole frame while `fixed_update`
  runs up to five substeps before `update`. A single `Space` press is visible
  to both jump logic (fixed step) and stage-clear advance (update), so the
  game must gate every key by its own phase.

## API polish (nice to have)

- **No per-entity material API.** `Entity` exposes only `tint: [f32; 4]`.
  `Material` (metallic, roughness, emissive, unlit, blend) lives in `Renderer`
  per mesh, and the built-in cube/sphere share one matte default material.
  "Glossy metallic" pillars and "emissive" cores are approximated with bright
  `tint` values (> 1 for HDR bloom) plus point lights; there is no way to set
  metallic/roughness/emissive per entity without touching `src/renderer/`.
- **No HUD layout helpers.** Every screen re-centers text with
  `measure_text`; there is no centered-text, panel, backdrop or word-wrap
  helper. The bitmap cell is `8 * scale` px (glyph 5x7 inside it), so small
  scale-1 labels are coarse and text widths jump in 8 px steps.
- **No recoil/shake/hit-stop helper.** `Camera` has no roll field, and FOV is
  a plain field. The shot micro-kick tracks its own pitch/FOV offsets and
  must undo them exactly when leaving `Playing` (done in `apply_recoil`). A
  small additive camera-offset helper would remove that bookkeeping.
- **No impact payload.** `CollisionEvent` gives entities, trigger flag, normal
  and penetration, but no contact point or impulse/speed magnitude. Shatter
  and impact SFX use `entity.velocity` after the step, and impact audio uses an
  entity position rather than the true contact point. A per-contact impulse
  scalar and point would make impact tuning direct.
- **No despawn-and-forget helper.** Games must remember to call
  `physics.unregister_entity` (or `sync_from_world`) after `World::despawn`
  when the same frame will raycast or apply impulses.
- **Point-light cap is implicit.** The renderer uploads the first 8 lights,
  but the limit is not a public constant. MONOLITH keeps 2 base lights plus at
  most 3 core lights (5 total) and rebuilds the list whenever a core moves or
  shatters.
- **Input capture is manual.** Starting/resuming/advancing must each call
  `set_cursor_captured` on the window and `ctx.input`, and release on pause,
  focus loss, stage clear end and game over. There is no single "set play
  mode" helper.
- **No way to probe assets quietly.** `asset_path(...).exists()` works, but
  `preload_sfx` does not offer a silent check, so optional SFX always log when
  missing.
