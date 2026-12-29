use glam::Vec3;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::assets::animation::{Animator, procedural_rig};
use crate::core::window::{TitleUpdater, set_cursor_captured};
use crate::core::{EngineContext, Game, asset_path};
use crate::physics::PhysicsWorld;
use crate::renderer::{CUBE_MESH, PLANE_MESH, Renderer, SPHERE_MESH};
use crate::scene::entity::{Collider, ColliderShape, Entity, EntityId, MaterialOverride};
use crate::scene::transform::Transform;
use crate::scene::world::{GamePhase, PointLight, World};

const MUSIC_PATH: &str = "audio/music.ogg";
const SFX_PATH: &str = "audio/select.wav";
const SCENE_PATH: &str = "scenes/demo_scene.json";

pub struct DemoGame {
    world: World,
    physics: PhysicsWorld,
    captured: bool,
    title: TitleUpdater,
    showcase_ready: bool,
    last_hit: String,
    has_sfx: bool,
    debug_draw_enabled: bool,
    last_raycast: Option<(Vec3, Vec3, Vec3)>,
    last_raycast_time: f32,
    skinned_toggle: bool,
    skinned_animator: Option<Animator>,
    skinned_mesh_id: Option<usize>,
    skinned_slot: usize,
    skinned_entity: Option<EntityId>,
}

impl Default for DemoGame {
    fn default() -> Self {
        Self {
            world: World::new(),
            physics: PhysicsWorld::new(),
            captured: false,
            title: TitleUpdater::default(),
            showcase_ready: false,
            last_hit: "none".to_string(),
            has_sfx: false,
            debug_draw_enabled: false,
            last_raycast: None,
            last_raycast_time: 0.0,
            skinned_toggle: false,
            skinned_animator: None,
            skinned_mesh_id: None,
            skinned_slot: 0,
            skinned_entity: None,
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
                ..Collider::default()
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
                        ..Collider::default()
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
                    ..Collider::default()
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
        self.skinned_entity = None;
        self.physics.reset();
        self.physics.sync_from_world(&self.world);
    }

    fn ensure_skinned_rig(&mut self, renderer: &mut Renderer) {
        if self.skinned_animator.is_some() {
            return;
        }
        let rig = procedural_rig();
        match renderer.register_skinned_mesh(&rig.mesh, rig.skin_radius) {
            Ok(mesh_id) => {
                let mut animator = Animator::new(rig.skeleton, rig.clips);
                animator.play(0, true);
                renderer.update_skin_palette(self.skinned_slot, animator.joint_matrices());
                self.skinned_animator = Some(animator);
                self.skinned_mesh_id = Some(mesh_id);
            }
            Err(err) => {
                eprintln!("Warning: failed to register procedural skinned mesh: {err}");
                self.skinned_toggle = false;
            }
        }
    }

    fn spawn_skinned_entity(&mut self) {
        let Some(mesh_id) = self.skinned_mesh_id else {
            return;
        };
        if let Some(id) = self.skinned_entity {
            if self.world.entity_by_id(id).is_some() {
                return;
            }
        }
        let entity = Entity::new(
            Transform::from_translation_rotation_scale(
                Vec3::new(1.2, -1.0, -2.4),
                Vec3::ZERO,
                Vec3::splat(0.75),
            ),
            mesh_id,
        )
        .with_name("skinned_figure")
        .with_tag("skinned")
        .with_tint([0.86, 0.56, 0.34, 1.0])
        .with_material_override(MaterialOverride {
            metallic: Some(0.35),
            roughness: Some(0.32),
            emissive: None,
        })
        .with_skin_slot(self.skinned_slot);
        let index = self.world.spawn_entity(entity);
        self.skinned_entity = Some(self.world.entities()[index].id);
    }

    fn spawn_stack(&mut self) {
        // Replace any previous pyramid so repeated presses do not overlap bodies.
        let old_stack: Vec<crate::scene::entity::EntityId> = self
            .world
            .entities()
            .iter()
            .filter(|entity| entity.tag == "stack")
            .map(|entity| entity.id)
            .collect();
        for id in old_stack {
            self.physics.unregister_entity(id);
            self.world.despawn(id);
        }

        let palette = [
            [0.90, 0.35, 0.32, 1.0],
            [0.95, 0.70, 0.28, 1.0],
            [0.35, 0.78, 0.62, 1.0],
            [0.32, 0.58, 0.92, 1.0],
            [0.72, 0.42, 0.88, 1.0],
        ];
        let cube_scale = 0.6;
        let spacing = 0.63;
        let floor_top = -1.0;
        let mut index = 0usize;
        // 3-layer pyramid: 3x3 (9) + 2x2 (4) + 1 = 14 cubes.
        let layers: [(i32, f32); 3] = [(3, 0.0), (2, 1.0), (1, 2.0)];
        for (layer, (count, layer_y)) in layers.into_iter().enumerate() {
            let half = (count - 1) as f32 * 0.5;
            for gx in 0..count {
                for gz in 0..count {
                    let x = (gx as f32 - half) * spacing;
                    let z = (gz as f32 - half) * spacing;
                    let y = floor_top + cube_scale * 0.5 + layer_y * cube_scale;
                    let color = palette[(index + layer) % palette.len()];
                    self.world.spawn_entity(
                        Entity::new(
                            Transform::from_translation_rotation_scale(
                                Vec3::new(x, y, z),
                                Vec3::ZERO,
                                Vec3::splat(cube_scale),
                            ),
                            CUBE_MESH,
                        )
                        .with_name(format!("stack_{layer}_{index}"))
                        .with_tag("stack")
                        .with_tint(color)
                        .with_collider(Collider {
                            shape: ColliderShape::Box {
                                half_extents: [0.5, 0.5, 0.5],
                                offset: [0.0, 0.0, 0.0],
                            },
                            is_static: false,
                            is_trigger: false,
                            use_gravity: true,
                            mass: 1.0,
                            friction: 0.65,
                            restitution: 0.0,
                            linear_damping: 0.05,
                            angular_damping: 0.1,
                            use_ccd: false,
                        }),
                    );
                    index += 1;
                }
            }
        }
        self.physics.sync_from_world(&self.world);
        println!("Spawned physics stack ({} cubes)", index);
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

        self.physics.reset();
        self.physics.sync_from_world(&self.world);

        self.has_sfx = ctx.audio.preload_sfx(SFX_PATH);
        let music_path = asset_path(MUSIC_PATH);
        if music_path.exists() {
            ctx.audio.play_music(&music_path, 0.55, true);
        }
    }

    fn fixed_update(&mut self, _ctx: &mut EngineContext, fixed_dt: f32) {
        if self.world.phase == GamePhase::Playing {
            let gravity = self.world.environment.gravity;
            let events = self.physics.step(&mut self.world, fixed_dt, gravity);
            for event in events {
                if event.is_trigger {
                    let a = self
                        .world
                        .entity_by_id(event.a)
                        .map(|entity| entity.name.clone())
                        .unwrap_or_else(|| "?".to_string());
                    let b = self
                        .world
                        .entity_by_id(event.b)
                        .map(|entity| entity.name.clone())
                        .unwrap_or_else(|| "?".to_string());
                    println!("Trigger overlap: {a} + {b}");
                }
            }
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

        if self.last_raycast_time > 0.0 {
            self.last_raycast_time = (self.last_raycast_time - ctx.time.dt).max(0.0);
            if self.last_raycast_time <= 0.0 {
                self.last_raycast = None;
            }
        }

        if ctx.input.key_pressed(KeyCode::KeyF) {
            if self.has_sfx {
                ctx.audio.play_sfx_varied(SFX_PATH, 0.6, Some("spawn"), 0.08, 0.1);
            }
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
                    mass: 1.0,
                    friction: 0.5,
                    restitution: 0.35,
                    linear_damping: 0.05,
                    angular_damping: 0.08,
                    use_ccd: true,
                })
                .with_velocity(forward * 2.4)
                .with_angular_velocity(Vec3::new(2.8, 1.9, 0.7))
                .with_restitution(0.35)
                .with_lifetime(Some(20.0)),
            );
        }

        if ctx.input.key_pressed(KeyCode::KeyE) {
            self.physics.sync_from_world(&self.world);
            let ray = ctx.renderer.camera().center_ray();
            match self.physics.raycast(&ray, 60.0, None) {
                Some(hit) => {
                    let name = self
                        .world
                        .entity_by_id(hit.entity_id)
                        .map(|entity| entity.name.clone())
                        .unwrap_or_default();
                    println!(
                        "Raycast hit {name:?} at {:.2}m ({:.2}, {:.2}, {:.2})",
                        hit.distance, hit.point.x, hit.point.y, hit.point.z
                    );
                    self.last_hit = if name.is_empty() {
                        format!("unnamed @ {:.1}m", hit.distance)
                    } else {
                        format!("{name} @ {:.1}m", hit.distance)
                    };
                    self.last_raycast = Some((ray.origin, hit.point, hit.normal));
                    self.last_raycast_time = 1.0;
                    if self.has_sfx {
                        ctx.audio.play_sfx_varied(SFX_PATH, 0.8, Some("punch"), 0.06, 0.08);
                    }
                    let forward = ctx.renderer.camera().forward();
                    // Push at the exact hit point so a corner hit produces real torque.
                    let impulse = forward * 9.0 + Vec3::Y * 2.2;
                    let _ = self.physics.apply_impulse_at_point(
                        hit.entity_id,
                        impulse,
                        hit.point,
                    );
                }
                None => {
                    self.last_hit = "none".to_string();
                    self.last_raycast = None;
                    self.last_raycast_time = 0.0;
                    println!("Raycast hit nothing");
                }
            }
        }

        if ctx.input.key_pressed(KeyCode::KeyO) {
            self.spawn_stack();
        }

        if ctx.input.key_pressed(KeyCode::F5) {
            let scene_path = asset_path(SCENE_PATH);
            let renderer = &ctx.renderer;
            match self.world.save_scene_with(&scene_path, |mesh_id| {
                renderer.mesh_key(mesh_id).map(str::to_string)
            }) {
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
                        self.skinned_entity = None;
                        self.physics.reset();
                        self.physics.sync_from_world(&self.world);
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

        // Phase C quality and debug controls.
        if ctx.input.key_pressed(KeyCode::F2) {
            let preset = ctx.renderer.cycle_render_preset();
            println!("Render preset: {}", preset.label());
        }
        if ctx.input.key_pressed(KeyCode::F3) {
            self.debug_draw_enabled = !self.debug_draw_enabled;
            println!(
                "DebugDraw {}",
                if self.debug_draw_enabled { "ON" } else { "OFF" }
            );
        }
        if ctx.input.key_pressed(KeyCode::F4) {
            ctx.renderer.toggle_fxaa();
            println!(
                "FXAA {}",
                if ctx.renderer.fxaa_enabled() { "ON" } else { "OFF" }
            );
        }
        if ctx.input.key_pressed(KeyCode::F6) {
            self.skinned_toggle = !self.skinned_toggle;
            if self.skinned_toggle {
                self.ensure_skinned_rig(&mut ctx.renderer);
                self.spawn_skinned_entity();
            } else if let Some(id) = self.skinned_entity.take() {
                self.world.despawn(id);
            }
            println!(
                "Skinned figure {}",
                if self.skinned_toggle { "ON" } else { "OFF" }
            );
        }
        if self.skinned_toggle {
            self.ensure_skinned_rig(&mut ctx.renderer);
            self.spawn_skinned_entity();
            if self.world.is_playing() {
                if let Some(animator) = &mut self.skinned_animator {
                    animator.update(ctx.time.dt);
                }
            }
            if let Some(animator) = &self.skinned_animator {
                ctx.renderer
                    .update_skin_palette(self.skinned_slot, animator.joint_matrices());
            }
        }

        // Overdrive Phase A showcase controls.
        if ctx.input.key_pressed(KeyCode::KeyB) {
            ctx.renderer.toggle_bloom();
        }
        if ctx.input.key_pressed(KeyCode::KeyL) {
            ctx.renderer.cycle_shadow_resolution();
        }
        if ctx.input.key_pressed(KeyCode::BracketLeft) {
            self.world.environment.exposure =
                (self.world.environment.exposure * 0.9).clamp(0.1, 8.0);
        }
        if ctx.input.key_pressed(KeyCode::BracketRight) {
            self.world.environment.exposure =
                (self.world.environment.exposure * 1.1).clamp(0.1, 8.0);
        }
        if ctx.input.key_pressed(KeyCode::KeyK) {
            let camera = ctx.renderer.camera();
            let forward = camera.forward();
            let front = camera.eye + forward * 2.0;
            let spawn = Vec3::new(front.x, -0.5, front.z);
            ctx.renderer.emit_particle_burst(
                spawn,
                320,
                [4.0, 1.6, 0.35, 1.0],
                5.5,
                1.8,
            );
        }
        if ctx.input.key_pressed(KeyCode::KeyI) {
            ctx.renderer.toggle_instanced_stress_field();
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
        let telemetry = ctx.renderer.telemetry();
        let stress_on = ctx.renderer.stress_field_enabled();
        let frame_ms = ctx.time.dt * 1000.0;
        let phys_ms = self.physics.last_step_ms;
        let phys_bodies = self.physics.body_count();
        let phys_active = self.physics.active_body_count();
        let preset_label = ctx.renderer.render_preset().label();
        let fxaa_on = telemetry.fxaa_enabled;
        let debug_on = self.debug_draw_enabled;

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
                &format!(
                    "FPS {:.0}  FRAME {:.1}ms  DRAWS {}  TRI {}",
                    fps, frame_ms, telemetry.draw_calls, telemetry.triangles
                ),
            );
            hud.text_shadow(
                16.0,
                60.0,
                1.0,
                muted_text,
                &format!(
                    "ENT {:.0}  CULLED {}  SHADOW {}  BLOOM {}  EXP {:.2}",
                    entity_count,
                    telemetry.culled_entities,
                    telemetry.shadow_resolution,
                    telemetry.bloom_mips,
                    telemetry.exposure
                ),
            );
            hud.text_shadow(
                16.0,
                72.0,
                1.0,
                muted_text,
                &format!(
                    "PARTICLES ALIVE {}/{}  STRESS {}",
                    telemetry.particles_alive,
                    telemetry.particle_capacity,
                    if stress_on { "ON" } else { "OFF" }
                ),
            );
            hud.text_shadow(
                16.0,
                84.0,
                1.0,
                muted_text,
                &format!(
                    "PHYS {:.2}ms  BODIES {}  ACTIVE {}",
                    phys_ms, phys_bodies, phys_active
                ),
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
            hud.text_shadow(16.0, 98.0, 1.0, phase_color, phase_text);
            hud.text_shadow(16.0, 110.0, 1.0, muted_text, &format!("HIT {}", hit_text));
            hud.text_shadow(
                16.0,
                122.0,
                1.0,
                [0.72, 0.88, 1.0, 0.95],
                &format!(
                    "PRESET {}  FXAA {}  DEBUG {}",
                    preset_label,
                    if fxaa_on { "ON" } else { "OFF" },
                    if debug_on { "ON" } else { "OFF" }
                ),
            );
            if muted {
                hud.text_shadow(16.0, 136.0, 1.0, [1.0, 0.45, 0.45, 1.0], "AUDIO MUTED");
            }

            // Center crosshair while playing.
            if phase == GamePhase::Playing {
                hud.crosshair(sw, sh, 8.0, 4.0, 1.5, [1.0, 1.0, 1.0, 0.65]);
            }

            // Bottom keybind strips.
            hud.rect(8.0, sh - 56.0, sw - 16.0, 48.0, [0.02, 0.03, 0.06, 0.55]);
            hud.text(
                14.0,
                sh - 49.0,
                1.0,
                [0.82, 0.86, 0.94, 0.95],
                "WASD move  T mouse  P pause  F spawn  E punch  O stack  V mute  R reset",
            );
            hud.text(
                14.0,
                sh - 35.0,
                1.0,
                [0.82, 0.86, 0.94, 0.95],
                "F2 preset  F3 debug  F4 FXAA  F5/F9 save/load  B bloom  L shadows  [ ] exposure",
            );
            hud.text(
                14.0,
                sh - 21.0,
                1.0,
                [0.82, 0.86, 0.94, 0.95],
                "K spark  I stress  M music  N sfx  F6 skin",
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

        let debug_enabled = self.debug_draw_enabled;
        let last_raycast = self.last_raycast;
        let world = &self.world;
        let physics = &self.physics;
        let debug = ctx.renderer.debug_draw_mut();
        debug.clear();
        if debug_enabled {
            debug.draw_physics_world(world, physics);
            if self.skinned_toggle {
                if let Some(animator) = &self.skinned_animator {
                    if let Some(entity) = self.skinned_entity.and_then(|id| world.entity_by_id(id)) {
                        debug.draw_skeleton(
                            animator,
                            entity.transform.model_matrix(),
                            [0.35, 0.95, 1.0, 0.9],
                        );
                    }
                }
            }
            if let Some((origin, point, normal)) = last_raycast {
                debug.line(origin, point, [1.0, 0.92, 0.25, 0.95]);
                let normal = normal.normalize_or_zero();
                debug.line(point, point + normal * 0.45, [1.0, 0.3, 0.85, 0.95]);
            }
        }

        ctx.renderer.draw_world(&self.world);
    }
}
