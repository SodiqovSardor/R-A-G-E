//! Minimal starter game. Copy this file, rename `TemplateGame`, and register
//! it in `src/games/mod.rs` and `src/main.rs`.

use glam::Vec3;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::core::window::{TitleUpdater, set_cursor_captured};
use crate::core::{EngineContext, Game};
use crate::physics::PhysicsWorld;
use crate::renderer::camera::Camera;
use crate::renderer::config::RenderPreset;
use crate::renderer::{CUBE_MESH, PLANE_MESH};
use crate::scene::entity::{Collider, ColliderShape, Entity};
use crate::scene::transform::Transform;
use crate::scene::world::{GamePhase, PointLight, World};

const TITLE: &str = "RAGE TEMPLATE";

pub struct TemplateGame {
    world: World,
    physics: PhysicsWorld,
    captured: bool,
    title: TitleUpdater,
}

impl Default for TemplateGame {
    fn default() -> Self {
        let mut game = Self {
            world: World::new(),
            physics: PhysicsWorld::new(),
            captured: false,
            title: TitleUpdater::default(),
        };
        game.reset();
        game
    }
}

fn box_collider(is_static: bool, use_gravity: bool) -> Collider {
    Collider {
        shape: ColliderShape::Box {
            half_extents: [0.5, 0.5, 0.5],
            offset: [0.0; 3],
        },
        is_static,
        is_trigger: false,
        use_gravity,
        ..Collider::default()
    }
}

impl TemplateGame {
    fn build_world() -> World {
        let mut world = World::new();
        world.environment.clear_color = [0.055, 0.07, 0.12, 1.0];
        world.environment.sun_direction = Vec3::new(0.5, 0.8, 0.35).normalize();
        world.environment.sun_intensity = 1.2;
        world.environment.gravity = 9.8;

        // Static floor: unit plane scaled 12x12 with a matching box collider.
        world.spawn_entity(
            Entity::new(
                Transform::from_translation_rotation_scale(
                    Vec3::new(0.0, -0.5, 0.0),
                    Vec3::ZERO,
                    Vec3::new(12.0, 1.0, 12.0),
                ),
                PLANE_MESH,
            )
            .with_name("floor")
            .with_tag("arena")
            .with_tint([0.34, 0.38, 0.46, 1.0])
            .with_collider(box_collider(true, false)),
        );

        // Dynamic cube: starts 2 m up and lands on the floor.
        world.spawn_entity(
            Entity::new(
                Transform::from_translation_rotation_scale(
                    Vec3::new(0.0, 2.0, 0.0),
                    Vec3::ZERO,
                    Vec3::splat(1.0),
                ),
                CUBE_MESH,
            )
            .with_name("cube")
            .with_tag("dynamic")
            .with_tint([0.95, 0.48, 0.25, 1.0])
            .with_collider(box_collider(false, true))
            .with_restitution(0.3),
        );

        world.add_point_light(PointLight {
            position: Vec3::new(2.5, 3.0, 2.0),
            color: Vec3::new(1.0, 0.82, 0.62),
            intensity: 6.0,
            radius: 12.0,
        });
        world
    }

    /// Rebuild the whole game cleanly: world, lights, physics bodies and phase.
    fn reset(&mut self) {
        self.world = Self::build_world();
        self.physics.reset();
        self.physics.sync_from_world(&self.world);
    }

    fn toggle_pause(&mut self) {
        let next = if self.world.phase == GamePhase::Paused {
            GamePhase::Playing
        } else {
            GamePhase::Paused
        };
        self.world.set_phase(next);
    }

    fn release_cursor(&mut self, ctx: &mut EngineContext) {
        self.captured = false;
        ctx.input.set_cursor_captured(false);
        let _ = set_cursor_captured(&ctx.window, false);
    }
}

impl Game for TemplateGame {
    fn init(&mut self, ctx: &mut EngineContext) {
        ctx.renderer.apply_render_preset(RenderPreset::Balanced);
        // Preload SFX here: `self.has_sfx = ctx.audio.preload_sfx("audio/select.wav");`
        self.reset();
    }

    /// Handle Escape in the game (pause toggle) instead of the runner exit.
    fn handles_escape(&self) -> bool {
        true
    }

    fn on_focus_lost(&mut self, ctx: &mut EngineContext) {
        if self.world.is_playing() {
            self.toggle_pause();
        }
        self.release_cursor(ctx);
    }

    fn fixed_update(&mut self, _ctx: &mut EngineContext, fixed_dt: f32) {
        if self.world.is_playing() {
            let gravity = self.world.environment.gravity;
            self.physics.step(&mut self.world, fixed_dt.max(0.0), gravity);
        }
    }

    fn update(&mut self, ctx: &mut EngineContext) {
        if ctx.input.key_pressed(KeyCode::Escape) {
            self.toggle_pause();
            if self.world.phase == GamePhase::Paused {
                self.release_cursor(ctx);
            }
        }
        if ctx.input.key_pressed(KeyCode::KeyV) {
            ctx.audio.toggle_mute();
        }
        if ctx.input.key_pressed(KeyCode::KeyR) {
            self.release_cursor(ctx);
            self.reset();
            let (width, height) = ctx.renderer.window_size();
            let camera = ctx.renderer.camera_mut();
            *camera = Camera::default();
            camera.set_aspect(width as f32, height as f32);
        }

        if self.world.is_playing() {
            if !self.captured && ctx.input.mouse_pressed(MouseButton::Left) {
                let captured = set_cursor_captured(&ctx.window, true);
                self.captured = captured;
                ctx.input.set_cursor_captured(captured);
            }
            let (dx, dy) = ctx.input.mouse_delta;
            if (self.captured || ctx.input.mouse_held(MouseButton::Left))
                && (dx != 0.0 || dy != 0.0)
            {
                ctx.renderer.look(dx, dy);
            }
            ctx.renderer.update_camera(&ctx.input, ctx.time.dt);
            self.world.update(ctx.time.dt);
        }

        // DebugDraw hook: ctx.renderer.debug_draw_mut().draw_physics_world(&self.world, &self.physics);
        // Audio/FX hooks: ctx.audio.play_sfx_at(...); ctx.renderer.emit_particle_burst(...);
        let title = format!("{TITLE} | {:.0} FPS | {}", ctx.time.fps, self.world.phase.label());
        self.title.update(&ctx.window, &title);
    }

    fn render(&mut self, ctx: &mut EngineContext) {
        let (screen_w, screen_h) = ctx.renderer.window_size();
        let (sw, sh) = (screen_w as f32, screen_h as f32);
        let fps = ctx.time.fps;
        let phase = self.world.phase;
        let entities = self.world.entities().len();
        let bodies = self.physics.body_count();
        let awake = self.physics.active_body_count();
        let muted = ctx.audio.is_muted();

        let hud = ctx.renderer.hud_mut();
        hud.clear();
        hud.rect(12.0, 12.0, 228.0, 28.0, [0.06, 0.08, 0.13, 0.82]);
        hud.rect_outline(12.0, 12.0, 228.0, 28.0, 2.0, [1.0, 0.72, 0.25, 1.0]);
        hud.text(22.0, 18.0, 2.0, [1.0, 0.9, 0.62, 1.0], TITLE);
        hud.text_shadow(16.0, 52.0, 1.0, [0.9, 0.93, 1.0, 1.0], &format!("FPS {fps:.0}"));
        hud.text_shadow(
            16.0,
            66.0,
            1.0,
            [0.9, 0.93, 1.0, 1.0],
            &format!("ENTITIES {entities}  BODIES {bodies}  AWAKE {awake}"),
        );
        if muted {
            hud.text_shadow(16.0, 80.0, 1.0, [1.0, 0.45, 0.45, 1.0], "AUDIO MUTED");
        }
        if phase == GamePhase::Paused {
            let (bw, bh) = (280.0, 92.0);
            let (bx, by) = ((sw - bw) * 0.5, (sh - bh) * 0.5);
            hud.rect(bx, by, bw, bh, [0.02, 0.03, 0.06, 0.78]);
            hud.rect_outline(bx, by, bw, bh, 2.0, [1.0, 0.82, 0.35, 0.95]);
            let (tw, th) = hud.measure_text(3.0, "PAUSED");
            hud.text(bx + (bw - tw) * 0.5, by + 18.0, 3.0, [1.0, 0.9, 0.62, 1.0], "PAUSED");
            let (hw, _) = hud.measure_text(1.0, "ESC TO RESUME");
            hud.text(
                bx + (bw - hw) * 0.5,
                by + 18.0 + th + 8.0,
                1.0,
                [0.85, 0.88, 0.95, 0.95],
                "ESC TO RESUME",
            );
        }
        hud.rect(8.0, sh - 26.0, sw - 16.0, 18.0, [0.02, 0.03, 0.06, 0.55]);
        hud.text(
            16.0,
            sh - 22.0,
            1.0,
            [0.88, 0.9, 0.96, 0.95],
            "CLICK look  WASD move  SPACE/SHIFT up/down  ESC pause  R reset  V mute",
        );
        ctx.renderer.draw_world(&self.world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::entity::EntityId;

    #[test]
    fn default_world_has_floor_cube_light_and_bodies() {
        let game = TemplateGame::default();
        assert_eq!(game.world.phase, GamePhase::Playing);
        assert_eq!(game.world.entities().len(), 2);
        assert_eq!(game.world.point_lights.len(), 1);
        assert_eq!(game.physics.body_count(), 2);
    }

    #[test]
    fn reset_removes_extra_entities_and_stale_bodies() {
        let mut game = TemplateGame::default();
        let extra = game.world.spawn_entity(
            Entity::new(Transform::from_position(Vec3::new(4.0, 1.0, 0.0)), CUBE_MESH)
                .with_name("extra")
                .with_collider(box_collider(true, false)),
        );
        let extra_id: EntityId = game.world.entities()[extra].id;
        game.physics.sync_from_world(&game.world);
        assert_eq!(game.physics.body_count(), 3);
        assert!(game.physics.contains_entity(extra_id));

        game.reset();
        assert_eq!(game.world.phase, GamePhase::Playing);
        assert_eq!(game.world.entities().len(), 2);
        assert_eq!(game.world.point_lights.len(), 1);
        assert_eq!(game.physics.body_count(), 2);
        assert!(!game.physics.contains_entity(extra_id));
    }

    #[test]
    fn pause_and_resume_toggle_phase() {
        let mut game = TemplateGame::default();
        game.toggle_pause();
        assert_eq!(game.world.phase, GamePhase::Paused);
        assert!(!game.world.is_playing());
        game.toggle_pause();
        assert_eq!(game.world.phase, GamePhase::Playing);
        assert!(game.world.is_playing());
    }
}
