mod assets;
mod audio;
mod core;
mod input;
mod physics;
mod renderer;
mod scene;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use crate::core::time::Time;
use crate::core::window::{TitleUpdater, WindowConfig, create_window, set_cursor_captured};
use crate::core::{EngineContext, Game, asset_path};
use crate::input::Input;
use crate::renderer::{CUBE_MESH, PLANE_MESH, Renderer, SPHERE_MESH};
use crate::scene::entity::{Collider, ColliderShape, Entity};
use crate::scene::transform::Transform;
use crate::scene::world::{GamePhase, PointLight, World};
use glam::Vec3;
use winit::{
    application::ApplicationHandler,
    event::{DeviceEvent, ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    platform::wayland::EventLoopBuilderExtWayland,
    window::WindowId,
};

const MUSIC_PATH: &str = "audio/music.ogg";
const SFX_PATH: &str = "audio/select.wav";
const SCENE_PATH: &str = "scenes/demo_scene.json";

pub struct DemoGame {
    world: World,
    captured: bool,
    title: TitleUpdater,
    showcase_ready: bool,
    last_hit: String,
}

impl Default for DemoGame {
    fn default() -> Self {
        Self {
            world: World::new(),
            captured: false,
            title: TitleUpdater::default(),
            showcase_ready: false,
            last_hit: "none".to_string(),
        }
    }
}

impl DemoGame {
    fn build_showcase(renderer: &Renderer) -> World {
        let mut world = World::new();

        world.spawn_entity(
            Entity::new(
                Transform::from_translation_rotation_scale(
                    Vec3::new(0.0, -1.0, 0.0),
                    Vec3::ZERO,
                    Vec3::new(28.0, 1.0, 28.0),
                ),
                PLANE_MESH,
            )
            .with_name("floor")
            .with_collider(Collider {
                shape: ColliderShape::Box {
                    half_extents: [0.5, 0.5, 0.5],
                    offset: [0.0, -0.5, 0.0],
                },
                is_static: true,
                is_trigger: false,
                use_gravity: false,
            }),
        );

        let palette = [
            [0.90, 0.35, 0.32, 1.0],
            [0.95, 0.70, 0.28, 1.0],
            [0.35, 0.78, 0.62, 1.0],
            [0.32, 0.58, 0.92, 1.0],
            [0.72, 0.42, 0.88, 1.0],
        ];
        for gx in -2i32..=2 {
            for gz in -2i32..=2 {
                if gx == 0 && gz == 0 {
                    continue;
                }
                if gx == 1 && gz == -1 {
                    continue;
                }
                let height = 0.35 + (((gx * 3 + gz * 5).abs() % 4) as f32) * 0.18;
                let color = palette[((gx * 5 + gz * 7).abs() as usize) % palette.len()];
                world.spawn_entity(
                    Entity::new(
                        Transform::from_translation_rotation_scale(
                            Vec3::new(gx as f32 * 2.4, -1.0 + height * 0.5, gz as f32 * 2.4),
                            Vec3::ZERO,
                            Vec3::new(1.15, height, 1.15),
                        ),
                        CUBE_MESH,
                    )
                    .with_name(format!("crate_{gx}_{gz}"))
                    .with_tint(color)
                    .with_collider(Collider {
                        shape: ColliderShape::Box {
                            half_extents: [0.5, 0.5, 0.5],
                            offset: [0.0, 0.0, 0.0],
                        },
                        is_static: true,
                        is_trigger: false,
                        use_gravity: false,
                    }),
                );
            }
        }

        world.spawn_entity(
            Entity::new(
                Transform::from_translation_rotation_scale(
                    Vec3::new(0.0, 0.25, 0.0),
                    Vec3::ZERO,
                    Vec3::splat(1.25),
                ),
                CUBE_MESH,
            )
            .with_name("spinner")
            .with_tint([1.0, 0.82, 0.30, 1.0])
            .with_spin(Vec3::new(0.35, 0.85, 0.20)),
        );

        let orbs = [
            (-2.8, 0.55, 1.4, [0.35, 0.72, 1.0, 1.0]),
            (2.8, 0.75, 1.4, [1.0, 0.36, 0.55, 1.0]),
            (1.5, 0.45, -3.0, [0.55, 1.0, 0.45, 1.0]),
            (-2.2, 0.65, -2.5, [1.0, 0.60, 0.25, 1.0]),
        ];
        for (index, (x, y, z, color)) in orbs.into_iter().enumerate() {
            world.spawn_entity(
                Entity::new(
                    Transform::from_translation_rotation_scale(
                        Vec3::new(x, y, z),
                        Vec3::ZERO,
                        Vec3::splat(1.15),
                    ),
                    SPHERE_MESH,
                )
                .with_name(format!("orb_{index}"))
                .with_tint(color)
                .with_collider(Collider {
                    shape: ColliderShape::Sphere {
                        radius: 0.5,
                        offset: [0.0, 0.0, 0.0],
                    },
                    is_static: true,
                    is_trigger: true,
                    use_gravity: false,
                }),
            );
        }

        if renderer.has_model() {
            for (part_index, &mesh_id) in renderer.model_mesh_ids().iter().enumerate() {
                world.spawn_entity(
                    Entity::new(
                        Transform::from_translation_rotation_scale(
                            Vec3::new(2.4, renderer.model_base_y(), -2.4),
                            Vec3::new(0.0, -0.45, 0.0),
                            Vec3::splat(renderer.model_scale()),
                        ),
                        mesh_id,
                    )
                    .with_name(format!("book_{part_index}")),
                );
            }
        }

        world.environment.clear_color = [0.055, 0.065, 0.11, 1.0];
        world.environment.ambient_color = Vec3::new(0.20, 0.24, 0.34);
        world.environment.sun_direction = Vec3::new(0.55, 0.75, 0.35).normalize();
        world.environment.sun_color = Vec3::new(1.0, 0.94, 0.82);
        world.environment.sun_intensity = 0.9;
        world.environment.fog_enabled = true;
        world.environment.fog_color = Vec3::new(0.055, 0.065, 0.11);
        world.environment.fog_start = 18.0;
        world.environment.fog_end = 42.0;

        world.add_point_light(PointLight {
            position: Vec3::new(3.2, 2.4, 2.0),
            color: Vec3::new(1.0, 0.62, 0.28),
            intensity: 2.4,
            radius: 11.0,
        });
        world.add_point_light(PointLight {
            position: Vec3::new(-3.2, 2.0, 1.8),
            color: Vec3::new(0.30, 0.65, 1.0),
            intensity: 2.0,
            radius: 10.0,
        });
        world.add_point_light(PointLight {
            position: Vec3::new(0.5, 3.0, -3.0),
            color: Vec3::new(0.75, 0.35, 1.0),
            intensity: 1.8,
            radius: 10.0,
        });

        world.set_phase(GamePhase::Playing);
        world
    }

    fn reload_showcase(&mut self, renderer: &Renderer) {
        self.world = Self::build_showcase(renderer);
    }

    fn release_cursor(&mut self, ctx: &mut EngineContext) {
        self.captured = false;
        ctx.input.set_cursor_captured(false);
        let _ = set_cursor_captured(&ctx.window, false);
    }
}

impl Game for DemoGame {
    fn on_focus_lost(&mut self, ctx: &mut EngineContext) {
        self.release_cursor(ctx);
    }

    fn init(&mut self, ctx: &mut EngineContext) {
        let scene_path = asset_path(SCENE_PATH);
        if scene_path.exists() {
            match World::load_scene_with(&scene_path, |key| ctx.renderer.resolve_mesh_key(key)) {
                Ok(world) => {
                    println!("Loaded scene {}", scene_path.display());
                    self.world = world;
                    self.showcase_ready = true;
                }
                Err(err) => {
                    eprintln!("Warning: failed to load scene {}: {err}", scene_path.display());
                    self.world = Self::build_showcase(&ctx.renderer);
                    self.showcase_ready = true;
                }
            }
        } else {
            self.world = Self::build_showcase(&ctx.renderer);
            self.showcase_ready = true;
        }

        ctx.audio.preload_sfx(SFX_PATH);
        let music_path = asset_path(MUSIC_PATH);
        if music_path.exists() {
            ctx.audio.play_music(&music_path, 0.55, true);
        }
    }

    fn fixed_update(&mut self, _ctx: &mut EngineContext, fixed_dt: f32) {
        if self.world.phase == GamePhase::Playing {
            let gravity = self.world.environment.gravity;
            let _events = physics::step_physics(&mut self.world, fixed_dt, gravity);
        }
    }

    fn update(&mut self, ctx: &mut EngineContext) {
        if !self.showcase_ready {
            self.world = Self::build_showcase(&ctx.renderer);
            self.showcase_ready = true;
        }

        if ctx.input.key_pressed(KeyCode::KeyT) {
            let want_capture = !self.captured;
            let actual_capture = set_cursor_captured(&ctx.window, want_capture);
            self.captured = actual_capture;
            ctx.input.set_cursor_captured(actual_capture);
        }

        if ctx.input.key_pressed(KeyCode::KeyR) {
            self.reload_showcase(&ctx.renderer);
        }

        if ctx.input.key_pressed(KeyCode::KeyP) {
            let next = if self.world.phase == GamePhase::Paused {
                GamePhase::Playing
            } else {
                GamePhase::Paused
            };
            self.world.set_phase(next);
        }

        if ctx.input.key_pressed(KeyCode::KeyF) {
            let camera = ctx.renderer.camera();
            let forward = camera.forward();
            let spawn_position = camera.eye + forward * 2.5;
            self.world.spawn_entity(
                Entity::new(
                    Transform::from_translation_rotation_scale(
                        spawn_position,
                        Vec3::ZERO,
                        Vec3::splat(0.6),
                    ),
                    CUBE_MESH,
                )
                .with_name("bouncing_cube")
                .with_tag("spawned")
                .with_tint([1.0, 0.45, 0.2, 1.0])
                .with_collider(Collider {
                    shape: ColliderShape::Box {
                        half_extents: [0.5, 0.5, 0.5],
                        offset: [0.0, 0.0, 0.0],
                    },
                    is_static: false,
                    is_trigger: false,
                    use_gravity: true,
                })
                .with_velocity(forward * 2.0)
                .with_restitution(0.45)
                .with_lifetime(Some(20.0)),
            );
        }

        if ctx.input.key_pressed(KeyCode::KeyE) {
            let ray = ctx.renderer.camera().center_ray();
            match physics::raycast_world(&self.world, &ray, 60.0, None) {
                Some(hit) => {
                    let name = self
                        .world
                        .entity_by_id(hit.entity_id)
                        .map(|entity| entity.name.clone())
                        .unwrap_or_default();
                    println!("Raycast hit {name:?} at distance {:.2}", hit.distance);
                    self.last_hit = if name.is_empty() {
                        format!("unnamed @ {:.1}m", hit.distance)
                    } else {
                        format!("{name} @ {:.1}m", hit.distance)
                    };
                    let forward = ctx.renderer.camera().forward();
                    if let Some(entity) = self.world.entity_by_id_mut(hit.entity_id) {
                        let is_dynamic = entity
                            .collider
                            .map(|collider| !collider.is_static && !collider.is_trigger)
                            .unwrap_or(false);
                        if is_dynamic {
                            entity.velocity += Vec3::Y * 4.0 + forward * 2.5;
                        }
                    }
                }
                None => {
                    self.last_hit = "none".to_string();
                    println!("Raycast hit nothing");
                }
            }
        }

        if ctx.input.key_pressed(KeyCode::F5) {
            let scene_path = asset_path(SCENE_PATH);
            let renderer = &ctx.renderer;
            match self
                .world
                .save_scene_with(&scene_path, |mesh_id| {
                    renderer.mesh_key(mesh_id).map(str::to_string)
                })
            {
                Ok(()) => println!("Saved scene {}", scene_path.display()),
                Err(err) => eprintln!("Warning: {err}"),
            }
        }

        if ctx.input.key_pressed(KeyCode::F9) {
            let scene_path = asset_path(SCENE_PATH);
            if scene_path.exists() {
                match World::load_scene_with(&scene_path, |key| {
                    ctx.renderer.resolve_mesh_key(key)
                }) {
                    Ok(world) => {
                        self.world = world;
                        println!("Loaded scene {}", scene_path.display());
                    }
                    Err(err) => eprintln!("Warning: {err}"),
                }
            } else {
                eprintln!("Warning: scene file not found: {}", scene_path.display());
            }
        }

        if ctx.input.key_pressed(KeyCode::KeyV) {
            let muted = ctx.audio.toggle_mute();
            println!("Audio {}", if muted { "muted" } else { "unmuted" });
        }

        if ctx.input.key_pressed(KeyCode::KeyM) {
            if ctx.audio.is_music_playing() {
                ctx.audio.stop_music();
            } else {
                let music_path = asset_path(MUSIC_PATH);
                ctx.audio.play_music(&music_path, 0.55, true);
            }
        }

        if ctx.input.key_pressed(KeyCode::KeyN) {
            let sfx_path = asset_path(SFX_PATH);
            ctx.audio.play_sfx(&sfx_path, 1.0);
        }

        let (dx, dy) = ctx.input.mouse_delta;
        if (self.captured || ctx.input.mouse_held(MouseButton::Left))
            && (dx != 0.0 || dy != 0.0)
        {
            ctx.renderer.look(dx, dy);
        }

        if self.world.is_playing() {
            ctx.renderer.update_camera(&ctx.input, ctx.time.dt);
            self.world.update(ctx.time.dt);
        }

        let title = format!(
            "R-A-G-E | {:.0} FPS | {} | mouse {}",
            ctx.time.fps,
            self.world.phase.label(),
            if self.captured { "captured" } else { "free" }
        );
        self.title.update(&ctx.window, &title);
    }

    fn render(&mut self, ctx: &mut EngineContext) {
        let (screen_w, screen_h) = ctx.renderer.window_size();
        let sw = screen_w as f32;
        let sh = screen_h as f32;
        let fps = ctx.time.fps;
        let phase = self.world.phase;
        let entity_count = self.world.entities().len();
        let hit_text = self.last_hit.clone();
        let muted = ctx.audio.is_muted();

        {
            let hud = ctx.renderer.hud_mut();
            hud.clear();

            let white = [0.96, 0.97, 1.0, 1.0];
            let muted_text = [0.78, 0.82, 0.9, 0.95];

            // Top-left badge and status.
            hud.rect(12.0, 12.0, 132.0, 28.0, [0.06, 0.08, 0.13, 0.82]);
            hud.rect_outline(12.0, 12.0, 132.0, 28.0, 2.0, [1.0, 0.72, 0.25, 1.0]);
            hud.text(22.0, 18.0, 2.0, [1.0, 0.9, 0.62, 1.0], "R-A-G-E");

            hud.text_shadow(
                16.0,
                48.0,
                1.0,
                white,
                &format!("FPS {:.0}  ENTITIES {}", fps, entity_count),
            );
            let phase_text = match phase {
                GamePhase::Menu => "MENU",
                GamePhase::Playing => "PLAYING",
                GamePhase::Paused => "PAUSED",
                GamePhase::GameOver => "GAME OVER",
                GamePhase::Victory => "VICTORY",
            };
            let phase_color = match phase {
                GamePhase::Playing => [0.55, 0.95, 0.68, 1.0],
                GamePhase::Paused => [1.0, 0.78, 0.32, 1.0],
                _ => [0.9, 0.9, 0.95, 1.0],
            };
            hud.text_shadow(16.0, 60.0, 1.0, phase_color, phase_text);
            hud.text_shadow(16.0, 72.0, 1.0, muted_text, &format!("HIT {}", hit_text));
            if muted {
                hud.text_shadow(16.0, 84.0, 1.0, [1.0, 0.45, 0.45, 1.0], "AUDIO MUTED");
            }

            // Center crosshair while playing.
            if phase == GamePhase::Playing {
                hud.crosshair(sw, sh, 8.0, 4.0, 1.5, [1.0, 1.0, 1.0, 0.65]);
            }

            // Bottom-left keybind strip.
            hud.rect(8.0, sh - 26.0, sw - 16.0, 18.0, [0.02, 0.03, 0.06, 0.55]);
            hud.text(
                14.0,
                sh - 20.0,
                1.0,
                [0.82, 0.86, 0.94, 0.95],
                "WASD move  T mouse  P pause  F spawn  E ray  V mute  R reset  F5/F9 save/load",
            );

            // Centered translucent pause banner.
            if phase == GamePhase::Paused {
                let banner_w = 240.0;
                let banner_h = 66.0;
                let bx = (sw - banner_w) * 0.5;
                let by = (sh - banner_h) * 0.5;
                hud.rect(bx, by, banner_w, banner_h, [0.02, 0.03, 0.06, 0.72]);
                hud.rect_outline(bx, by, banner_w, banner_h, 2.0, [1.0, 0.82, 0.35, 0.95]);
                let (tw, th) = hud.measure_text(3.0, "PAUSED");
                hud.text(
                    bx + (banner_w - tw) * 0.5,
                    by + 14.0,
                    3.0,
                    [1.0, 0.9, 0.62, 1.0],
                    "PAUSED",
                );
                let (resume_w, _) = hud.measure_text(1.0, "P TO RESUME");
                hud.text(
                    bx + (banner_w - resume_w) * 0.5,
                    by + 14.0 + th + 6.0,
                    1.0,
                    [0.85, 0.88, 0.95, 0.95],
                    "P TO RESUME",
                );
            }
        }

        ctx.renderer.draw_world(&self.world);
    }
}

struct App<G: Game> {
    game: G,
    ctx: Option<EngineContext>,
}

impl<G: Game> App<G> {
    fn new(game: G) -> Self {
        Self { game, ctx: None }
    }
}

impl<G: Game> ApplicationHandler for App<G> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.ctx.is_some() {
            return;
        }
        let window = match catch_unwind(AssertUnwindSafe(|| {
            Arc::new(create_window(event_loop, &WindowConfig::default()))
        })) {
            Ok(window) => window,
            Err(_) => {
                eprintln!("Error: failed to create Wayland window; exiting.");
                event_loop.exit();
                return;
            }
        };
        let renderer = match catch_unwind(AssertUnwindSafe(|| Renderer::new(window.as_ref()))) {
            Ok(renderer) => renderer,
            Err(_) => {
                eprintln!("Error: Vulkan renderer initialization failed; exiting.");
                event_loop.exit();
                return;
            }
        };
        let mut ctx = EngineContext {
            window,
            renderer,
            input: Input::default(),
            time: Time::new(),
            audio: audio::Audio::new(),
            exit_requested: false,
        };
        self.game.init(&mut ctx);
        ctx.window.request_redraw();
        self.ctx = Some(ctx);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let App { game, ctx } = self;

        if matches!(&event, WindowEvent::RedrawRequested) {
            let Some(ctx) = ctx.as_mut() else {
                return;
            };

            ctx.time.tick();
            loop {
                if !ctx.time.consume_fixed_step() {
                    break;
                }
                let fixed_dt = ctx.time.fixed_dt;
                game.fixed_update(ctx, fixed_dt);
            }
            game.update(ctx);

            if ctx.exit_requested {
                event_loop.exit();
                return;
            }

            game.render(ctx);
            ctx.input.end_frame();
            ctx.window.request_redraw();
            return;
        }

        let Some(ctx) = ctx.as_mut() else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && event.physical_key == PhysicalKey::Code(KeyCode::Escape)
                {
                    event_loop.exit();
                    return;
                }
                ctx.input.handle_key(&event);
            }
            WindowEvent::CursorMoved { position, .. } => {
                ctx.input
                    .handle_cursor_moved(position.x as f32, position.y as f32);
            }
            WindowEvent::CursorLeft { .. } => ctx.input.handle_cursor_left(),
            WindowEvent::MouseInput { state, button, .. } => {
                ctx.input.handle_mouse_button(button, state);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                ctx.input.handle_scroll(delta);
            }
            WindowEvent::Focused(false) => {
                ctx.input.on_focus_lost();
                ctx.input.set_cursor_captured(false);
                let _ = set_cursor_captured(&ctx.window, false);
                game.on_focus_lost(ctx);
            }
            WindowEvent::Resized(size) => {
                ctx.renderer.resize(size.width, size.height);
                ctx.window.request_redraw();
            }
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        let Some(ctx) = self.ctx.as_mut() else {
            return;
        };
        if let DeviceEvent::MouseMotion { delta } = event {
            ctx.input
                .handle_mouse_motion(delta.0 as f32, delta.1 as f32);
        }
    }
}

fn main() {
    let event_loop = EventLoop::builder()
        .with_wayland()
        .build()
        .expect("Failed to create Wayland event loop");
    event_loop.set_control_flow(ControlFlow::Poll);

    let mut app = App::new(DemoGame::default());
    event_loop.run_app(&mut app).expect("Event loop failed");
}
