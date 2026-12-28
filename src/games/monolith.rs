//! MONOLITH — minimal high-contrast 3D physics-knockdown game.
//!
//! Three handcrafted stages on a pedestal: topple structures, shatter glowing
//! cores with kinetic orbs (left click) or precision pulses (`E`).

use glam::Vec3;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::core::window::TitleUpdater;
use crate::core::{EngineContext, Game};
use crate::physics::{self, ConstraintHandle, PhysicsWorld};
use crate::renderer::camera::CameraOffset;
use crate::renderer::config::RenderPreset;
use crate::renderer::{CUBE_MESH, MAX_POINT_LIGHTS, PLANE_MESH, SPHERE_MESH};
use crate::scene::entity::{Collider, ColliderShape, Entity, EntityId, MaterialOverride};
use crate::scene::transform::Transform;
use crate::scene::world::{GamePhase, PointLight, World};

const TITLE: &str = "MONOLITH";
const STAGE_COUNT: usize = 3;
const STAGE_NAMES: [&str; STAGE_COUNT] = ["ARCH", "GATE", "CITADEL"];
const STAGE_SHOTS: [u32; STAGE_COUNT] = [5, 7, 9];
const STAGE_CORES: [usize; STAGE_COUNT] = [1, 2, 3];

const PLAYER_RADIUS: f32 = 0.4;
const PLAYER_EYE_OFFSET: f32 = 1.35;
const MOVE_SPEED: f32 = 6.0;
const JUMP_SPEED: f32 = 5.6;
const RING_MIN: f32 = 6.0;
const RING_MAX: f32 = 10.5;
const PLAYER_START: Vec3 = Vec3::new(0.0, PLAYER_RADIUS, 9.0);

const PEDESTAL_TOP: f32 = 0.6;
const CORE_SIZE: f32 = 0.7;
const CORE_REST_Y: f32 = PEDESTAL_TOP + CORE_SIZE * 0.5;
const SHATTER_Y: f32 = 0.55;
const SHATTER_SPEED: f32 = 3.2;
const CORE_SCORE: i32 = 100;
const COMBO_WINDOW: f32 = 2.5;
const COMBO_MAX: u32 = 4;
const OUT_OF_AMMO_GRACE: f32 = 1.8;
const TOAST_TIME: f32 = 1.8;
const IMPACT_COOLDOWN: f32 = 0.12;

const ORB_RADIUS: f32 = 0.18;
const ORB_SPEED: f32 = 27.0;
const ORB_MASS: f32 = 3.0;
const ORB_LIFETIME: f32 = 6.0;
const PULSE_IMPULSE_PER_KG: f32 = 3.0;
const PULSE_LIFT_PER_KG: f32 = 0.7;
const PULSE_FEEDBACK_TIME: f32 = 0.6;

const BASE_FOV: f32 = std::f32::consts::PI / 3.0;
const GATE_HINGE_POINT: Vec3 = Vec3::new(0.0, 3.15, 0.0);
const GATE_HINGE_LIMIT: f32 = 0.9;

const FIRE_SFX: &str = "audio/monolith_fire.wav";
const PULSE_SFX: &str = "audio/monolith_pulse.wav";
const IMPACT_SFX: &str = "audio/monolith_impact.wav";
const SHATTER_SFX: &str = "audio/monolith_shatter.wav";
const CLEAR_SFX: &str = "audio/monolith_clear.wav";

const HUD_BG: [f32; 4] = [0.015, 0.02, 0.035, 0.8];
const HUD_EDGE: [f32; 4] = [0.9, 0.94, 1.0, 0.22];
const HUD_LINE: [f32; 4] = [0.84, 0.89, 0.97, 0.95];
const HUD_DIM: [f32; 4] = [0.70, 0.76, 0.87, 0.92];
const HUD_ACCENT: [f32; 4] = [1.0, 0.78, 0.34, 1.0];
const HUD_CORE: [f32; 4] = [3.0, 1.55, 0.42, 1.0];
const HUD_MUTE: [f32; 4] = [1.0, 0.48, 0.48, 1.0];
const HUD_OK: [f32; 4] = [0.55, 0.95, 0.68, 1.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EscapeAction {
    Pause,
    Resume,
    Consume,
    Exit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Menu,
    Playing,
    StageClear,
    Paused,
    Victory,
    GameOver,
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Mode::Menu => "menu",
            Mode::Playing => "playing",
            Mode::StageClear => "stage clear",
            Mode::Paused => "paused",
            Mode::Victory => "victory",
            Mode::GameOver => "game over",
        }
    }
}

fn game_phase(mode: Mode) -> GamePhase {
    match mode {
        Mode::Menu => GamePhase::Menu,
        Mode::Playing | Mode::StageClear => GamePhase::Playing,
        Mode::Paused => GamePhase::Paused,
        Mode::Victory => GamePhase::Victory,
        Mode::GameOver => GamePhase::GameOver,
    }
}

pub struct MonolithGame {
    world: World,
    physics: PhysicsWorld,
    captured: bool,
    title: TitleUpdater,
    stage: usize,
    phase: Mode,
    score: i32,
    score_at_stage_start: i32,
    shots_left: u32,
    stage_time: f32,
    player_center: Vec3,
    player_velocity: Vec3,
    grounded: bool,
    combo_count: u32,
    combo_timer: f32,
    toast: String,
    toast_timer: f32,
    out_of_ammo_timer: f32,
    impact_cooldown: f32,
    constraint: Option<ConstraintHandle>,
    debug_draw: bool,
    menu_time: f32,
    kick_pitch: f32,
    kick_fov: f32,
    pulse_feedback: Option<(Vec3, Vec3, Vec3)>,
    pulse_feedback_timer: f32,
    has_fire_sfx: bool,
    has_pulse_sfx: bool,
    has_impact_sfx: bool,
    has_shatter_sfx: bool,
    has_clear_sfx: bool,
}

impl Default for MonolithGame {
    fn default() -> Self {
        let mut game = Self {
            world: World::new(),
            physics: PhysicsWorld::new(),
            captured: false,
            title: TitleUpdater::default(),
            stage: 0,
            phase: Mode::Menu,
            score: 0,
            score_at_stage_start: 0,
            shots_left: 0,
            stage_time: 0.0,
            player_center: PLAYER_START,
            player_velocity: Vec3::ZERO,
            grounded: true,
            combo_count: 0,
            combo_timer: 0.0,
            toast: String::new(),
            toast_timer: 0.0,
            out_of_ammo_timer: 0.0,
            impact_cooldown: 0.0,
            constraint: None,
            debug_draw: false,
            menu_time: 0.0,
            kick_pitch: 0.0,
            kick_fov: 0.0,
            pulse_feedback: None,
            pulse_feedback_timer: 0.0,
            has_fire_sfx: false,
            has_pulse_sfx: false,
            has_impact_sfx: false,
            has_shatter_sfx: false,
            has_clear_sfx: false,
        };
        game.reset_run(Mode::Menu);
        game
    }
}

fn box_collider(
    is_static: bool,
    mass: f32,
    friction: f32,
    restitution: f32,
    angular_damping: f32,
    use_ccd: bool,
) -> Collider {
    Collider {
        shape: ColliderShape::Box {
            half_extents: [0.5, 0.5, 0.5],
            offset: [0.0; 3],
        },
        is_static,
        is_trigger: false,
        use_gravity: !is_static,
        mass,
        friction,
        restitution,
        linear_damping: 0.05,
        angular_damping,
        use_ccd,
    }
}

fn static_box() -> Collider {
    box_collider(true, 1.0, 0.7, 0.0, 0.05, false)
}

fn spawn_box(
    world: &mut World,
    name: &str,
    tag: &str,
    center: Vec3,
    size: Vec3,
    tint: [f32; 4],
    collider: Collider,
    material: Option<MaterialOverride>,
) -> EntityId {
    let mut entity = Entity::new(
        Transform::from_translation_rotation_scale(center, Vec3::ZERO, size),
        CUBE_MESH,
    )
    .with_name(name)
    .with_tag(tag)
    .with_tint(tint)
    .with_collider(collider);
    if let Some(material_override) = material {
        entity = entity.with_material_override(material_override);
    }
    let index = world.spawn_entity(entity);
    world.entities()[index].id
}

fn steel_material() -> MaterialOverride {
    MaterialOverride {
        metallic: Some(0.85),
        roughness: Some(0.28),
        emissive: None,
    }
}

fn bright_material() -> MaterialOverride {
    MaterialOverride {
        metallic: Some(0.65),
        roughness: Some(0.2),
        emissive: None,
    }
}

fn core_material() -> MaterialOverride {
    MaterialOverride {
        metallic: Some(0.1),
        roughness: Some(0.35),
        emissive: Some([3.4, 1.7, 0.5]),
    }
}

fn spawn_core(world: &mut World, index: usize, position: Vec3) -> EntityId {
    spawn_box(
        world,
        &format!("core_{index}"),
        "core",
        position,
        Vec3::splat(CORE_SIZE),
        [1.0, 0.86, 0.62, 1.0],
        box_collider(false, 0.8, 0.55, 0.25, 0.15, false),
        Some(core_material()),
    )
}

fn core_light(position: Vec3) -> PointLight {
    PointLight {
        position,
        color: Vec3::new(1.0, 0.62, 0.28),
        intensity: 3.4,
        radius: 9.5,
    }
}

fn base_lights() -> [PointLight; 2] {
    [
        PointLight {
            position: Vec3::new(0.0, 6.5, 4.0),
            color: Vec3::new(1.0, 0.9, 0.78),
            intensity: 2.2,
            radius: 20.0,
        },
        PointLight {
            position: Vec3::new(-6.0, 4.5, -5.0),
            color: Vec3::new(0.42, 0.58, 1.0),
            intensity: 1.7,
            radius: 18.0,
        },
    ]
}

fn build_stage(stage: usize) -> World {
    let mut world = World::new();
    world.environment.clear_color = [0.015, 0.018, 0.028, 1.0];
    world.environment.ambient_color = Vec3::new(0.14, 0.16, 0.22);
    world.environment.ambient_ground_factor = 0.3;
    world.environment.sun_direction = Vec3::new(0.45, 0.85, 0.35).normalize();
    world.environment.sun_color = Vec3::new(1.0, 0.94, 0.84);
    world.environment.sun_intensity = 1.35;
    world.environment.fog_enabled = true;
    world.environment.fog_color = Vec3::new(0.015, 0.018, 0.028);
    world.environment.fog_start = 20.0;
    world.environment.fog_end = 55.0;
    world.environment.gravity = 18.0;

    // Gallery floor (plane mesh, checker material) with a matching box top at y=0.
    world.spawn_entity(
        Entity::new(
            Transform::from_translation_rotation_scale(
                Vec3::ZERO,
                Vec3::ZERO,
                Vec3::new(28.0, 1.0, 28.0),
            ),
            PLANE_MESH,
        )
        .with_name("floor")
        .with_tag("arena")
        .with_tint([0.10, 0.11, 0.14, 1.0])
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

    // Central pedestal: dark matte contrast for crisp shadows.
    spawn_box(
        &mut world,
        "pedestal",
        "arena",
        Vec3::new(0.0, PEDESTAL_TOP * 0.5, 0.0),
        Vec3::new(6.0, PEDESTAL_TOP, 6.0),
        [0.085, 0.09, 0.105, 1.0],
        static_box(),
        None,
    );

    for light in base_lights() {
        world.add_point_light(light);
    }

    match stage {
        0 => build_arch(&mut world),
        1 => build_gate(&mut world),
        _ => build_citadel(&mut world),
    }
    world
}

/// Stage 1 — ARCH: two pillars + resting lintel over one core.
fn build_arch(world: &mut World) {
    let steel = [0.60, 0.65, 0.74, 1.0];
    let bright = [0.78, 0.83, 0.92, 1.0];
    let column = box_collider(false, 5.0, 0.78, 0.02, 0.08, false);
    spawn_box(
        world,
        "arch_pillar_l",
        "structure",
        Vec3::new(-1.3, PEDESTAL_TOP + 1.3, 0.0),
        Vec3::new(0.6, 2.6, 0.6),
        steel,
        column,
        Some(steel_material()),
    );
    spawn_box(
        world,
        "arch_pillar_r",
        "structure",
        Vec3::new(1.3, PEDESTAL_TOP + 1.3, 0.0),
        Vec3::new(0.6, 2.6, 0.6),
        steel,
        column,
        Some(steel_material()),
    );
    spawn_box(
        world,
        "arch_lintel",
        "structure",
        Vec3::new(0.0, PEDESTAL_TOP + 2.6 + 0.22, 0.0),
        Vec3::new(3.8, 0.44, 0.7),
        bright,
        box_collider(false, 7.0, 0.72, 0.02, 0.08, false),
        Some(bright_material()),
    );
    spawn_core(world, 0, Vec3::new(0.0, CORE_REST_Y, 0.0));
    world.add_point_light(core_light(Vec3::new(0.0, CORE_REST_Y, 0.0)));
}

/// Stage 2 — GATE: frame with a hinged pendulum barrier guarding two cores.
fn build_gate(world: &mut World) {
    let steel = [0.60, 0.65, 0.74, 1.0];
    let bright = [0.78, 0.83, 0.92, 1.0];
    let post = box_collider(false, 8.0, 0.8, 0.02, 0.08, false);
    spawn_box(
        world,
        "gate_post_l",
        "structure",
        Vec3::new(-1.6, PEDESTAL_TOP + 1.3, 0.0),
        Vec3::new(0.55, 2.6, 0.7),
        steel,
        post,
        Some(steel_material()),
    );
    spawn_box(
        world,
        "gate_post_r",
        "structure",
        Vec3::new(1.6, PEDESTAL_TOP + 1.3, 0.0),
        Vec3::new(0.55, 2.6, 0.7),
        steel,
        post,
        Some(steel_material()),
    );
    spawn_box(
        world,
        "gate_lintel",
        "structure",
        Vec3::new(0.0, PEDESTAL_TOP + 2.6 + 0.25, 0.0),
        Vec3::new(4.2, 0.5, 0.8),
        bright,
        box_collider(false, 10.0, 0.75, 0.02, 0.08, false),
        Some(bright_material()),
    );
    spawn_box(
        world,
        "gate_barrier",
        "barrier",
        Vec3::new(0.0, GATE_HINGE_POINT.y - 1.0, 0.0),
        Vec3::new(0.28, 2.0, 1.3),
        [0.74, 0.78, 0.86, 1.0],
        box_collider(false, 3.0, 0.6, 0.05, 0.25, false),
        Some(steel_material()),
    );
    for (index, x) in [-0.95_f32, 0.95].into_iter().enumerate() {
        let position = Vec3::new(x, CORE_REST_Y, 0.0);
        spawn_core(world, index, position);
        world.add_point_light(core_light(position));
    }
}

/// Stage 3 — CITADEL: stacked colonnade, cross beams and three cores.
fn build_citadel(world: &mut World) {
    let steel = [0.60, 0.65, 0.74, 1.0];
    let bright = [0.78, 0.83, 0.92, 1.0];
    for (index, (x, z)) in [(-1.7, -1.7), (1.7, -1.7), (-1.7, 1.7), (1.7, 1.7)]
        .into_iter()
        .enumerate()
    {
        spawn_box(
            world,
            &format!("cit_pillar_{index}"),
            "structure",
            Vec3::new(x, PEDESTAL_TOP + 0.7, z),
            Vec3::new(0.6, 1.4, 0.6),
            steel,
            box_collider(false, 6.0, 0.8, 0.02, 0.08, false),
            Some(steel_material()),
        );
    }
    for (name, z) in [("cit_beam_front", 1.7_f32), ("cit_beam_back", -1.7)] {
        spawn_box(
            world,
            name,
            "structure",
            Vec3::new(0.0, 2.0 + 0.2, z),
            Vec3::new(4.2, 0.4, 0.7),
            bright,
            box_collider(false, 6.0, 0.78, 0.02, 0.08, false),
            Some(bright_material()),
        );
    }
    spawn_box(
        world,
        "cit_cross",
        "structure",
        Vec3::new(0.0, 2.4 + 0.2, 0.0),
        Vec3::new(0.7, 0.4, 4.2),
        bright,
        box_collider(false, 5.0, 0.78, 0.02, 0.08, false),
        Some(bright_material()),
    );
    for (name, z) in [("cit_upper_front", 1.3_f32), ("cit_upper_back", -1.3)] {
        spawn_box(
            world,
            name,
            "structure",
            Vec3::new(0.0, 2.8 + 0.6, z),
            Vec3::new(0.5, 1.2, 0.5),
            steel,
            box_collider(false, 3.0, 0.8, 0.02, 0.08, false),
            Some(steel_material()),
        );
    }
    spawn_box(
        world,
        "cit_crown",
        "structure",
        Vec3::new(0.0, 4.0 + 0.2, 0.0),
        Vec3::new(0.7, 0.4, 3.4),
        bright,
        box_collider(false, 4.0, 0.78, 0.02, 0.08, false),
        Some(bright_material()),
    );
    for (index, x) in [0.0_f32, -1.6, 1.6].into_iter().enumerate() {
        let position = Vec3::new(x, CORE_REST_Y, 0.0);
        spawn_core(world, index, position);
        world.add_point_light(core_light(position));
    }
}

impl MonolithGame {
    /// Rebuild the full run start: score 0, stage 1, no stale bodies/lights/constraints.
    fn reset_run(&mut self, mode: Mode) {
        self.score = 0;
        self.score_at_stage_start = 0;
        self.reset_stage(0, mode);
    }

    /// Rebuild one stage cleanly and reset per-stage state.
    fn reset_stage(&mut self, stage: usize, mode: Mode) {
        self.stage = stage.min(STAGE_COUNT - 1);
        self.world = build_stage(self.stage);
        self.physics.reset();
        self.physics.sync_from_world(&self.world);
        self.constraint = self.create_stage_constraint();
        self.phase = mode;
        self.world.set_phase(game_phase(mode));
        self.score = self.score_at_stage_start;
        self.shots_left = STAGE_SHOTS[self.stage];
        self.stage_time = 0.0;
        self.combo_count = 0;
        self.combo_timer = 0.0;
        self.toast.clear();
        self.toast_timer = 0.0;
        self.out_of_ammo_timer = 0.0;
        self.impact_cooldown = 0.0;
        self.pulse_feedback = None;
        self.pulse_feedback_timer = 0.0;
        self.player_center = PLAYER_START;
        self.player_velocity = Vec3::ZERO;
        self.grounded = true;
        self.kick_pitch = 0.0;
        self.kick_fov = 0.0;
    }

    fn create_stage_constraint(&mut self) -> Option<ConstraintHandle> {
        if self.stage != 1 {
            return None;
        }
        let anchor = self
            .world
            .find_by_name("gate_lintel")
            .map(|index| self.world.entities()[index].id)?;
        let barrier = self
            .world
            .find_by_name("gate_barrier")
            .map(|index| self.world.entities()[index].id)?;
        self.physics.create_hinge_constraint(
            anchor,
            barrier,
            GATE_HINGE_POINT,
            Vec3::Z,
            Vec3::X,
            Some((-GATE_HINGE_LIMIT, GATE_HINGE_LIMIT)),
        )
    }

    fn remaining_cores(&self) -> usize {
        self.world
            .entities()
            .iter()
            .filter(|entity| entity.tag == "core")
            .count()
    }

    /// Rebuild lights from the fixed base lights plus each live core.
    fn rebuild_lights(&mut self) {
        let mut lights: Vec<PointLight> = base_lights().to_vec();
        lights.extend(
            self.world
                .entities()
                .iter()
                .filter(|entity| entity.tag == "core")
                .map(|entity| core_light(entity.transform.position)),
        );
        lights.truncate(MAX_POINT_LIGHTS);
        self.world.point_lights = lights;
    }

    /// Full run start from Menu / Victory / GameOver.
    fn start_run(&mut self) {
        self.reset_run(Mode::Playing);
    }

    /// Restart the current stage (score rolls back to the banked stage-start score).
    fn restart_current_stage(&mut self) {
        let stage = self.stage;
        self.reset_stage(stage, Mode::Playing);
    }

    /// Advance StageClear to the next stage. The last stage ends in Victory.
    fn advance_stage(&mut self) {
        if self.phase != Mode::StageClear || self.stage + 1 >= STAGE_COUNT {
            return;
        }
        self.score_at_stage_start = self.score;
        self.reset_stage(self.stage + 1, Mode::Playing);
    }

    fn pause_run(&mut self) {
        if self.phase == Mode::Playing {
            self.phase = Mode::Paused;
            self.world.set_phase(GamePhase::Paused);
        }
    }

    fn resume_run(&mut self) {
        if self.phase == Mode::Paused {
            self.phase = Mode::Playing;
            self.world.set_phase(GamePhase::Playing);
        }
    }

    fn pause_on_focus_loss(&mut self) {
        if self.phase == Mode::Playing {
            self.pause_run();
        }
    }

    fn capture_cursor(&mut self, ctx: &mut EngineContext) {
        self.captured = ctx.set_cursor_captured(true);
    }

    fn release_cursor(&mut self, ctx: &mut EngineContext) {
        self.captured = ctx.set_cursor_captured(false);
    }

    fn reset_playing_camera(&self, ctx: &mut EngineContext) {
        let camera = ctx.renderer.camera_mut();
        camera.eye = self.player_center + Vec3::Y * PLAYER_EYE_OFFSET;
        camera.yaw = 0.0;
        camera.pitch = 0.04;
        camera.roll = 0.0;
        camera.fov_y_radians = BASE_FOV;
        camera.offset = CameraOffset::default();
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
        // Consume the jump edge so later fixed substeps and update never see it.
        let jump_pressed = ctx.input.consume_key_pressed(KeyCode::Space);
        if self.grounded && jump_pressed {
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

        // Bounded ring around the pedestal: orbit freely, never walk through it.
        let radius = self.player_center.x.hypot(self.player_center.z);
        if radius > RING_MAX {
            let scale = RING_MAX / radius;
            self.player_center.x *= scale;
            self.player_center.z *= scale;
        } else if radius < RING_MIN && radius > 1e-4 {
            let scale = RING_MIN / radius;
            self.player_center.x *= scale;
            self.player_center.z *= scale;
        } else if radius <= 1e-4 {
            self.player_center.x = 0.0;
            self.player_center.z = RING_MIN;
        }
        if self.player_center.y < PLAYER_RADIUS {
            self.player_center.y = PLAYER_RADIUS;
            self.player_velocity.y = 0.0;
            self.grounded = true;
        }
    }

    /// Spawn a fast CCD sphere projectile from the camera. Costs one shot.
    fn fire_orb(&mut self, ctx: &mut EngineContext) -> bool {
        if self.phase != Mode::Playing || self.shots_left == 0 {
            return false;
        }
        let ray = ctx.renderer.camera().center_ray();
        let spawn_position = ray.origin + ray.direction * 0.9;
        let collider = Collider {
            shape: ColliderShape::Sphere {
                radius: 0.5,
                offset: [0.0; 3],
            },
            is_static: false,
            is_trigger: false,
            use_gravity: true,
            mass: ORB_MASS,
            friction: 0.35,
            restitution: 0.45,
            linear_damping: 0.01,
            angular_damping: 0.02,
            use_ccd: true,
        };
        self.world.spawn_entity(
            Entity::new(
                Transform::from_translation_rotation_scale(
                    spawn_position,
                    Vec3::ZERO,
                    Vec3::splat(ORB_RADIUS * 2.0),
                ),
                SPHERE_MESH,
            )
            .with_name("orb")
            .with_tag("orb")
            .with_tint([1.0, 0.86, 0.52, 1.0])
            .with_collider(collider)
            .with_velocity(ray.direction * ORB_SPEED)
            .with_restitution(0.45)
            .with_lifetime(Some(ORB_LIFETIME)),
        );
        self.physics.sync_from_world(&self.world);
        self.shots_left -= 1;
        self.kick_pitch += 0.014;
        self.kick_fov += 0.03;
        true
    }

    /// Jolt raycast from the camera center; apply a point impulse at the hit.
    /// Costs one shot even on a miss. Returns true when a dynamic body was hit.
    fn fire_pulse(&mut self, ctx: &mut EngineContext) -> bool {
        if self.phase != Mode::Playing || self.shots_left == 0 {
            return false;
        }
        self.physics.sync_from_world(&self.world);
        let ray = ctx.renderer.camera().center_ray();
        let hit = self.physics.raycast(&ray, 60.0, None);
        self.shots_left -= 1;
        self.kick_pitch += 0.010;
        self.kick_fov += 0.022;
        self.pulse_feedback_timer = 0.0;
        self.pulse_feedback = None;

        let Some(hit) = hit else {
            return false;
        };
        self.pulse_feedback = Some((ray.origin, hit.point, hit.normal));
        self.pulse_feedback_timer = PULSE_FEEDBACK_TIME;
        let target = self.world.entity_by_id(hit.entity_id).and_then(|entity| {
            entity.collider.map(|collider| {
                (
                    !collider.is_static,
                    if collider.mass.is_finite() && collider.mass > 0.0 {
                        collider.mass.clamp(0.5, 50.0)
                    } else {
                        1.0
                    },
                )
            })
        });
        let Some((is_dynamic, mass)) = target else {
            return false;
        };
        if !is_dynamic {
            return false;
        }
        let impulse = (ray.direction * PULSE_IMPULSE_PER_KG + Vec3::Y * PULSE_LIFT_PER_KG) * mass;
        self.physics
            .apply_impulse_at_point(hit.entity_id, impulse, hit.point)
    }

    fn shatter_candidates(&self) -> Vec<(EntityId, Vec3)> {
        self.world
            .entities()
            .iter()
            .filter(|entity| {
                entity.tag == "core"
                    && (entity.transform.position.y < SHATTER_Y
                        || entity.velocity.length() >= SHATTER_SPEED)
            })
            .map(|entity| (entity.id, entity.transform.position))
            .collect()
    }

    /// Despawn a core, award combo score, update the toast and stage outcome.
    fn shatter_core(&mut self, id: EntityId) -> bool {
        let is_core = self
            .world
            .entity_by_id(id)
            .is_some_and(|entity| entity.tag == "core");
        if !is_core || !physics::despawn_entity(&mut self.world, &mut self.physics, id) {
            return false;
        }
        self.rebuild_lights();
        self.combo_count = if self.combo_timer > 0.0 {
            (self.combo_count + 1).min(COMBO_MAX)
        } else {
            1
        };
        self.combo_timer = COMBO_WINDOW;
        self.score += CORE_SCORE * self.combo_count as i32;
        self.toast = if self.combo_count > 1 {
            format!("CORE SHATTERED x{}", self.combo_count)
        } else {
            "CORE SHATTERED".to_string()
        };
        self.toast_timer = TOAST_TIME;
        if self.remaining_cores() == 0 {
            if self.stage + 1 >= STAGE_COUNT {
                self.phase = Mode::Victory;
                self.world.set_phase(GamePhase::Victory);
            } else {
                self.phase = Mode::StageClear;
                self.world.set_phase(GamePhase::Playing);
            }
        }
        true
    }

    fn detect_shatter(&mut self, ctx: &mut EngineContext) {
        for (id, position) in self.shatter_candidates() {
            if self.shatter_core(id) {
                let combo = self.combo_count.max(1);
                ctx.renderer.emit_particle_burst(
                    position,
                    120 + 50 * combo,
                    [3.4, 1.7, 0.5, 1.0],
                    5.5,
                    1.3,
                );
                if self.has_shatter_sfx {
                    let listener = self.player_center + Vec3::Y * PLAYER_EYE_OFFSET;
                    let yaw = ctx.renderer.camera().yaw;
                    let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
                    let _ = ctx.audio.play_sfx_at(
                        SHATTER_SFX,
                        0.95,
                        position,
                        listener,
                        right,
                        2.5,
                        32.0,
                    );
                }
            }
        }
    }

    fn tick_playing_timers(&mut self, dt: f32) {
        self.stage_time += dt;
        self.combo_timer = (self.combo_timer - dt).max(0.0);
        if self.combo_timer == 0.0 {
            self.combo_count = 0;
        }
        self.toast_timer = (self.toast_timer - dt).max(0.0);
        if self.toast_timer == 0.0 {
            self.toast.clear();
        }
        self.impact_cooldown = (self.impact_cooldown - dt).max(0.0);
        if self.pulse_feedback_timer > 0.0 {
            self.pulse_feedback_timer = (self.pulse_feedback_timer - dt).max(0.0);
            if self.pulse_feedback_timer == 0.0 {
                self.pulse_feedback = None;
            }
        }
    }

    /// End the stage in GameOver after the last shot with cores left and a short grace.
    fn tick_out_of_ammo(&mut self, dt: f32) -> bool {
        if self.phase != Mode::Playing || self.shots_left > 0 || self.remaining_cores() == 0 {
            return false;
        }
        self.out_of_ammo_timer += dt.max(0.0);
        if self.out_of_ammo_timer >= OUT_OF_AMMO_GRACE {
            self.phase = Mode::GameOver;
            self.world.set_phase(GamePhase::GameOver);
            true
        } else {
            false
        }
    }

    /// Small additive camera pitch + FOV recoil that decays smoothly while
    /// playing. Writes only `camera.offset`, so base camera angles stay clean.
    fn apply_recoil(&mut self, ctx: &mut EngineContext, dt: f32) {
        if self.phase != Mode::Playing {
            self.kick_pitch = 0.0;
            self.kick_fov = 0.0;
            let camera = ctx.renderer.camera_mut();
            camera.offset.pitch = 0.0;
            camera.offset.fov = 0.0;
            return;
        }
        let decay = (-16.0 * dt.max(0.0)).exp();
        self.kick_pitch *= decay;
        self.kick_fov *= decay;
        if self.kick_pitch.abs() < 1e-5 {
            self.kick_pitch = 0.0;
        }
        if self.kick_fov.abs() < 1e-5 {
            self.kick_fov = 0.0;
        }
        let camera = ctx.renderer.camera_mut();
        camera.offset.pitch = self.kick_pitch;
        camera.offset.fov = self.kick_fov;
    }

    fn escape_action(&self) -> EscapeAction {
        match self.phase {
            Mode::Playing => EscapeAction::Pause,
            Mode::Paused => EscapeAction::Resume,
            Mode::StageClear => EscapeAction::Consume,
            Mode::Menu | Mode::Victory | Mode::GameOver => EscapeAction::Exit,
        }
    }
}

impl Game for MonolithGame {
    fn init(&mut self, ctx: &mut EngineContext) {
        ctx.renderer.apply_render_preset(RenderPreset::Balanced);
        self.has_fire_sfx = ctx.audio.preload_sfx_optional(FIRE_SFX);
        self.has_pulse_sfx = ctx.audio.preload_sfx_optional(PULSE_SFX);
        self.has_impact_sfx = ctx.audio.preload_sfx_optional(IMPACT_SFX);
        self.has_shatter_sfx = ctx.audio.preload_sfx_optional(SHATTER_SFX);
        self.has_clear_sfx = ctx.audio.preload_sfx_optional(CLEAR_SFX);
        self.menu_time = 0.0;
        self.reset_run(Mode::Menu);
    }

    /// Pause/resume while playing; let Escape exit on menus and end screens.
    fn on_escape(&mut self, ctx: &mut EngineContext) -> bool {
        match self.escape_action() {
            EscapeAction::Pause => {
                self.pause_run();
                self.release_cursor(ctx);
                true
            }
            EscapeAction::Resume => {
                self.resume_run();
                self.capture_cursor(ctx);
                true
            }
            EscapeAction::Consume => true,
            EscapeAction::Exit => false,
        }
    }

    fn on_focus_lost(&mut self, ctx: &mut EngineContext) {
        self.pause_on_focus_loss();
        self.release_cursor(ctx);
    }

    fn fixed_update(&mut self, ctx: &mut EngineContext, fixed_dt: f32) {
        if self.phase != Mode::Playing {
            return;
        }
        let dt = fixed_dt.max(0.0);
        if dt <= 0.0 {
            return;
        }
        self.tick_playing_timers(dt);
        self.step_player(ctx, dt);

        let gravity = self.world.environment.gravity;
        let events = self.physics.step(&mut self.world, dt, gravity);

        if self.has_impact_sfx && self.impact_cooldown <= 0.0 && !events.is_empty() {
            let mut loudest = 0.0_f32;
            let mut source = None;
            for event in &events {
                if event.is_trigger {
                    continue;
                }
                if event.impact_speed > loudest {
                    loudest = event.impact_speed;
                    source = event.contact_point.or_else(|| {
                        self.world
                            .entity_by_id(event.b)
                            .or_else(|| self.world.entity_by_id(event.a))
                            .map(|entity| entity.transform.position)
                    });
                }
            }
            if loudest > 1.4 {
                if let Some(position) = source {
                    let listener = self.player_center + Vec3::Y * PLAYER_EYE_OFFSET;
                    let yaw = ctx.renderer.camera().yaw;
                    let right = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
                    let _ = ctx.audio.play_sfx_at(
                        IMPACT_SFX,
                        0.55,
                        position,
                        listener,
                        right,
                        3.0,
                        26.0,
                    );
                    self.impact_cooldown = IMPACT_COOLDOWN;
                }
            }
        }

        self.rebuild_lights();
        self.detect_shatter(ctx);
        if matches!(self.phase, Mode::StageClear | Mode::Victory) && self.has_clear_sfx {
            let _ = ctx
                .audio
                .play_sfx_varied(CLEAR_SFX, 0.9, Some("monolith_clear"), 0.2, 0.02);
        }
        if self.phase == Mode::Playing {
            self.tick_out_of_ammo(dt);
        }
        if self.phase != Mode::Playing {
            self.release_cursor(ctx);
        }
    }

    fn update(&mut self, ctx: &mut EngineContext) {
        let dt = ctx.time.dt;

        if ctx.input.key_pressed(KeyCode::KeyV) {
            ctx.audio.toggle_mute();
        }
        if ctx.input.key_pressed(KeyCode::F2) {
            let _ = ctx.renderer.cycle_render_preset();
        }
        if ctx.input.key_pressed(KeyCode::F3) {
            self.debug_draw = !self.debug_draw;
        }
        if ctx.input.key_pressed(KeyCode::KeyR) {
            match self.phase {
                Mode::Menu => {}
                Mode::Victory | Mode::GameOver => {
                    self.start_run();
                    self.reset_playing_camera(ctx);
                    self.capture_cursor(ctx);
                }
                _ => {
                    self.restart_current_stage();
                    self.reset_playing_camera(ctx);
                    self.capture_cursor(ctx);
                }
            }
        }

        let enter = ctx.input.key_pressed(KeyCode::Enter)
            || ctx.input.key_pressed(KeyCode::NumpadEnter);

        match self.phase {
            Mode::Menu => {
                if enter {
                    self.start_run();
                    self.reset_playing_camera(ctx);
                    self.capture_cursor(ctx);
                } else {
                    self.menu_time += dt;
                    let angle = self.menu_time * 0.28;
                    let camera = ctx.renderer.camera_mut();
                    camera.eye = Vec3::new(angle.sin() * 10.5, 3.4, angle.cos() * 10.5);
                    camera.look_at(Vec3::new(0.0, 1.7, 0.0));
                    camera.fov_y_radians = BASE_FOV;
                }
            }
            Mode::Playing => {
                let (dx, dy) = ctx.input.mouse_delta;
                if self.captured && (dx != 0.0 || dy != 0.0) {
                    ctx.renderer.look(dx, dy);
                }
                if ctx.input.mouse_pressed(MouseButton::Left) {
                    if !self.captured {
                        self.capture_cursor(ctx);
                    } else if self.fire_orb(ctx) && self.has_fire_sfx {
                        let _ = ctx.audio.play_sfx_varied(
                            FIRE_SFX,
                            0.85,
                            Some("monolith_fire"),
                            0.05,
                            0.08,
                        );
                    }
                }
                if ctx.input.key_pressed(KeyCode::KeyE) {
                    self.fire_pulse(ctx);
                    if self.has_pulse_sfx {
                        let _ = ctx.audio.play_sfx_varied(
                            PULSE_SFX,
                            0.85,
                            Some("monolith_pulse"),
                            0.05,
                            0.06,
                        );
                    }
                }
                let eye = self.player_center + Vec3::Y * PLAYER_EYE_OFFSET;
                ctx.renderer.camera_mut().eye = eye;
                self.world.update(dt);
            }
            Mode::StageClear => {
                let space = ctx.input.consume_key_pressed(KeyCode::Space);
                if enter || space {
                    self.advance_stage();
                    if self.phase == Mode::Playing {
                        self.reset_playing_camera(ctx);
                        self.capture_cursor(ctx);
                    }
                }
            }
            Mode::Paused => {}
            Mode::Victory | Mode::GameOver => {
                if enter {
                    self.start_run();
                    self.reset_playing_camera(ctx);
                    self.capture_cursor(ctx);
                }
            }
        }

        self.apply_recoil(ctx, dt);
        let title = format!(
            "{TITLE} | {:.0} FPS | {} | STAGE {}/{}",
            ctx.time.fps,
            self.phase.label(),
            self.stage + 1,
            STAGE_COUNT
        );
        self.title.update(&ctx.window, &title);
    }

    fn render(&mut self, ctx: &mut EngineContext) {
        let (screen_w, screen_h) = ctx.renderer.window_size();
        let sw = screen_w as f32;
        let sh = screen_h as f32;
        let phase = self.phase;
        let stage = self.stage;
        let stage_name = STAGE_NAMES[stage];
        let stage_label = format!("STAGE {:02} / {:02}", stage + 1, STAGE_COUNT);
        let cores = self.remaining_cores();
        let total_cores = STAGE_CORES[stage];
        let score = self.score;
        let score_text = format!("{score:06}");
        let shots = self.shots_left;
        let max_shots = STAGE_SHOTS[stage];
        let muted = ctx.audio.is_muted();
        let debug_on = self.debug_draw;
        let toast = self.toast.clone();
        let toast_timer = self.toast_timer;
        let stage_time = self.stage_time;

        {
            let hud = ctx.renderer.hud_mut();
            hud.clear();
            match phase {
                Mode::Menu => {
                    hud.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.01, 0.30]);
                    let w = 520.0_f32.min(sw - 32.0);
                    let h = 208.0;
                    let x = (sw - w) * 0.5;
                    let y = ((sh - h) * 0.5 - 8.0).max(16.0);
                    hud.panel(x, y, w, h, [0.012, 0.016, 0.028, 0.86], [0.95, 0.97, 1.0, 0.35]);
                    hud.rect(x + w * 0.5 - 26.0, y, 52.0, 3.0, HUD_ACCENT);
                    hud.text_centered(sw, y + 28.0, 5.0, HUD_ACCENT, TITLE);
                    hud.text_centered(sw, y + 84.0, 1.0, HUD_LINE, "3 STAGES  |  KNOCK CORES FREE");
                    hud.text_centered(sw, y + 112.0, 2.0, [0.96, 0.98, 1.0, 1.0], "ENTER TO START");
                    hud.text_centered(
                        sw,
                        y + 150.0,
                        1.0,
                        HUD_DIM,
                        "WASD MOVE  SPACE JUMP  LMB ORB  E PULSE",
                    );
                    hud.text_centered(
                        sw,
                        y + 168.0,
                        1.0,
                        HUD_DIM,
                        "ESC PAUSE  R RESET  V MUTE  F2 PRESET  F3 DEBUG",
                    );
                    if muted {
                        hud.text_centered(sw, sh - 28.0, 1.0, HUD_MUTE, "AUDIO MUTED");
                    }
                }
                Mode::Playing => {
                    hud.crosshair(sw, sh, 9.0, 4.0, 1.5, [1.0, 1.0, 1.0, 0.8]);

                    let lw = 224.0;
                    let lh = 72.0;
                    hud.panel(16.0, 16.0, lw, lh, HUD_BG, HUD_EDGE);
                    hud.rect(16.0, 16.0, 3.0, lh, HUD_ACCENT);
                    hud.text(28.0, 24.0, 1.0, HUD_DIM, &stage_label);
                    hud.text(28.0, 36.0, 2.0, HUD_ACCENT, stage_name);
                    for index in 0..total_cores {
                        let color = if index < cores {
                            HUD_CORE
                        } else {
                            [0.24, 0.27, 0.34, 0.85]
                        };
                        hud.rect(
                            28.0 + index as f32 * 14.0,
                            58.0,
                            9.0,
                            9.0,
                            color,
                        );
                    }
                    hud.text(
                        28.0 + total_cores as f32 * 14.0 + 4.0,
                        58.0,
                        1.0,
                        HUD_LINE,
                        &format!("{cores} / {total_cores}"),
                    );

                    let rw = 204.0;
                    let rh = 72.0;
                    let rx = sw - rw - 16.0;
                    hud.panel(rx, 16.0, rw, rh, HUD_BG, HUD_EDGE);
                    hud.rect(rx + rw - 3.0, 16.0, 3.0, rh, HUD_ACCENT);
                    hud.text(rx + 12.0, 24.0, 2.0, HUD_ACCENT, &score_text);
                    let shots_color = if shots == 0 { HUD_MUTE } else { HUD_LINE };
                    hud.text(
                        rx + 12.0,
                        46.0,
                        1.0,
                        shots_color,
                        &format!("SHOTS {shots} / {max_shots}"),
                    );
                    let ratio = shots as f32 / max_shots.max(1) as f32;
                    let fill = if shots == 0 { HUD_MUTE } else { HUD_ACCENT };
                    hud.bar(
                        rx + 12.0,
                        62.0,
                        rw - 24.0,
                        8.0,
                        ratio,
                        [0.09, 0.11, 0.16, 0.9],
                        fill,
                    );
                    if muted {
                        let (mw, _) = hud.measure_text(1.0, "MUTED");
                        hud.text_shadow(sw - 16.0 - mw, 96.0, 1.0, HUD_MUTE, "MUTED");
                    }

                    if !toast.is_empty() && toast_timer > 0.0 {
                        let alpha = (toast_timer / TOAST_TIME).clamp(0.0, 1.0);
                        let (tw, _) = hud.measure_text(2.0, &toast);
                        let tx = (sw - tw) * 0.5;
                        let by = sh - 92.0;
                        hud.rect(
                            tx - 18.0,
                            by,
                            tw + 36.0,
                            28.0,
                            [0.01, 0.015, 0.03, 0.62 * alpha],
                        );
                        hud.text(
                            tx,
                            by + 6.0,
                            2.0,
                            [1.0, 0.78, 0.34, alpha.max(0.25)],
                            &toast,
                        );
                    }

                    hud.rect(8.0, sh - 28.0, sw - 16.0, 20.0, [0.01, 0.015, 0.03, 0.55]);
                    hud.text_centered(
                        sw,
                        sh - 24.0,
                        1.0,
                        [0.78, 0.83, 0.92, 0.92],
                        "WASD MOVE  SPACE JUMP  LMB ORB  E PULSE  ESC PAUSE  R RESET  V MUTE  F2 PRESET  F3 DEBUG",
                    );
                }
                Mode::Paused => {
                    hud.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.01, 0.48]);
                    let w = 360.0;
                    let h = 176.0;
                    let x = (sw - w) * 0.5;
                    let y = (sh - h) * 0.5;
                    hud.panel(x, y, w, h, [0.012, 0.016, 0.028, 0.9], HUD_ACCENT);
                    hud.text_centered(sw, y + 20.0, 3.0, HUD_ACCENT, "PAUSED");
                    hud.text_centered(sw, y + 68.0, 1.0, HUD_LINE, &format!("{stage_label}  |  {stage_name}"));
                    hud.text_centered(sw, y + 92.0, 2.0, [0.96, 0.98, 1.0, 1.0], "ESC TO RESUME");
                    hud.text_centered(sw, y + 126.0, 1.0, HUD_DIM, "R TO RESTART STAGE");
                    hud.text_centered(sw, y + 144.0, 1.0, HUD_DIM, "V MUTE  F2 PRESET  F3 DEBUG");
                    if muted {
                        hud.text_centered(sw, y + 162.0, 1.0, HUD_MUTE, "AUDIO MUTED");
                    }
                }
                Mode::StageClear => {
                    hud.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.01, 0.46]);
                    let w = 400.0;
                    let h = 200.0;
                    let x = (sw - w) * 0.5;
                    let y = (sh - h) * 0.5;
                    hud.panel(x, y, w, h, [0.012, 0.016, 0.028, 0.9], HUD_OK);
                    hud.text_centered(sw, y + 20.0, 3.0, HUD_OK, "STAGE CLEAR");
                    hud.text_centered(
                        sw,
                        y + 62.0,
                        1.0,
                        HUD_LINE,
                        &format!("{:02}  {stage_name}", stage + 1),
                    );
                    hud.text_centered(sw, y + 84.0, 2.0, HUD_ACCENT, &format!("SCORE {score:06}"));
                    hud.text_centered(
                        sw,
                        y + 114.0,
                        1.0,
                        HUD_LINE,
                        &format!("SHOTS LEFT {shots}   STAGE TIME {stage_time:.1}s"),
                    );
                    hud.text_centered(
                        sw,
                        y + 144.0,
                        2.0,
                        [0.96, 0.98, 1.0, 1.0],
                        "ENTER TO CONTINUE",
                    );
                    hud.text_centered(sw, y + 172.0, 1.0, HUD_DIM, "R TO REPLAY STAGE");
                }
                Mode::Victory | Mode::GameOver => {
                    hud.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.01, 0.52]);
                    let w = 420.0;
                    let h = 216.0;
                    let x = (sw - w) * 0.5;
                    let y = (sh - h) * 0.5;
                    let (accent, heading, subtitle) = if phase == Mode::Victory {
                        (HUD_OK, "VICTORY", "ALL CORES SHATTERED")
                    } else {
                        (HUD_MUTE, "GAME OVER", "OUT OF ORBS")
                    };
                    hud.panel(x, y, w, h, [0.012, 0.016, 0.028, 0.92], accent);
                    hud.text_centered(sw, y + 20.0, 3.0, accent, heading);
                    hud.text_centered(sw, y + 62.0, 1.0, HUD_LINE, subtitle);
                    hud.text_centered(sw, y + 86.0, 2.0, HUD_ACCENT, &format!("SCORE {score:06}"));
                    hud.text_centered(
                        sw,
                        y + 116.0,
                        1.0,
                        HUD_LINE,
                        &format!("{stage_label}   SHOTS LEFT {shots}   TIME {stage_time:.1}s"),
                    );
                    hud.text_centered(
                        sw,
                        y + 150.0,
                        2.0,
                        [0.96, 0.98, 1.0, 1.0],
                        "ENTER OR R TO RESTART",
                    );
                    hud.text_centered(sw, y + 182.0, 1.0, HUD_DIM, "F2 PRESET  F3 DEBUG  V MUTE");
                }
            }
        }

        {
            let debug = ctx.renderer.debug_draw_mut();
            debug.clear();
            if debug_on {
                debug.draw_physics_world(&self.world, &self.physics);
                if self.pulse_feedback_timer > 0.0 {
                    if let Some((origin, point, normal)) = self.pulse_feedback {
                        debug.line(origin, point, [1.0, 0.92, 0.25, 0.9]);
                        let normal = normal.normalize_or_zero();
                        debug.line(point, point + normal * 0.45, [1.0, 0.3, 0.85, 0.9]);
                    }
                }
            }
        }

        ctx.renderer.draw_world(&self.world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_tag(world: &World, tag: &str) -> usize {
        world
            .entities()
            .iter()
            .filter(|entity| entity.tag == tag)
            .count()
    }

    fn first_core_id(world: &World) -> EntityId {
        world
            .entities()
            .iter()
            .find(|entity| entity.tag == "core")
            .map(|entity| entity.id)
            .expect("stage has a core")
    }

    #[test]
    fn stages_spawn_valid_entities_cores_bodies_and_constraint() {
        for stage in 0..STAGE_COUNT {
            let mut game = MonolithGame::default();
            game.reset_stage(stage, Mode::Playing);
            assert_eq!(game.stage, stage);
            assert_eq!(game.phase, Mode::Playing);
            assert_eq!(game.world.phase, GamePhase::Playing);
            assert!(!game.world.entities().is_empty());
            assert_eq!(game.remaining_cores(), STAGE_CORES[stage]);
            assert_eq!(count_tag(&game.world, "core"), STAGE_CORES[stage]);
            assert_eq!(game.world.point_lights.len(), 2 + STAGE_CORES[stage]);
            assert_eq!(game.shots_left, STAGE_SHOTS[stage]);

            let collider_count = game
                .world
                .entities()
                .iter()
                .filter(|entity| entity.collider.is_some())
                .count();
            assert!(game.physics.is_available());
            assert_eq!(game.physics.body_count(), collider_count);
            for core in game.world.entities().iter().filter(|e| e.tag == "core") {
                assert!(game.physics.contains_entity(core.id));
                assert!(core.collider.is_some());
            }
            if stage == 1 {
                assert!(game.constraint.is_some());
                assert_eq!(game.physics.constraint_count(), 1);
            } else {
                assert!(game.constraint.is_none());
                assert_eq!(game.physics.constraint_count(), 0);
            }
        }
    }

    #[test]
    fn reset_and_stage_switches_leak_no_entities_lights_bodies_or_constraints() {
        let mut game = MonolithGame::default();
        for stage in 0..STAGE_COUNT {
            game.reset_stage(stage, Mode::Playing);
            let entities = game.world.entities().len();
            let lights = game.world.point_lights.len();
            let bodies = game.physics.body_count();
            let constraints = game.physics.constraint_count();
            let expected_constraints = if stage == 1 { 1 } else { 0 };
            assert_eq!(constraints, expected_constraints);

            // Add an extra dynamic body outside the stage layout, then reset.
            let extra = spawn_box(
                &mut game.world,
                "extra_orb",
                "orb",
                Vec3::new(0.0, 3.0, 5.0),
                Vec3::splat(0.36),
                [1.0, 1.0, 1.0, 1.0],
                box_collider(false, 1.0, 0.4, 0.4, 0.05, true),
                None,
            );
            game.physics.sync_from_world(&game.world);
            let extra_light = PointLight {
                position: Vec3::new(0.0, 8.0, 0.0),
                color: Vec3::new(1.0, 1.0, 1.0),
                intensity: 1.0,
                radius: 4.0,
            };
            game.world.add_point_light(extra_light);
            assert_eq!(game.physics.body_count(), bodies + 1);
            assert!(game.physics.contains_entity(extra));

            game.reset_stage(stage, Mode::Playing);
            assert_eq!(game.world.entities().len(), entities);
            assert_eq!(game.world.point_lights.len(), lights);
            assert_eq!(game.physics.body_count(), bodies);
            assert_eq!(game.physics.constraint_count(), constraints);
            assert!(!game.physics.contains_entity(extra));
            assert_eq!(game.score, 0);
            assert_eq!(game.stage_time, 0.0);
            assert_eq!(game.player_center, PLAYER_START);
        }
    }

    #[test]
    fn shatter_awards_score_combo_and_walks_playing_to_victory() {
        let mut game = MonolithGame::default();
        game.start_run();
        assert_eq!(game.phase, Mode::Playing);
        assert_eq!(game.stage, 0);
        assert_eq!(game.score, 0);

        // Falling core is a shatter candidate; shattering despawns and scores.
        let core_id = first_core_id(&game.world);
        if let Some(entity) = game.world.entity_by_id_mut(core_id) {
            entity.transform.position.y = SHATTER_Y - 0.1;
        }
        let candidates = game.shatter_candidates();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].0, core_id);
        assert!(game.shatter_core(core_id));
        assert!(!game.shatter_core(core_id));
        assert_eq!(game.phase, Mode::StageClear);
        assert_eq!(game.remaining_cores(), 0);
        assert_eq!(game.world.point_lights.len(), 2);
        assert!(!game.physics.contains_entity(core_id));
        assert_eq!(game.score, CORE_SCORE);
        assert!(!game.toast.is_empty());
        assert!(game.toast.contains("CORE SHATTERED"));

        // Advance to stage 2 (GATE), which registers its hinge constraint.
        game.advance_stage();
        assert_eq!(game.stage, 1);
        assert_eq!(game.phase, Mode::Playing);
        assert_eq!(game.score, CORE_SCORE);
        assert_eq!(game.score_at_stage_start, CORE_SCORE);
        assert_eq!(game.remaining_cores(), 2);
        assert_eq!(game.physics.constraint_count(), 1);
        assert_eq!(game.shots_left, STAGE_SHOTS[1]);

        // Speed-based shatter for the first core, then combo for the second.
        let first = first_core_id(&game.world);
        if let Some(entity) = game.world.entity_by_id_mut(first) {
            entity.velocity = Vec3::new(0.0, -SHATTER_SPEED - 0.5, 0.0);
        }
        assert_eq!(game.shatter_candidates().len(), 1);
        assert!(game.shatter_core(first));
        assert_eq!(game.phase, Mode::Playing);
        assert_eq!(game.combo_count, 1);
        let after_first = game.score;
        assert_eq!(after_first, CORE_SCORE * 2);

        let second = first_core_id(&game.world);
        assert!(game.shatter_core(second));
        assert_eq!(game.combo_count, 2);
        assert_eq!(game.toast, "CORE SHATTERED x2");
        assert_eq!(game.score, after_first + CORE_SCORE * 2);
        assert_eq!(game.phase, Mode::StageClear);

        // Advance to stage 3 (CITADEL): three cores, last one gives Victory.
        game.advance_stage();
        assert_eq!(game.stage, 2);
        assert_eq!(game.phase, Mode::Playing);
        assert_eq!(game.remaining_cores(), 3);
        assert_eq!(game.physics.constraint_count(), 0);
        for _ in 0..3 {
            let id = first_core_id(&game.world);
            assert!(game.shatter_core(id));
        }
        assert_eq!(game.phase, Mode::Victory);
        assert_eq!(game.world.phase, GamePhase::Victory);
        assert_eq!(game.remaining_cores(), 0);
        assert_eq!(game.world.point_lights.len(), 2);
        game.advance_stage();
        assert_eq!(game.phase, Mode::Victory);
        assert_eq!(game.stage, 2);
    }

    #[test]
    fn combo_and_toast_timers_decay() {
        let mut game = MonolithGame::default();
        game.start_run();
        let id = first_core_id(&game.world);
        assert!(game.shatter_core(id));
        assert_eq!(game.combo_count, 1);
        assert!(!game.toast.is_empty());
        game.tick_playing_timers(COMBO_WINDOW + 0.1);
        assert_eq!(game.combo_count, 0);
        assert_eq!(game.combo_timer, 0.0);
        assert!(game.toast.is_empty());
        assert!(game.stage_time > COMBO_WINDOW);
    }

    #[test]
    fn exhausting_shots_with_cores_left_reaches_game_over_and_restarts() {
        let mut game = MonolithGame::default();
        game.start_run();
        assert_eq!(game.shots_left, STAGE_SHOTS[0]);
        game.shots_left = 0;
        assert!(!game.tick_out_of_ammo(0.1));
        assert_eq!(game.phase, Mode::Playing);
        assert!(!game.tick_out_of_ammo(OUT_OF_AMMO_GRACE - 0.2));
        assert_eq!(game.phase, Mode::Playing);
        assert!(game.tick_out_of_ammo(0.2));
        assert_eq!(game.phase, Mode::GameOver);
        assert_eq!(game.world.phase, GamePhase::GameOver);
        assert!(!game.tick_out_of_ammo(1.0));

        // A core shatter during grace must win over GameOver.
        let mut saved = MonolithGame::default();
        saved.start_run();
        saved.shots_left = 0;
        let id = first_core_id(&saved.world);
        assert!(saved.shatter_core(id));
        assert_eq!(saved.phase, Mode::StageClear);
        assert!(!saved.tick_out_of_ammo(10.0));
        assert_eq!(saved.phase, Mode::StageClear);

        // Restart from GameOver resets the full run; R restarts current stage.
        game.start_run();
        assert_eq!(game.phase, Mode::Playing);
        assert_eq!(game.stage, 0);
        assert_eq!(game.score, 0);
        assert_eq!(game.shots_left, STAGE_SHOTS[0]);
        assert_eq!(game.remaining_cores(), STAGE_CORES[0]);
    }

    #[test]
    fn restart_rolls_back_stage_score_and_keeps_banked_score() {
        let mut game = MonolithGame::default();
        game.start_run();
        let core = first_core_id(&game.world);
        assert!(game.shatter_core(core));
        game.advance_stage();
        assert_eq!(game.stage, 1);
        let banked = game.score_at_stage_start;
        let core = first_core_id(&game.world);
        assert!(game.shatter_core(core));
        assert!(game.score > banked);
        game.restart_current_stage();
        assert_eq!(game.stage, 1);
        assert_eq!(game.phase, Mode::Playing);
        assert_eq!(game.score, banked);
        assert_eq!(game.remaining_cores(), 2);
        assert_eq!(game.physics.constraint_count(), 1);
    }

    #[test]
    fn pause_resume_and_focus_loss_pause_work() {
        let mut game = MonolithGame::default();
        assert_eq!(game.phase, Mode::Menu);
        game.pause_on_focus_loss();
        assert_eq!(game.phase, Mode::Menu);

        game.start_run();
        game.pause_run();
        assert_eq!(game.phase, Mode::Paused);
        assert_eq!(game.world.phase, GamePhase::Paused);
        assert!(!game.world.is_playing());
        game.resume_run();
        assert_eq!(game.phase, Mode::Playing);
        assert!(game.world.is_playing());
        assert_eq!(game.world.phase, GamePhase::Playing);

        game.pause_on_focus_loss();
        assert_eq!(game.phase, Mode::Paused);
        game.pause_on_focus_loss();
        assert_eq!(game.phase, Mode::Paused);
        game.resume_run();
        assert_eq!(game.phase, Mode::Playing);
    }

    #[test]
    fn escape_action_pauses_in_play_and_exits_on_menus_and_end_screens() {
        let mut game = MonolithGame::default();
        assert_eq!(game.phase, Mode::Menu);
        assert_eq!(game.escape_action(), EscapeAction::Exit);

        game.start_run();
        assert_eq!(game.phase, Mode::Playing);
        assert_eq!(game.escape_action(), EscapeAction::Pause);

        game.pause_run();
        assert_eq!(game.phase, Mode::Paused);
        assert_eq!(game.escape_action(), EscapeAction::Resume);

        game.resume_run();
        let core = first_core_id(&game.world);
        assert!(game.shatter_core(core));
        assert_eq!(game.phase, Mode::StageClear);
        assert_eq!(game.escape_action(), EscapeAction::Consume);

        game.advance_stage();
        assert_eq!(game.stage, 1);
        for _ in 0..STAGE_CORES[1] {
            let id = first_core_id(&game.world);
            assert!(game.shatter_core(id));
        }
        assert_eq!(game.phase, Mode::StageClear);
        game.advance_stage();
        assert_eq!(game.stage, 2);
        for _ in 0..STAGE_CORES[2] {
            let id = first_core_id(&game.world);
            assert!(game.shatter_core(id));
        }
        assert_eq!(game.phase, Mode::Victory);
        assert_eq!(game.escape_action(), EscapeAction::Exit);

        let mut over = MonolithGame::default();
        over.start_run();
        over.shots_left = 0;
        assert!(over.tick_out_of_ammo(OUT_OF_AMMO_GRACE));
        assert_eq!(over.phase, Mode::GameOver);
        assert_eq!(over.escape_action(), EscapeAction::Exit);
    }

    #[test]
    fn stages_use_pbr_material_overrides_and_cap_lights() {
        for stage in 0..STAGE_COUNT {
            let mut game = MonolithGame::default();
            game.reset_stage(stage, Mode::Playing);
            let steel = game
                .world
                .entities()
                .iter()
                .find(|entity| entity.tag == "structure")
                .and_then(|entity| entity.material_override)
                .expect("structure has a material override");
            assert!(steel.metallic.unwrap_or(0.0) > 0.5);
            assert!(steel.roughness.unwrap_or(1.0) < 0.5);
            for core in game.world.entities().iter().filter(|e| e.tag == "core") {
                let material = core.material_override.expect("core material override");
                let emissive = material.emissive.expect("core emissive override");
                assert!(emissive[0] > 1.0 && emissive[1] > 0.5);
            }
            assert!(game.world.point_lights.len() <= MAX_POINT_LIGHTS);
        }
    }
}
