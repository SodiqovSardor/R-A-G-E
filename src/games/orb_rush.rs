use glam::Vec3;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::core::window::{TitleUpdater, set_cursor_captured};
use crate::core::{EngineContext, Game, asset_path};
use crate::physics::{self, PhysicsWorld, Ray};
use crate::renderer::hud::Hud;
use crate::renderer::{CUBE_MESH, PLANE_MESH, SPHERE_MESH};
use crate::scene::entity::{Collider, ColliderShape, Entity, EntityId};
use crate::scene::transform::Transform;
use crate::scene::world::{GamePhase, PointLight, Timer, World};

pub const GAME_DURATION: f32 = 60.0;
pub const VICTORY_ORBS: u32 = 10;
const ORB_SCORE: i32 = 10;
const ZAP_SCORE: i32 = 5;
const ZAP_BONUS_SECONDS: f32 = 2.0;
const ORB_COUNT: usize = 5;
const HAZARD_COUNT: usize = 4;
const PLAYER_RADIUS: f32 = 0.4;
const PLAYER_EYE_OFFSET: f32 = 1.25;
const MOVE_SPEED: f32 = 6.0;
const JUMP_SPEED: f32 = 5.8;
const ARENA_HALF: f32 = 12.0;
const PEDESTAL_TOP: f32 = 1.0;
const PEDESTAL_POS: Vec3 = Vec3::new(0.0, 0.5, -7.5);
const PLAYER_START: Vec3 = Vec3::new(0.0, PLAYER_RADIUS, 6.5);
const ORB_HEIGHT: f32 = 1.05;
const HAZARD_HEIGHT: f32 = 1.2;
const BOOK_KEY: &str = "models/Closed Green Book. by Viyan_Yeah_me - oj3R7trZ1T.glb";
const PICKUP_SFX: &str = "audio/pickup.wav";
const HIT_SFX: &str = "audio/hit.wav";
const MUSIC_PATH: &str = "audio/music.ogg";

const ORB_SPAWNS: [(f32, f32); 10] = [
    (-8.5, -8.5),
    (8.5, -8.5),
    (-8.5, 8.5),
    (8.5, 9.0),
    (-3.5, 8.0),
    (3.5, -8.0),
    (9.0, 0.0),
    (-9.0, 0.0),
    (0.0, 5.5),
    (0.0, -4.0),
];

const ORB_COLORS: [[f32; 4]; 5] = [
    [0.35, 0.78, 1.0, 1.0],
    [1.0, 0.42, 0.62, 1.0],
    [0.5, 1.0, 0.55, 1.0],
    [1.0, 0.68, 0.28, 1.0],
    [0.78, 0.48, 1.0, 1.0],
];

const HAZARD_SPAWNS: [(f32, f32); 6] = [
    (-8.0, -2.0),
    (8.0, 2.0),
    (-2.0, 8.0),
    (2.0, -3.5),
    (9.0, -9.0),
    (-9.0, 9.0),
];

pub struct OrbRushGame {
    world: World,
    physics: PhysicsWorld,
    captured: bool,
    title: TitleUpdater,
    timer: Timer,
    score: i32,
    orbs_collected: u32,
    zaps: u32,
    player_center: Vec3,
    player_velocity: Vec3,
    grounded: bool,
    book_meshes: Vec<usize>,
    book_scale: f32,
    book_min_y: f32,
    has_pickup_sfx: bool,
    has_hit_sfx: bool,
    menu_time: f32,
    rng: u32,
    last_event: String,
}

impl Default for OrbRushGame {
    fn default() -> Self {
        let mut game = Self {
            world: World::new(),
            physics: PhysicsWorld::new(),
            captured: false,
            title: TitleUpdater::default(),
            timer: Timer::new(GAME_DURATION),
            score: 0,
            orbs_collected: 0,
            zaps: 0,
            player_center: PLAYER_START,
            player_velocity: Vec3::ZERO,
            grounded: false,
            book_meshes: Vec::new(),
            book_scale: 1.0,
            book_min_y: 0.0,
            has_pickup_sfx: false,
            has_hit_sfx: false,
            menu_time: 0.0,
            rng: 0x9E37_79B9,
            last_event: String::new(),
        };
        game.reset_state(GamePhase::Menu);
        game
    }
}

fn static_box(half_extents: [f32; 3], offset: [f32; 3]) -> Collider {
    Collider {
        shape: ColliderShape::Box {
            half_extents,
            offset,
        },
        is_static: true,
        is_trigger: false,
        use_gravity: false,
        ..Collider::default()
    }
}

fn arena_lights() -> [PointLight; 2] {
    [
        PointLight {
            position: Vec3::new(0.0, 3.2, -6.5),
            color: Vec3::new(1.0, 0.78, 0.5),
            intensity: 2.0,
            radius: 11.0,
        },
        PointLight {
            position: Vec3::new(0.0, 4.0, 2.0),
            color: Vec3::new(0.45, 0.62, 1.0),
            intensity: 1.5,
            radius: 12.0,
        },
    ]
}

fn orb_entity(x: f32, z: f32, color: [f32; 4]) -> Entity {
    Entity::new(
        Transform::from_translation_rotation_scale(
            Vec3::new(x, ORB_HEIGHT, z),
            Vec3::ZERO,
            Vec3::splat(0.9),
        ),
        SPHERE_MESH,
    )
    .with_name("orb")
    .with_tag("orb")
    .with_tint(color)
    .with_spin(Vec3::new(0.0, 1.8, 0.5))
    .with_collider(Collider {
        shape: ColliderShape::Sphere {
            radius: 0.5,
            offset: [0.0, 0.0, 0.0],
        },
        is_static: true,
        is_trigger: true,
        use_gravity: false,
        ..Collider::default()
    })
}

fn hazard_entity(position: Vec3, velocity: Vec3) -> Entity {
    Entity::new(
        Transform::from_translation_rotation_scale(position, Vec3::ZERO, Vec3::splat(0.7)),
        CUBE_MESH,
    )
    .with_name("hazard")
    .with_tag("hazard")
    .with_tint([1.0, 0.28, 0.3, 1.0])
    .with_angular_velocity(Vec3::new(0.0, 2.4, 1.2))
    .with_collider(Collider {
        shape: ColliderShape::Box {
            half_extents: [0.5, 0.5, 0.5],
            offset: [0.0, 0.0, 0.0],
        },
        is_static: false,
        is_trigger: false,
        use_gravity: false,
        ..Collider::default()
    })
    .with_velocity(velocity)
    .with_restitution(1.0)
}

fn build_arena(
    book_meshes: &[usize],
    book_scale: f32,
    book_min_y: f32,
    phase: GamePhase,
) -> World {
    let mut world = World::new();

    world.spawn_entity(
        Entity::new(
            Transform::from_translation_rotation_scale(
                Vec3::ZERO,
                Vec3::ZERO,
                Vec3::new(26.0, 1.0, 26.0),
            ),
            PLANE_MESH,
        )
        .with_name("floor")
        .with_tag("arena")
        .with_tint([0.16, 0.18, 0.26, 1.0])
        .with_collider(static_box([0.5, 0.5, 0.5], [0.0, -0.5, 0.0])),
    );

    for (name, position, scale) in [
        (
            "wall_east",
            Vec3::new(ARENA_HALF + 0.5, 1.0, 0.0),
            Vec3::new(1.0, 2.0, 25.0),
        ),
        (
            "wall_west",
            Vec3::new(-ARENA_HALF - 0.5, 1.0, 0.0),
            Vec3::new(1.0, 2.0, 25.0),
        ),
        (
            "wall_south",
            Vec3::new(0.0, 1.0, ARENA_HALF + 0.5),
            Vec3::new(25.0, 2.0, 1.0),
        ),
        (
            "wall_north",
            Vec3::new(0.0, 1.0, -ARENA_HALF - 0.5),
            Vec3::new(25.0, 2.0, 1.0),
        ),
    ] {
        world.spawn_entity(
            Entity::new(
                Transform::from_translation_rotation_scale(position, Vec3::ZERO, scale),
                CUBE_MESH,
            )
            .with_name(name)
            .with_tag("arena")
            .with_tint([0.2, 0.23, 0.34, 1.0])
            .with_collider(static_box([0.5, 0.5, 0.5], [0.0, 0.0, 0.0])),
        );
    }

    for (name, x, z, size, color) in [
        (
            "crate_center",
            0.0,
            0.0,
            Vec3::new(2.0, 1.0, 2.0),
            [0.55, 0.4, 0.72, 1.0],
        ),
        (
            "crate_a",
            5.0,
            3.0,
            Vec3::new(1.4, 1.4, 1.4),
            [0.85, 0.5, 0.32, 1.0],
        ),
        (
            "crate_b",
            -5.0,
            -3.0,
            Vec3::new(1.4, 1.4, 1.4),
            [0.32, 0.68, 0.55, 1.0],
        ),
        (
            "crate_c",
            6.0,
            -5.0,
            Vec3::new(1.8, 1.0, 1.8),
            [0.36, 0.5, 0.85, 1.0],
        ),
        (
            "crate_d",
            -6.0,
            5.0,
            Vec3::new(1.8, 1.2, 1.8),
            [0.75, 0.62, 0.32, 1.0],
        ),
    ] {
        world.spawn_entity(
            Entity::new(
                Transform::from_translation_rotation_scale(
                    Vec3::new(x, size.y * 0.5, z),
                    Vec3::ZERO,
                    size,
                ),
                CUBE_MESH,
            )
            .with_name(name)
            .with_tag("arena")
            .with_tint(color)
            .with_collider(static_box([0.5, 0.5, 0.5], [0.0, 0.0, 0.0])),
        );
    }

    world.spawn_entity(
        Entity::new(
            Transform::from_translation_rotation_scale(
                PEDESTAL_POS,
                Vec3::ZERO,
                Vec3::new(2.8, PEDESTAL_TOP, 2.8),
            ),
            CUBE_MESH,
        )
        .with_name("pedestal")
        .with_tag("arena")
        .with_tint([0.4, 0.33, 0.26, 1.0])
        .with_collider(static_box([0.5, 0.5, 0.5], [0.0, 0.0, 0.0])),
    );

    if !book_meshes.is_empty() {
        let book_base = Vec3::new(
            PEDESTAL_POS.x,
            PEDESTAL_TOP + 0.02 - book_min_y * book_scale,
            PEDESTAL_POS.z,
        );
        for (index, &mesh_id) in book_meshes.iter().enumerate() {
            world.spawn_entity(
                Entity::new(
                    Transform::from_translation_rotation_scale(
                        book_base,
                        Vec3::new(0.0, 0.35, 0.0),
                        Vec3::splat(book_scale),
                    ),
                    mesh_id,
                )
                .with_name(format!("book_{index}"))
                .with_tag("book"),
            );
        }
    }

    world.environment.clear_color = [0.025, 0.03, 0.07, 1.0];
    world.environment.ambient_color = Vec3::new(0.18, 0.21, 0.32);
    world.environment.sun_direction = Vec3::new(0.4, 0.85, 0.3).normalize();
    world.environment.sun_color = Vec3::new(0.9, 0.92, 1.0);
    world.environment.sun_intensity = 0.75;
    world.environment.fog_enabled = true;
    world.environment.fog_color = Vec3::new(0.025, 0.03, 0.07);
    world.environment.fog_start = 16.0;
    world.environment.fog_end = 42.0;
    world.environment.gravity = 16.0;
    world.set_phase(phase);
    for light in arena_lights() {
        world.add_point_light(light);
    }
    world
}

impl OrbRushGame {
    fn next_rand(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    fn rand_unit(&mut self) -> f32 {
        (self.next_rand() & 0xffff) as f32 / 65535.0
    }

    fn reset_state(&mut self, phase: GamePhase) {
        self.rng = 0x9E37_79B9;
        self.world = build_arena(
            &self.book_meshes,
            self.book_scale,
            self.book_min_y,
            phase,
        );
        self.timer = Timer::new(GAME_DURATION);
        self.score = 0;
        self.orbs_collected = 0;
        self.zaps = 0;
        self.player_center = PLAYER_START;
        self.player_velocity = Vec3::ZERO;
        self.grounded = false;
        self.menu_time = 0.0;
        self.last_event.clear();
        for _ in 0..ORB_COUNT {
            self.spawn_orb_at_free_spot();
        }
        for slot in 0..HAZARD_COUNT {
            self.spawn_hazard_at(slot);
        }
        self.physics.reset();
        self.physics.sync_from_world(&self.world);
        self.sync_lights();
    }

    fn begin_run(&mut self) {
        self.reset_state(GamePhase::Playing);
    }

    fn pause_run(&mut self) {
        if self.world.phase == GamePhase::Playing {
            self.world.set_phase(GamePhase::Paused);
            self.timer.pause();
        }
    }

    fn resume_run(&mut self) {
        if self.world.phase == GamePhase::Paused {
            self.world.set_phase(GamePhase::Playing);
            self.timer.resume();
        }
    }

    fn finish_run(&mut self, phase: GamePhase) {
        self.world.set_phase(phase);
        self.timer.pause();
    }

    fn check_finish(&mut self) -> bool {
        if self.world.phase != GamePhase::Playing {
            return false;
        }
        if self.orbs_collected >= VICTORY_ORBS {
            self.finish_run(GamePhase::Victory);
            true
        } else if self.timer.finished() {
            self.finish_run(GamePhase::GameOver);
            true
        } else {
            false
        }
    }

    fn spawn_orb_at_free_spot(&mut self) {
        let occupied: Vec<(f32, f32)> = self
            .world
            .entities
            .iter()
            .filter(|entity| entity.tag == "orb")
            .map(|entity| (entity.transform.position.x, entity.transform.position.z))
            .collect();
        let free: Vec<usize> = (0..ORB_SPAWNS.len())
            .filter(|&index| {
                let (x, z) = ORB_SPAWNS[index];
                let near_player = (x - self.player_center.x).powi(2)
                    + (z - self.player_center.z).powi(2)
                    < 2.5 * 2.5;
                if near_player {
                    return false;
                }
                occupied.iter().all(|&(ox, oz)| {
                    (x - ox).powi(2) + (z - oz).powi(2) > 1.5 * 1.5
                })
            })
            .collect();
        let choices = if free.is_empty() {
            (0..ORB_SPAWNS.len()).collect::<Vec<_>>()
        } else {
            free
        };
        let slot = choices[(self.next_rand() as usize) % choices.len()];
        let (x, z) = ORB_SPAWNS[slot];
        let color = ORB_COLORS[(self.next_rand() as usize) % ORB_COLORS.len()];
        self.world.spawn_entity(orb_entity(x, z, color));
    }

    fn spawn_hazard_at(&mut self, slot: usize) {
        let (x, z) = HAZARD_SPAWNS[slot % HAZARD_SPAWNS.len()];
        let angle = self.rand_unit() * std::f32::consts::TAU;
        let speed = 2.4 + self.rand_unit() * 1.6;
        let velocity = Vec3::new(angle.cos() * speed, 0.0, angle.sin() * speed);
        self.world
            .spawn_entity(hazard_entity(Vec3::new(x, HAZARD_HEIGHT, z), velocity));
    }

    fn spawn_hazard(&mut self) {
        let slot = (self.next_rand() as usize) % HAZARD_SPAWNS.len();
        self.spawn_hazard_at(slot);
    }

    fn sync_lights(&mut self) {
        self.world.point_lights.clear();
        for light in arena_lights() {
            self.world.point_lights.push(light);
        }
        let orb_lights: Vec<PointLight> = self
            .world
            .entities
            .iter()
            .filter(|entity| entity.tag == "orb")
            .map(|entity| PointLight {
                position: entity.transform.position,
                color: Vec3::new(entity.tint[0], entity.tint[1], entity.tint[2]),
                intensity: 2.6,
                radius: 8.0,
            })
            .collect();
        self.world.point_lights.extend(orb_lights);
    }

    /// Collect every orb that overlaps the player sphere. Despawns collected
    /// orbs, spawns replacements, updates score, and returns collected positions.
    fn collect_orbs(&mut self) -> Vec<Vec3> {
        let player = physics::Sphere::new(self.player_center, PLAYER_RADIUS);
        let collected_ids: Vec<EntityId> = self
            .world
            .entities
            .iter()
            .filter(|entity| entity.tag == "orb")
            .filter(|entity| {
                physics::collider_world_sphere(entity)
                    .is_some_and(|sphere| sphere.resolve_against_sphere(&player).is_some())
            })
            .map(|entity| entity.id)
            .collect();
        let mut collected = Vec::new();
        for id in collected_ids {
            if let Some(position) = self
                .world
                .entity_by_id(id)
                .map(|entity| entity.transform.position)
            {
                if self.world.despawn(id) {
                    self.score += ORB_SCORE;
                    self.orbs_collected += 1;
                    collected.push(position);
                    self.spawn_orb_at_free_spot();
                }
            }
        }
        if !collected.is_empty() {
            self.sync_lights();
        }
        collected
    }

    /// Zap a hazard hit by the ray. Awards score and bonus time, then spawns a
    /// replacement hazard. Returns true when a hazard was hit.
    fn zap_hazard(&mut self, ray: &Ray) -> bool {
        let Some(hit) = physics::raycast_world(&self.world, ray, 40.0, None) else {
            self.last_event = "NO TARGET".to_string();
            return false;
        };
        let is_hazard = self
            .world
            .entity_by_id(hit.entity_id)
            .is_some_and(|entity| entity.tag == "hazard");
        if !is_hazard {
            self.last_event = "NO TARGET".to_string();
            return false;
        }
        self.world.despawn(hit.entity_id);
        self.score += ZAP_SCORE;
        self.zaps += 1;
        self.timer.add_time(ZAP_BONUS_SECONDS);
        self.last_event = format!("ZAP +{ZAP_SCORE} +{ZAP_BONUS_SECONDS:.0}s");
        self.spawn_hazard();
        true
    }

    fn step_player(&mut self, ctx: &mut EngineContext, dt: f32) {
        let yaw = ctx.renderer.camera().yaw;
        let forward = Vec3::new(-yaw.sin(), 0.0, -yaw.cos());
        let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
        let (mx, my) = ctx.input.axis_2d();
        let mut wish = forward * my + right * mx;
        if wish.length_squared() > 0.0 {
            wish = wish.normalize() * MOVE_SPEED;
        }
        self.player_velocity.x = wish.x;
        self.player_velocity.z = wish.z;

        if self.grounded && ctx.input.key_pressed(KeyCode::Space) {
            self.player_velocity.y = JUMP_SPEED;
            self.grounded = false;
        }

        let gravity = self.world.environment.gravity;
        self.player_velocity.y -= gravity * dt;
        self.player_center += self.player_velocity * dt;

        let (resolved, grounded) = physics::resolve_sphere_against_statics(
            &self.world,
            self.player_center,
            PLAYER_RADIUS,
        );
        self.player_center = resolved;
        self.grounded = grounded;
        if grounded && self.player_velocity.y < 0.0 {
            self.player_velocity.y = 0.0;
        }

        let limit = ARENA_HALF - PLAYER_RADIUS;
        self.player_center.x = self.player_center.x.clamp(-limit, limit);
        self.player_center.z = self.player_center.z.clamp(-limit, limit);
        if self.player_center.y < PLAYER_RADIUS {
            self.player_center.y = PLAYER_RADIUS;
            self.player_velocity.y = 0.0;
            self.grounded = true;
        }
    }

    fn capture_cursor(&mut self, ctx: &mut EngineContext) {
        let captured = set_cursor_captured(&ctx.window, true);
        self.captured = captured;
        ctx.input.set_cursor_captured(captured);
    }

    fn release_cursor(&mut self, ctx: &mut EngineContext) {
        self.captured = false;
        ctx.input.set_cursor_captured(false);
        let _ = set_cursor_captured(&ctx.window, false);
    }

    fn reset_playing_camera(&self, ctx: &mut EngineContext) {
        let camera = ctx.renderer.camera_mut();
        camera.eye = self.player_center + Vec3::Y * PLAYER_EYE_OFFSET;
        camera.yaw = 0.0;
        camera.pitch = -0.06;
    }

    fn start_playing(&mut self, ctx: &mut EngineContext) {
        self.begin_run();
        self.reset_playing_camera(ctx);
        self.capture_cursor(ctx);
    }
}

impl Game for OrbRushGame {
    fn init(&mut self, ctx: &mut EngineContext) {
        match ctx.renderer.load_model_meshes(BOOK_KEY) {
            Ok(meshes) if !meshes.is_empty() => self.book_meshes = meshes,
            Ok(_) => {}
            Err(err) => eprintln!("Warning: orb-rush could not load the book model: {err}"),
        }
        if self.book_meshes.is_empty() {
            self.book_meshes = ctx.renderer.model_mesh_ids().to_vec();
        }
        if let Some((min, max)) = ctx.renderer.model_local_bounds(BOOK_KEY) {
            let extent = max - min;
            let max_extent = extent.x.max(extent.y).max(extent.z);
            self.book_scale = if max_extent > 1e-6 {
                1.6 / max_extent
            } else {
                1.0
            };
            self.book_min_y = min.y;
        } else if ctx.renderer.has_model() {
            self.book_scale = ctx.renderer.model_scale();
            self.book_min_y =
                (-1.0 - ctx.renderer.model_base_y()) / self.book_scale.max(1e-6);
        }

        self.has_pickup_sfx = ctx.audio.preload_sfx(PICKUP_SFX);
        self.has_hit_sfx = ctx.audio.preload_sfx(HIT_SFX);
        let music_path = asset_path(MUSIC_PATH);
        if music_path.exists() {
            ctx.audio.play_music(&music_path, 0.5, true);
        }
        self.reset_state(GamePhase::Menu);
    }

    fn on_focus_lost(&mut self, ctx: &mut EngineContext) {
        if self.world.phase == GamePhase::Playing {
            self.pause_run();
        }
        self.release_cursor(ctx);
    }

    fn fixed_update(&mut self, ctx: &mut EngineContext, fixed_dt: f32) {
        if self.world.phase != GamePhase::Playing {
            return;
        }
        let dt = fixed_dt.max(0.0);
        self.timer.tick(dt);
        if self.timer.finished() {
            self.finish_run(GamePhase::GameOver);
            self.release_cursor(ctx);
            return;
        }

        self.step_player(ctx, dt);
        let collected = self.collect_orbs();
        if !collected.is_empty() {
            self.last_event = format!("ORB +{ORB_SCORE}");
            if self.has_pickup_sfx {
                let listener = self.player_center + Vec3::Y * PLAYER_EYE_OFFSET;
                let yaw = ctx.renderer.camera().yaw;
                let listener_right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
                ctx.audio.play_sfx_at(
                    PICKUP_SFX,
                    0.85,
                    collected[0],
                    listener,
                    listener_right,
                    2.0,
                    30.0,
                );
            }
        }

        let gravity = self.world.environment.gravity;
        let _events = self.physics.step(&mut self.world, dt, gravity);
        self.sync_lights();

        if self.check_finish() {
            self.release_cursor(ctx);
        }
    }

    fn update(&mut self, ctx: &mut EngineContext) {
        if ctx.input.key_pressed(KeyCode::KeyV) {
            let muted = ctx.audio.toggle_mute();
            println!("Audio {}", if muted { "muted" } else { "unmuted" });
        }

        match self.world.phase {
            GamePhase::Menu => {
                self.menu_time += ctx.time.dt;
                let angle = self.menu_time * 0.35;
                let camera = ctx.renderer.camera_mut();
                camera.eye = Vec3::new(angle.cos() * 13.0, 6.5, angle.sin() * 13.0);
                camera.look_at(Vec3::new(0.0, 0.8, -2.0));
                if ctx.input.key_pressed(KeyCode::Enter)
                    || ctx.input.key_pressed(KeyCode::NumpadEnter)
                {
                    self.start_playing(ctx);
                }
            }
            GamePhase::Playing => {
                let (dx, dy) = ctx.input.mouse_delta;
                if (self.captured || ctx.input.mouse_held(MouseButton::Left))
                    && (dx != 0.0 || dy != 0.0)
                {
                    ctx.renderer.look(dx, dy);
                }

                if ctx.input.key_pressed(KeyCode::KeyP) {
                    self.pause_run();
                    self.release_cursor(ctx);
                } else {
                    let zap_pressed = ctx.input.mouse_pressed(MouseButton::Left)
                        || ctx.input.key_pressed(KeyCode::KeyE);
                    if zap_pressed {
                        let ray = ctx.renderer.camera().center_ray();
                        if self.zap_hazard(&ray) && self.has_hit_sfx {
                            ctx.audio.play_sfx_varied(
                                HIT_SFX,
                                0.9,
                                Some("zap"),
                                0.08,
                                0.07,
                            );
                        }
                    }

                    self.world.update(ctx.time.dt);
                    let eye = self.player_center + Vec3::Y * PLAYER_EYE_OFFSET;
                    ctx.renderer.camera_mut().eye = eye;
                }
            }
            GamePhase::Paused => {
                if ctx.input.key_pressed(KeyCode::KeyP) {
                    self.resume_run();
                    self.capture_cursor(ctx);
                } else if ctx.input.key_pressed(KeyCode::KeyR) {
                    self.start_playing(ctx);
                }
            }
            GamePhase::Victory | GamePhase::GameOver => {
                if ctx.input.key_pressed(KeyCode::KeyR)
                    || ctx.input.key_pressed(KeyCode::Enter)
                    || ctx.input.key_pressed(KeyCode::NumpadEnter)
                {
                    self.start_playing(ctx);
                }
            }
        }

        let title = format!(
            "ORB RUSH | {:.0} FPS | {} | score {}",
            ctx.time.fps,
            self.world.phase.label(),
            self.score
        );
        self.title.update(&ctx.window, &title);
    }

    fn render(&mut self, ctx: &mut EngineContext) {
        let (screen_w, screen_h) = ctx.renderer.window_size();
        let sw = screen_w as f32;
        let sh = screen_h as f32;
        let phase = self.world.phase;
        let muted = ctx.audio.is_muted();
        let remaining = self.timer.remaining();
        let duration = self.timer.duration.max(0.001);
        let time_ratio = (remaining / duration).clamp(0.0, 1.0);
        let score = self.score;
        let orbs = self.orbs_collected;
        let zaps = self.zaps;
        let fps = ctx.time.fps;
        let event = self.last_event.clone();
        let white = [0.96, 0.97, 1.0, 1.0];
        let gold = [1.0, 0.82, 0.35, 1.0];

        {
            let hud = ctx.renderer.hud_mut();
            hud.clear();

            match phase {
                GamePhase::Menu => {
                    hud.rect(0.0, 0.0, sw, sh, [0.01, 0.02, 0.06, 0.5]);
                    let w = 440.0;
                    let h = 220.0;
                    let x = (sw - w) * 0.5;
                    let y = (sh - h) * 0.5;
                    hud.rect(x, y, w, h, [0.03, 0.05, 0.11, 0.88]);
                    hud.rect_outline(x, y, w, h, 2.0, gold);
                    centered_text(hud, sw, y + 22.0, 4.0, gold, "ORB RUSH");
                    centered_text(
                        hud,
                        sw,
                        y + 74.0,
                        1.0,
                        white,
                        "COLLECT ORBS - ZAP HAZARDS - 60 SECONDS",
                    );
                    centered_text(
                        hud,
                        sw,
                        y + 106.0,
                        2.0,
                        [0.55, 0.95, 0.68, 1.0],
                        "PRESS ENTER TO START",
                    );
                    centered_text(hud, sw, y + 146.0, 1.0, white, "WASD MOVE  SPACE JUMP  MOUSE LOOK");
                    centered_text(hud, sw, y + 162.0, 1.0, white, "LMB/E ZAP  P PAUSE  V MUTE");
                    centered_text(
                        hud,
                        sw,
                        y + 190.0,
                        1.0,
                        [1.0, 0.55, 0.55, 1.0],
                        "ESC TO QUIT",
                    );
                    if muted {
                        centered_text(
                            hud,
                            sw,
                            sh - 30.0,
                            1.0,
                            [1.0, 0.45, 0.45, 1.0],
                            "AUDIO MUTED",
                        );
                    }
                }
                GamePhase::Playing | GamePhase::Paused => {
                    hud.rect(12.0, 12.0, 210.0, 78.0, [0.03, 0.05, 0.11, 0.72]);
                    hud.rect_outline(12.0, 12.0, 210.0, 78.0, 2.0, [1.0, 0.72, 0.25, 0.9]);
                    hud.text(22.0, 20.0, 2.0, gold, &format!("SCORE {:04}", score));
                    hud.text(
                        22.0,
                        44.0,
                        1.0,
                        white,
                        &format!("ORBS {}/{}", orbs, VICTORY_ORBS),
                    );
                    hud.text(
                        22.0,
                        58.0,
                        1.0,
                        white,
                        &format!("ZAPS {}  FPS {:.0}", zaps, fps),
                    );

                    let bw = (sw * 0.42).min(420.0);
                    let bh = 14.0;
                    let bx = (sw - bw) * 0.5;
                    let by = 18.0;
                    let bar_color = if remaining <= 10.0 {
                        [1.0, 0.35, 0.35, 1.0]
                    } else if remaining <= 25.0 {
                        [1.0, 0.78, 0.3, 1.0]
                    } else {
                        [0.45, 0.9, 0.65, 1.0]
                    };
                    hud.bar(
                        bx,
                        by,
                        bw,
                        bh,
                        time_ratio,
                        [0.08, 0.1, 0.16, 0.85],
                        bar_color,
                    );
                    hud.rect_outline(bx, by, bw, bh, 1.0, [0.9, 0.93, 1.0, 0.6]);
                    let time_text = format!("TIME {:.1}s", remaining);
                    let (tw, _) = hud.measure_text(1.0, &time_text);
                    hud.text(bx + (bw - tw) * 0.5, by + bh + 4.0, 1.0, white, &time_text);

                    if muted {
                        hud.text_shadow(
                            sw - 96.0,
                            18.0,
                            1.0,
                            [1.0, 0.45, 0.45, 1.0],
                            "MUTED",
                        );
                    }
                    if !event.is_empty() {
                        centered_text(hud, sw, sh - 52.0, 1.0, gold, &event);
                    }

                    hud.rect(8.0, sh - 26.0, sw - 16.0, 18.0, [0.02, 0.03, 0.06, 0.55]);
                    hud.text(
                        14.0,
                        sh - 20.0,
                        1.0,
                        [0.82, 0.86, 0.94, 0.95],
                        "WASD move  SPACE jump  MOUSE look  LMB/E zap  P pause  V mute",
                    );

                    if phase == GamePhase::Playing {
                        hud.crosshair(sw, sh, 8.0, 4.0, 1.5, [1.0, 1.0, 1.0, 0.7]);
                    } else {
                        hud.rect(0.0, 0.0, sw, sh, [0.01, 0.02, 0.05, 0.5]);
                        let w = 260.0;
                        let h = 94.0;
                        let x = (sw - w) * 0.5;
                        let y = (sh - h) * 0.5;
                        hud.rect(x, y, w, h, [0.02, 0.03, 0.06, 0.82]);
                        hud.rect_outline(x, y, w, h, 2.0, gold);
                        centered_text(hud, sw, y + 16.0, 3.0, gold, "PAUSED");
                        centered_text(hud, sw, y + 54.0, 1.0, white, "P TO RESUME");
                        centered_text(
                            hud,
                            sw,
                            y + 72.0,
                            1.0,
                            [0.8, 0.84, 0.92, 0.9],
                            "R TO RESTART",
                        );
                    }
                }
                GamePhase::Victory | GamePhase::GameOver => {
                    hud.rect(0.0, 0.0, sw, sh, [0.01, 0.02, 0.05, 0.6]);
                    let w = 380.0;
                    let h = 200.0;
                    let x = (sw - w) * 0.5;
                    let y = (sh - h) * 0.5;
                    hud.rect(x, y, w, h, [0.03, 0.05, 0.11, 0.9]);
                    let (accent, title) = if phase == GamePhase::Victory {
                        ([0.5, 0.95, 0.65, 1.0], "VICTORY")
                    } else {
                        ([1.0, 0.45, 0.45, 1.0], "GAME OVER")
                    };
                    hud.rect_outline(x, y, w, h, 2.0, accent);
                    centered_text(hud, sw, y + 18.0, 3.0, accent, title);
                    centered_text(
                        hud,
                        sw,
                        y + 68.0,
                        2.0,
                        gold,
                        &format!("SCORE {:04}", score),
                    );
                    centered_text(
                        hud,
                        sw,
                        y + 100.0,
                        1.0,
                        white,
                        &format!("ORBS {}/{}  ZAPS {}", orbs, VICTORY_ORBS, zaps),
                    );
                    centered_text(
                        hud,
                        sw,
                        y + 116.0,
                        1.0,
                        white,
                        &format!("TIME LEFT {:.1}s", remaining),
                    );
                    centered_text(
                        hud,
                        sw,
                        y + 148.0,
                        1.0,
                        [0.7, 0.95, 0.75, 1.0],
                        "R OR ENTER TO PLAY AGAIN",
                    );
                    centered_text(
                        hud,
                        sw,
                        y + 166.0,
                        1.0,
                        [1.0, 0.6, 0.6, 0.95],
                        "ESC TO QUIT",
                    );
                }
            }
        }

        ctx.renderer.draw_world(&self.world);
    }
}

fn centered_text(
    hud: &mut Hud,
    screen_w: f32,
    y: f32,
    scale: f32,
    color: [f32; 4],
    text: &str,
) {
    let (width, _) = hud.measure_text(scale, text);
    hud.text((screen_w - width) * 0.5, y, scale, color, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_tag(world: &World, tag: &str) -> usize {
        world.entities().iter().filter(|entity| entity.tag == tag).count()
    }

    #[test]
    fn default_menu_has_orb_hazards_and_lights() {
        let game = OrbRushGame::default();
        assert_eq!(game.world.phase, GamePhase::Menu);
        assert_eq!(count_tag(&game.world, "orb"), ORB_COUNT);
        assert_eq!(count_tag(&game.world, "hazard"), HAZARD_COUNT);
        assert_eq!(game.world.point_lights.len(), ORB_COUNT + 2);
        assert_eq!(game.score, 0);
        assert_eq!(game.timer.duration, GAME_DURATION);
    }

    #[test]
    fn reset_keeps_entity_and_light_counts_stable() {
        let mut game = OrbRushGame::default();
        let arena_entities = count_tag(&game.world, "arena");
        let total_entities = game.world.entities().len();
        let total_lights = game.world.point_lights.len();

        game.begin_run();
        game.score = 42;
        game.orbs_collected = 3;
        game.player_center = Vec3::new(4.0, 2.0, 4.0);
        game.begin_run();

        assert_eq!(game.world.phase, GamePhase::Playing);
        assert_eq!(game.world.entities().len(), total_entities);
        assert_eq!(count_tag(&game.world, "arena"), arena_entities);
        assert_eq!(count_tag(&game.world, "orb"), ORB_COUNT);
        assert_eq!(count_tag(&game.world, "hazard"), HAZARD_COUNT);
        assert_eq!(game.world.point_lights.len(), total_lights);
        assert_eq!(game.score, 0);
        assert_eq!(game.orbs_collected, 0);
        assert_eq!(game.player_center, PLAYER_START);
        assert_eq!(game.timer.elapsed, 0.0);
    }

    #[test]
    fn pause_resume_and_finish_transitions() {
        let mut game = OrbRushGame::default();
        game.begin_run();
        assert_eq!(game.world.phase, GamePhase::Playing);

        game.timer.tick(5.0);
        game.pause_run();
        assert_eq!(game.world.phase, GamePhase::Paused);
        assert!(!game.timer.running);
        assert!(!game.timer.tick(5.0) || game.timer.elapsed == 5.0);
        assert!((game.timer.elapsed - 5.0).abs() < 1e-5);

        game.resume_run();
        assert_eq!(game.world.phase, GamePhase::Playing);
        assert!(game.timer.running);

        game.timer.elapsed = game.timer.duration;
        assert!(game.check_finish());
        assert_eq!(game.world.phase, GamePhase::GameOver);
        assert!(!game.timer.running);

        game.begin_run();
        game.orbs_collected = VICTORY_ORBS;
        assert!(game.check_finish());
        assert_eq!(game.world.phase, GamePhase::Victory);

        game.reset_state(GamePhase::Menu);
        assert_eq!(game.world.phase, GamePhase::Menu);
        assert_eq!(game.orbs_collected, 0);
        assert_eq!(game.world.point_lights.len(), ORB_COUNT + 2);
    }

    #[test]
    fn touching_an_orb_scores_and_respawns_it() {
        let mut game = OrbRushGame::default();
        game.begin_run();
        let orb = game
            .world
            .entities()
            .iter()
            .find(|entity| entity.tag == "orb")
            .cloned()
            .unwrap();
        game.player_center = orb.transform.position;
        let collected = game.collect_orbs();
        assert_eq!(collected.len(), 1);
        assert_eq!(game.score, ORB_SCORE);
        assert_eq!(game.orbs_collected, 1);
        assert_eq!(count_tag(&game.world, "orb"), ORB_COUNT);
        assert_eq!(game.world.point_lights.len(), ORB_COUNT + 2);
        assert!(game.collect_orbs().is_empty());
    }

    #[test]
    fn zapping_a_hazard_awards_score_time_and_respawns() {
        let mut game = OrbRushGame::default();
        game.begin_run();
        game.timer.tick(5.0);
        let hazard = game
            .world
            .entities()
            .iter()
            .find(|entity| entity.tag == "hazard")
            .cloned()
            .unwrap();
        let ray = Ray::new(
            hazard.transform.position + Vec3::new(0.0, 3.0, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
        );
        assert!(game.zap_hazard(&ray));
        assert_eq!(game.score, ZAP_SCORE);
        assert_eq!(game.zaps, 1);
        assert!((game.timer.duration - (GAME_DURATION + ZAP_BONUS_SECONDS)).abs() < 1e-5);
        assert!(
            (game.timer.remaining() - (GAME_DURATION - 5.0 + ZAP_BONUS_SECONDS)).abs() < 1e-4
        );
        assert_eq!(count_tag(&game.world, "hazard"), HAZARD_COUNT);

        let miss = Ray::new(Vec3::new(0.0, 50.0, 0.0), Vec3::new(0.0, 1.0, 0.0));
        assert!(!game.zap_hazard(&miss));
        assert_eq!(game.score, ZAP_SCORE);
        assert_eq!(count_tag(&game.world, "hazard"), HAZARD_COUNT);
    }
}
