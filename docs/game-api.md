# Game API

## `Game` trait (`src/core/mod.rs`)

Copied from source:

```rust
/// Application/game callbacks driven by the engine event loop.
pub trait Game {
    fn init(&mut self, _ctx: &mut EngineContext) {}
    fn update(&mut self, _ctx: &mut EngineContext) {}
    fn fixed_update(&mut self, _ctx: &mut EngineContext, _fixed_dt: f32) {}
    fn render(&mut self, _ctx: &mut EngineContext) {}
    fn on_focus_lost(&mut self, _ctx: &mut EngineContext) {}
    /// Called on a non-repeat Escape press before the key reaches `ctx.input`.
    /// Return true when handled; return false to let the runner exit. Defaults
    /// to `handles_escape()`.
    fn on_escape(&mut self, _ctx: &mut EngineContext) -> bool {
        self.handles_escape()
    }
    /// Return true when the game handles Escape itself (for example pause)
    /// instead of the runner exiting on Escape.
    fn handles_escape(&self) -> bool {
        false
    }
}
```

`EngineContext` fields:

| Field | Type | Notes |
|-------|------|-------|
| `renderer` | `Renderer` | Vulkan renderer, camera, HUD, particles, `RenderConfig` |
| `window` | `Arc<winit::window::Window>` | Wayland window |
| `input` | `Input` | current key/mouse state and per-frame edges |
| `time` | `Time` | `dt`, `raw_dt`, `elapsed`, `fps`, `fixed_dt` |
| `audio` | `Audio` | optional rodio output; safe when missing |
| `exit_requested` | `bool` | set `true` in `update` to exit after the frame |

`EngineContext::set_cursor_captured(&mut self, captured: bool) -> bool` updates
the Wayland window grab/visibility and `ctx.input` together, returning true
only when capture was granted. Use it instead of calling the two separately.

Input helpers on `ctx.input`: `key_held`, `key_pressed`, `key_released`,
`consume_key_pressed`, `mouse_held`, `mouse_pressed`, `mouse_released`,
`is_key_down`, `axis_2d`, `vertical_axis`, fields `cursor_pos`,
`mouse_delta`, `scroll_delta`, `cursor_valid`; `set_cursor_captured(bool)` and
`is_cursor_captured()`.

`key_pressed` stays true for every `fixed_update` substep and `update` in the
same frame. `consume_key_pressed(key)` returns true once and clears that edge,
so a jump in `fixed_update` and UI advance in `update` never see the same
press twice.

The runner calls `on_focus_lost` after clearing input and releasing the cursor.
On a non-repeat `Escape` press the runner calls `game.on_escape(ctx)`; if it
returns `false`, the process exits before the key reaches `ctx.input`. The
default returns `handles_escape()`, so old games keep their behavior.
`CloseRequested` always exits.

## Runner and `--game`

`src/main.rs` parses arguments with `games::game_choice` and picks a concrete
game:

```rust
pub enum GameChoice {
    OrbRush,
    Demo,
    Template,
    Monolith,
}
```

- `--game <name>` or `--game=<name>`; unknown values and no flag select
  `OrbRush` (default).
- `"orb-rush"` -> `OrbRushGame`, `"demo"` -> `DemoGame`, `"template"` ->
  `TemplateGame`, `"monolith"` -> `MonolithGame`.
- `run_game<G: Game>(game)` builds a Wayland-only event loop
  (`.with_wayland()`), sets `ControlFlow::Poll`, and runs `App<G>`.
- `App::resumed` creates the window and `Renderer` inside `catch_unwind`, then
  calls `game.init(&mut ctx)`.

To register a new game, add a variant to `GameChoice`, add its arm in
`choice_from_name`, import it in `src/main.rs`, and add the arm in `main`.

## `Camera` (`src/renderer/camera.rs`)

Fields (defaults): `eye (0, 2, 5)`, `yaw 0.0`, `pitch -0.2`, `roll 0.0`,
`fov_y_radians 60 deg`, `near 0.1`, `far 100.0`, `aspect 16/9`,
`move_speed 4.0`, `mouse_sensitivity 0.0025`, `offset: CameraOffset`.
`CameraOffset` (all default 0) has `pitch`, `yaw`, `roll`, `fov` (additive
radians) and `position: Vec3` (additive eye shake). Offsets apply in
`view_projection`, `forward` and `center_ray`; base fields stay unchanged.
`roll` rotates the view's up vector around the forward axis.

| Helper | Signature | Purpose |
|--------|-----------|---------|
| `set_aspect` | `fn set_aspect(&mut self, width: f32, height: f32)` | Keeps aspect when `height > 0` |
| `forward` | `fn forward(&self) -> Vec3` | Unit look direction from yaw/pitch |
| `look` | `fn look(&mut self, dx: f32, dy: f32)` | Mouse look; pitch clamped to +/- (PI/2 - 0.01) |
| `update` | `fn update(&mut self, input: &Input, dt: f32)` | WASD horizontal, Space/Shift vertical flight |
| `view_projection` | `fn view_projection(&self) -> Mat4` | `perspective_rh_vk * look_at_rh` with effective eye, pitch/yaw, roll and FOV |
| `center_ray` | `fn center_ray(&self) -> Ray` | Ray from `eye` through screen center |
| `screen_point_to_ray` | `fn screen_point_to_ray(&self, screen_x: f32, screen_y: f32, width: f32, height: f32) -> Ray` | Pixel ray, top-left origin, Y down |
| `look_at` | `fn look_at(&mut self, target: Vec3)` | Aim at a world point without moving `eye` |
| `follow_target` | `fn follow_target(&mut self, target: Vec3, offset: Vec3, dt: f32, smoothing: f32)` | Smoothly move to `target + offset` then look at target |

The renderer owns the camera: `ctx.renderer.camera()`,
`ctx.renderer.camera_mut()`, `ctx.renderer.look(dx, dy)`,
`ctx.renderer.update_camera(&ctx.input, dt)`.

Do **not** replace `look_at_rh`, `perspective_rh_vk` or `orthographic_rh_vk` in
`src/renderer/camera.rs`. They use custom right-handed Vulkan math: negated Y
and depth in `[0, 1]`. Shadow matrices also use them.

## `Timer` (`src/scene/world.rs`)

Fields: `duration: f32`, `elapsed: f32`, `running: bool`.

| Method | Signature | Notes |
|--------|-----------|-------|
| `new` | `fn new(duration: f32) -> Self` | Negative duration clamps to 0; starts running |
| `tick` | `fn tick(&mut self, dt: f32) -> bool` | Advances only while running and unfinished; returns `finished()` |
| `finished` | `fn finished(&self) -> bool` | `elapsed >= duration` |
| `remaining` | `fn remaining(&self) -> f32` | Clamped at 0 |
| `progress` | `fn progress(&self) -> f32` | `0..=1`; duration 0 returns 1.0 |
| `reset` | `fn reset(&mut self)` | `elapsed = 0`, `running = true` |
| `add_time` | `fn add_time(&mut self, seconds: f32)` | Extends `duration` only for finite `seconds > 0` |
| `pause` / `resume` | `fn pause(&mut self)` / `fn resume(&mut self)` | Toggle `running` |

## `Time` (`src/core/time.rs`)

`MAX_FRAME_DT = 0.05`, `MAX_FIXED_SUBSTEPS = 5`. `dt` and the fixed accumulator
use the clamped frame delta; `raw_dt` is unclamped. `fixed_dt` defaults to
`1.0 / 60.0`. `tick()` reads the clock; `tick_delta(raw_dt)` is pure for tests.
`consume_fixed_step()` returns at most 5 substeps per frame. `alpha()` returns
the interpolation fraction in `0..=1`.

## New game checklist

1. Copy `src/games/template.rs` to `src/games/<game>.rs`; rename
   `TemplateGame` and update `TITLE`.
2. Add `pub mod <game>;` to `src/games/mod.rs`, add a `GameChoice` variant, and
   add the name to `choice_from_name`. Update the parsing test.
3. Add the import and `main` arm in `src/main.rs`.
4. Build the scene in one `build_world() -> World` function, then make `reset()`
   rebuild the whole `World` and call `physics.reset(); physics.sync_from_world(&self.world);`.
   Never append to an old world on reset: that leaks entities, lights and
   stale Jolt bodies. Reset any game timers, score, camera and lights there too.
5. Step physics only in `fixed_update` while `world.is_playing()`; use
   `world.update(dt)` for spin/lifetime cleanup. Call `physics.step` with
   `world.environment.gravity` (positive downward).
6. Persist `PhysicsWorld` as a game field (do not create one per frame). Tick
   with `time.dt`/`fixed_dt`, render with `ctx.renderer.draw_world(&self.world)`,
   and add pure-CPU tests (counts before/after `reset()`, pause/resume).
