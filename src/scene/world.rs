use std::path::Path;

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::scene::entity::{
    Entity, EntityData, EntityId, MESH_KEY_CUBE, builtin_mesh_id, builtin_mesh_key,
};
use crate::scene::transform::Transform;

fn default_shadow_resolution() -> u32 {
    2048
}

fn default_bloom_mip_count() -> u32 {
    4
}

fn default_exposure() -> f32 {
    1.0
}

/// Lighting, atmosphere and gravity settings attached to a [`World`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EnvironmentSettings {
    pub clear_color: [f32; 4],
    pub ambient_color: Vec3,
    pub ambient_ground_factor: f32,
    pub sun_direction: Vec3,
    pub sun_color: Vec3,
    pub sun_intensity: f32,
    pub fog_enabled: bool,
    pub fog_color: Vec3,
    pub fog_start: f32,
    pub fog_end: f32,
    pub gravity: f32,
    /// Depth-only directional shadow map resolution. 0 disables shadows.
    #[serde(default = "default_shadow_resolution")]
    pub shadow_resolution: u32,
    /// Progressive bloom chain mip count in `0..=5`.
    #[serde(default = "default_bloom_mip_count")]
    pub bloom_mip_count: u32,
    /// HDR exposure multiplier applied by the tone-map pass.
    #[serde(default = "default_exposure")]
    pub exposure: f32,
    /// Inline post-ACES FXAA toggle. Old scenes without this field default to on.
    #[serde(default = "default_fxaa_enabled")]
    pub fxaa_enabled: bool,
}

impl Default for EnvironmentSettings {
    fn default() -> Self {
        Self {
            clear_color: [0.06, 0.08, 0.14, 1.0],
            ambient_color: Vec3::new(0.22, 0.26, 0.34),
            ambient_ground_factor: 0.35,
            sun_direction: Vec3::new(0.45, 0.80, 0.35).normalize(),
            sun_color: Vec3::new(1.0, 0.95, 0.85),
            sun_intensity: 1.1,
            fog_enabled: false,
            fog_color: Vec3::new(0.06, 0.08, 0.14),
            fog_start: 14.0,
            fog_end: 46.0,
            gravity: 9.8,
            shadow_resolution: default_shadow_resolution(),
            bloom_mip_count: default_bloom_mip_count(),
            exposure: default_exposure(),
            fxaa_enabled: default_fxaa_enabled(),
        }
    }
}

fn default_fxaa_enabled() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PointLight {
    pub position: Vec3,
    pub color: Vec3,
    pub intensity: f32,
    pub radius: f32,
}

impl Default for PointLight {
    fn default() -> Self {
        Self {
            position: Vec3::new(0.0, 1.0, 0.0),
            color: Vec3::ONE,
            intensity: 1.0,
            radius: 8.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GamePhase {
    Menu,
    #[default]
    Playing,
    Paused,
    GameOver,
    Victory,
}

impl GamePhase {
    pub fn is_playing(self) -> bool {
        matches!(self, Self::Playing)
    }

    #[allow(dead_code)] // Public game-phase query reserved for games.
    pub fn is_paused(self) -> bool {
        matches!(self, Self::Paused)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Menu => "menu",
            Self::Playing => "playing",
            Self::Paused => "paused",
            Self::GameOver => "game over",
            Self::Victory => "victory",
        }
    }
}

/// Count-up gameplay timer. Clamps at its duration once finished.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timer {
    pub duration: f32,
    pub elapsed: f32,
    pub running: bool,
}

impl Timer {
    pub fn new(duration: f32) -> Self {
        Self {
            duration: duration.max(0.0),
            elapsed: 0.0,
            running: true,
        }
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        if self.running && self.elapsed < self.duration {
            self.elapsed = (self.elapsed + dt.max(0.0)).min(self.duration);
        }
        self.finished()
    }

    pub fn finished(&self) -> bool {
        self.elapsed >= self.duration
    }

    pub fn remaining(&self) -> f32 {
        (self.duration - self.elapsed).max(0.0)
    }

    #[allow(dead_code)] // Public timer helper reserved for HUD bars in games.
    pub fn progress(&self) -> f32 {
        if self.duration <= 0.0 {
            1.0
        } else {
            (self.elapsed / self.duration).clamp(0.0, 1.0)
        }
    }

    #[allow(dead_code)] // Public timer helper reserved for games.
    pub fn reset(&mut self) {
        self.elapsed = 0.0;
        self.running = true;
    }

    /// Add extra time by extending the timer duration.
    pub fn add_time(&mut self, seconds: f32) {
        if seconds.is_finite() && seconds > 0.0 {
            self.duration += seconds;
        }
    }

    pub fn pause(&mut self) {
        self.running = false;
    }

    pub fn resume(&mut self) {
        self.running = true;
    }
}

/// Serialized snapshot of everything needed to restore a scene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneData {
    pub environment: EnvironmentSettings,
    pub point_lights: Vec<PointLight>,
    pub phase: GamePhase,
    pub entities: Vec<EntityData>,
}

impl Default for SceneData {
    fn default() -> Self {
        Self {
            environment: EnvironmentSettings::default(),
            point_lights: Vec::new(),
            phase: GamePhase::default(),
            entities: Vec::new(),
        }
    }
}

impl SceneData {
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|err| format!("scene serialize failed: {err}"))
    }

    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|err| format!("scene parse failed: {err}"))
    }
}

/// Vector-backed game world.
#[derive(Clone, Debug, PartialEq)]
pub struct World {
    pub entities: Vec<Entity>,
    pub environment: EnvironmentSettings,
    pub point_lights: Vec<PointLight>,
    pub phase: GamePhase,
    next_entity_id: u64,
}

impl World {
    pub fn new() -> Self {
        Self {
            entities: Vec::new(),
            environment: EnvironmentSettings::default(),
            point_lights: Vec::new(),
            phase: GamePhase::Playing,
            next_entity_id: 1,
        }
    }

    fn allocate_entity_id(&mut self) -> EntityId {
        let id = EntityId(self.next_entity_id);
        self.next_entity_id += 1;
        id
    }

    #[allow(dead_code)] // Public scene builder helper reserved for games and tests.
    pub fn spawn(&mut self, transform: Transform, mesh_id: usize) -> usize {
        self.spawn_entity(Entity::new(transform, mesh_id))
    }

    pub fn spawn_entity(&mut self, mut entity: Entity) -> usize {
        entity.id = self.allocate_entity_id();
        self.entities.push(entity);
        self.entities.len() - 1
    }

    pub fn despawn(&mut self, id: EntityId) -> bool {
        if let Some(index) = self.entities.iter().position(|entity| entity.id == id) {
            self.entities.remove(index);
            true
        } else {
            false
        }
    }

    #[allow(dead_code)] // Public scene helper reserved for games and tests.
    pub fn clear(&mut self) {
        self.entities.clear();
        self.point_lights.clear();
    }

    #[allow(dead_code)] // Public indexed entity query reserved for games and tests.
    pub fn entity(&self, index: usize) -> Option<&Entity> {
        self.entities.get(index)
    }

    #[allow(dead_code)] // Public indexed entity query reserved for games and tests.
    pub fn entity_mut(&mut self, index: usize) -> Option<&mut Entity> {
        self.entities.get_mut(index)
    }

    pub fn entity_by_id(&self, id: EntityId) -> Option<&Entity> {
        self.entities.iter().find(|entity| entity.id == id)
    }

    pub fn entity_by_id_mut(&mut self, id: EntityId) -> Option<&mut Entity> {
        self.entities.iter_mut().find(|entity| entity.id == id)
    }

    #[allow(dead_code)] // Public scene lookup reserved for games and tests.
    pub fn find_by_name(&self, name: &str) -> Option<usize> {
        self.entities.iter().position(|entity| entity.name == name)
    }

    #[allow(dead_code)] // Public scene lookup reserved for games and tests.
    pub fn find_by_tag(&self, tag: &str) -> Option<usize> {
        self.entities.iter().position(|entity| entity.tag == tag)
    }

    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    #[allow(dead_code)] // Public scene slice accessor reserved for games and tests.
    pub fn entities_mut(&mut self) -> &mut [Entity] {
        &mut self.entities
    }

    pub fn add_point_light(&mut self, light: PointLight) -> usize {
        self.point_lights.push(light);
        self.point_lights.len() - 1
    }

    pub fn set_phase(&mut self, phase: GamePhase) {
        self.phase = phase;
    }

    pub fn is_playing(&self) -> bool {
        self.phase.is_playing()
    }

    /// Advance per-entity spin animations and lifetimes. Returns the ids of
    /// entities that expired and were removed this call. Does nothing when
    /// paused or not playing.
    pub fn update(&mut self, dt: f32) -> Vec<EntityId> {
        if !self.is_playing() {
            return Vec::new();
        }
        let dt = dt.max(0.0);
        for entity in &mut self.entities {
            if entity.spin.length_squared() > 0.0 {
                entity.transform.rotation += entity.spin * dt;
            }
            if let Some(lifetime) = &mut entity.lifetime {
                *lifetime -= dt;
            }
        }
        let mut expired = Vec::new();
        self.entities.retain(|entity| {
            let keep = entity.lifetime.map_or(true, |lifetime| lifetime > 0.0);
            if !keep {
                expired.push(entity.id);
            }
            keep
        });
        expired
    }

    #[allow(dead_code)] // Public serialization helper reserved for games and tests.
    pub fn to_scene_data(&self) -> SceneData {
        self.to_scene_data_with(|mesh_id| builtin_mesh_key(mesh_id).map(str::to_string))
    }

    pub fn to_scene_data_with<F>(&self, mut mesh_key_of: F) -> SceneData
    where
        F: FnMut(usize) -> Option<String>,
    {
        let entities = self
            .entities
            .iter()
            .map(|entity| {
                let mesh_key = mesh_key_of(entity.mesh_id).unwrap_or_else(|| {
                    eprintln!(
                        "Warning: no mesh key for mesh_id {} on entity {:?}; using {MESH_KEY_CUBE}.",
                        entity.mesh_id, entity.name
                    );
                    MESH_KEY_CUBE.to_string()
                });
                EntityData::from_entity(entity, mesh_key)
            })
            .collect();
        SceneData {
            environment: self.environment.clone(),
            point_lights: self.point_lights.clone(),
            phase: self.phase,
            entities,
        }
    }

    #[allow(dead_code)] // Public deserialization helper reserved for games and tests.
    pub fn from_scene_data(data: SceneData) -> Self {
        Self::from_scene_data_with(data, |_| None)
    }

    pub fn from_scene_data_with<F>(data: SceneData, mut resolve_mesh_key: F) -> Self
    where
        F: FnMut(&str) -> Option<usize>,
    {
        let mut world = Self::new();
        world.environment = data.environment;
        world.point_lights = data.point_lights;
        world.phase = data.phase;
        for entity_data in data.entities {
            let key = entity_data.effective_mesh_key().to_string();
            let mesh_id = match builtin_mesh_id(&key) {
                Some(mesh_id) => mesh_id,
                None => match resolve_mesh_key(&key) {
                    Some(mesh_id) => mesh_id,
                    None => {
                        eprintln!(
                            "Warning: failed to load mesh key {key:?}; falling back to {MESH_KEY_CUBE}."
                        );
                        builtin_mesh_id(MESH_KEY_CUBE).unwrap_or(0)
                    }
                },
            };
            let mut entity = Entity::new(entity_data.transform, mesh_id)
                .with_name(entity_data.name)
                .with_tag(entity_data.tag)
                .with_tint(entity_data.tint)
                .with_visible(entity_data.visible)
                .with_spin(entity_data.spin);
            entity.collider = entity_data.collider;
            entity.velocity = entity_data.velocity;
            entity.angular_velocity = entity_data.angular_velocity;
            entity.restitution = entity_data.restitution;
            entity.lifetime = entity_data.lifetime;
            entity.material_override = entity_data.material_override;
            entity.skin_slot = entity_data.skin_slot;
            entity.id = world.allocate_entity_id();
            world.entities.push(entity);
        }
        world
    }

    #[allow(dead_code)] // Public compatibility scene-save helper reserved for games.
    pub fn save_scene(&self, path: impl AsRef<Path>) -> Result<(), String> {
        self.save_scene_with(path, |mesh_id| {
            builtin_mesh_key(mesh_id).map(str::to_string)
        })
    }

    pub fn save_scene_with<F>(&self, path: impl AsRef<Path>, mesh_key_of: F) -> Result<(), String>
    where
        F: FnMut(usize) -> Option<String>,
    {
        let path = path.as_ref();
        let json = self.to_scene_data_with(mesh_key_of).to_json()?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|err| format!("create scene directory failed: {err}"))?;
            }
        }
        std::fs::write(path, json)
            .map_err(|err| format!("write scene {} failed: {err}", path.display()))
    }

    #[allow(dead_code)] // Public compatibility scene-load helper reserved for games.
    pub fn load_scene(path: impl AsRef<Path>) -> Result<Self, String> {
        Self::load_scene_with(path, |_| None)
    }

    pub fn load_scene_with<F>(path: impl AsRef<Path>, resolve_mesh_key: F) -> Result<Self, String>
    where
        F: FnMut(&str) -> Option<usize>,
    {
        let path = path.as_ref();
        let json = std::fs::read_to_string(path)
            .map_err(|err| format!("read scene {} failed: {err}", path.display()))?;
        let data = SceneData::from_json(&json)?;
        Ok(Self::from_scene_data_with(data, resolve_mesh_key))
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_light() -> PointLight {
        PointLight {
            position: Vec3::new(1.0, 2.0, 3.0),
            color: Vec3::new(1.0, 0.5, 0.25),
            intensity: 2.0,
            radius: 6.0,
        }
    }

    #[test]
    fn timer_counts_up_and_finishes() {
        let mut timer = Timer::new(1.0);
        assert!(!timer.tick(0.25));
        assert!((timer.remaining() - 0.75).abs() < 1e-5);
        assert!((timer.progress() - 0.25).abs() < 1e-5);
        assert!(timer.tick(2.0));
        assert!(timer.finished());
        assert_eq!(timer.remaining(), 0.0);
        timer.reset();
        assert!(!timer.finished());
    }

    #[test]
    fn timer_add_time_extends_remaining_time() {
        let mut timer = Timer::new(60.0);
        timer.tick(10.0);
        timer.add_time(2.5);
        assert!((timer.remaining() - 52.5).abs() < 1e-5);
        timer.add_time(-5.0);
        timer.add_time(f32::NAN);
        assert!((timer.duration - 62.5).abs() < 1e-5);
    }

    #[test]
    fn phase_and_spin_update() {
        let mut world = World::new();
        let index = world.spawn_entity(
            Entity::new(Transform::default(), 0).with_spin(Vec3::new(0.0, 1.0, 0.0)),
        );
        assert_eq!(world.entities()[index].id, EntityId(1));
        world.update(0.5);
        assert!((world.entities()[index].transform.rotation.y - 0.5).abs() < 1e-5);
        world.set_phase(GamePhase::Paused);
        world.update(0.5);
        assert!((world.entities()[index].transform.rotation.y - 0.5).abs() < 1e-5);
    }

    #[test]
    fn scene_json_roundtrip_and_file_roundtrip() {
        let mut world = World::new();
        world.spawn_entity(
            Entity::new(
                Transform::from_position(Vec3::new(1.0, 2.0, 3.0)),
                1,
            )
            .with_name("crate")
            .with_tint([0.2, 0.4, 0.6, 1.0]),
        );
        world.add_point_light(test_light());
        world.environment.fog_enabled = true;
        world.set_phase(GamePhase::Victory);

        let json = world.to_scene_data().to_json().unwrap();
        assert!(json.contains("\"mesh_key\""));
        assert!(json.contains("\"builtin:sphere\""));
        assert!(!json.contains("\"mesh_id\""));
        let parsed = SceneData::from_json(&json).unwrap();
        assert_eq!(parsed, world.to_scene_data());
        assert_eq!(parsed.entities[0].tag, "");

        let path = std::env::temp_dir().join(format!(
            "rage_scene_test_{}_{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        world.save_scene(&path).unwrap();
        let loaded = World::load_scene(&path).unwrap();
        assert_eq!(loaded, world);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn entity_ids_are_monotonic_and_not_reused() {
        let mut world = World::new();
        let first = world.spawn(Transform::default(), 0);
        let second = world.spawn(Transform::default(), 1);
        let third = world.spawn(Transform::default(), 2);
        let first_id = world.entities()[first].id;
        let second_id = world.entities()[second].id;
        let third_id = world.entities()[third].id;
        assert!(first_id < second_id && second_id < third_id);
        assert_eq!(world.entity_by_id(second_id).unwrap().mesh_id, 1);
        world.entity_by_id_mut(second_id).unwrap().tag = "hero".to_string();
        assert_eq!(world.entity_by_id(second_id).unwrap().tag, "hero");

        assert!(world.despawn(second_id));
        assert!(!world.despawn(second_id));
        assert!(world.entity_by_id(second_id).is_none());

        let fourth = world.spawn(Transform::default(), 0);
        let fourth_id = world.entities()[fourth].id;
        assert!(fourth_id > third_id);
        assert_ne!(fourth_id, second_id);
    }

    #[test]
    fn find_by_tag_and_spawn_helpers_work() {
        let mut world = World::new();
        world.spawn(
            Transform::default(),
            0,
        );
        let index = world.spawn_entity(
            Entity::new(Transform::default(), 1)
                .with_name("orb")
                .with_tag("pickup"),
        );
        assert_eq!(world.find_by_name("orb"), Some(index));
        assert_eq!(world.find_by_tag("pickup"), Some(index));
        assert_eq!(world.find_by_tag("missing"), None);
    }

    #[test]
    fn scene_json_accepts_missing_tag_and_legacy_mesh_id() {
        let json = r#"{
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
                "gravity": 9.8
            },
            "point_lights": [],
            "phase": "playing",
            "entities": [
                {
                    "name": "old_crate",
                    "transform": {
                        "position": [0.0, 0.5, 0.0],
                        "rotation": [0.0, 0.0, 0.0],
                        "scale": [1.0, 1.0, 1.0]
                    },
                    "mesh_id": 1,
                    "tint": [1.0, 1.0, 1.0, 1.0],
                    "visible": true,
                    "spin": [0.0, 0.0, 0.0]
                },
                {
                    "name": "old_body",
                    "transform": {
                        "position": [2.0, 1.0, 0.0],
                        "rotation": [0.0, 0.0, 0.0],
                        "scale": [1.0, 1.0, 1.0]
                    },
                    "mesh_key": "builtin:cube",
                    "velocity": [0.0, -1.0, 0.0],
                    "restitution": 0.2,
                    "collider": {
                        "shape": {"Box": {"half_extents": [0.5, 0.5, 0.5], "offset": [0.0, 0.0, 0.0]}},
                        "is_static": false,
                        "is_trigger": false,
                        "use_gravity": true
                    }
                }
            ]
        }"#;
        let data = SceneData::from_json(json).unwrap();
        // Old scene JSON without shadow/bloom/exposure/fxaa_enabled uses defaults.
        assert_eq!(data.environment.shadow_resolution, 2048);
        assert_eq!(data.environment.bloom_mip_count, 4);
        assert_eq!(data.environment.exposure, 1.0);
        assert!(data.environment.fxaa_enabled);
        assert_eq!(data.entities[0].tag, "");
        assert_eq!(data.entities[0].effective_mesh_key(), "builtin:sphere");
        assert_eq!(data.entities[0].collider, None);
        assert_eq!(data.entities[0].material_override, None);
        assert_eq!(data.entities[0].skin_slot, None);
        assert_eq!(data.entities[0].velocity, Vec3::ZERO);
        assert_eq!(data.entities[0].restitution, 0.0);
        assert_eq!(data.entities[0].lifetime, None);
        assert_eq!(data.entities[0].angular_velocity, Vec3::ZERO);
        assert_eq!(data.entities[0].transform.orientation, None);
        let legacy_collider = data.entities[1].collider.expect("old collider JSON");
        assert_eq!(legacy_collider.mass, 1.0);
        assert_eq!(legacy_collider.friction, 0.5);
        assert_eq!(legacy_collider.restitution, 0.0);
        assert_eq!(legacy_collider.linear_damping, 0.05);
        assert_eq!(legacy_collider.angular_damping, 0.05);
        assert!(!legacy_collider.use_ccd);
        assert_eq!(data.entities[1].angular_velocity, Vec3::ZERO);
        assert_eq!(data.entities[1].transform.orientation, None);
        let world = World::from_scene_data(data);
        assert_eq!(world.entities()[0].mesh_id, 1);
        assert_eq!(world.entities()[0].tag, "");
        assert_eq!(world.entities()[0].collider, None);
        assert_eq!(world.entities()[0].skin_slot, None);
        assert_eq!(world.entities()[0].velocity, Vec3::ZERO);
        assert_eq!(world.entities()[0].restitution, 0.0);
        assert_eq!(world.entities()[0].lifetime, None);
        assert_eq!(world.entities()[0].transform.orientation, None);
        assert_eq!(world.entities()[0].angular_velocity, Vec3::ZERO);
        assert_eq!(world.entities()[1].angular_velocity, Vec3::ZERO);
        assert_eq!(world.entities()[1].transform.orientation, None);
        assert_eq!(world.entities()[1].collider, Some(legacy_collider));
    }

    #[test]
    fn update_despawns_expired_lifetime_entities() {
        let mut world = World::new();
        let short = world.spawn_entity(
            Entity::new(Transform::default(), 0)
                .with_name("short")
                .with_lifetime(Some(0.5)),
        );
        let long = world.spawn_entity(
            Entity::new(Transform::default(), 0)
                .with_name("long")
                .with_lifetime(Some(2.0)),
        );
        let short_id = world.entities()[short].id;
        let long_id = world.entities()[long].id;

        world.update(0.25);
        assert!(world.entity_by_id(short_id).is_some());
        world.update(0.25);
        assert!(world.entity_by_id(short_id).is_none());
        assert!(world.entity_by_id(long_id).is_some());

        world.set_phase(GamePhase::Paused);
        world.update(5.0);
        assert!(world.entity_by_id(long_id).is_some());
    }

    #[test]
    fn scene_json_roundtrips_string_mesh_key_and_tag() {
        let mut world = World::new();
        world.spawn_entity(
            Entity::new(Transform::default(), 3)
                .with_name("book")
                .with_tag("collectible"),
        );
        let model_key = "models/book.glb";
        let data = world.to_scene_data_with(|_| Some(model_key.to_string()));
        let json = data.to_json().unwrap();
        assert!(json.contains(model_key));
        let parsed = SceneData::from_json(&json).unwrap();
        assert_eq!(parsed, data);
        let fresh = World::from_scene_data_with(parsed, |key| {
            if key == model_key { Some(7) } else { None }
        });
        assert_eq!(fresh.entities()[0].mesh_id, 7);
        assert_eq!(fresh.entities()[0].tag, "collectible");
        assert_eq!(fresh.entities()[0].id, EntityId(1));
    }

    #[test]
    fn material_override_roundtrips_and_old_json_defaults_to_none() {
        use crate::scene::entity::MaterialOverride;
        let override_ = MaterialOverride {
            metallic: Some(0.85),
            roughness: None,
            emissive: Some([3.4, 1.7, 0.5]),
        };
        let mut world = World::new();
        world.spawn_entity(
            Entity::new(Transform::default(), 0)
                .with_material_override(override_)
                .with_skin_slot(3),
        );
        let json = world.to_scene_data().to_json().unwrap();
        assert!(json.contains("material_override"));
        assert!(json.contains("skin_slot"));
        let parsed = SceneData::from_json(&json).unwrap();
        assert_eq!(parsed.entities[0].material_override, Some(override_));
        assert_eq!(parsed.entities[0].skin_slot, Some(3));
        let loaded = World::from_scene_data(parsed);
        assert_eq!(loaded.entities()[0].material_override, Some(override_));
        assert_eq!(loaded.entities()[0].skin_slot, Some(3));

        // Entity::new defaults to None and old scene JSON without the field
        // loads with None.
        let fresh = Entity::new(Transform::default(), 0);
        assert_eq!(fresh.material_override, None);
        assert_eq!(fresh.skin_slot, None);
        let old = r#"{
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
                "gravity": 9.8
            },
            "point_lights": [],
            "phase": "playing",
            "entities": [
                {
                    "name": "old",
                    "transform": {
                        "position": [0.0, 0.5, 0.0],
                        "rotation": [0.0, 0.0, 0.0],
                        "scale": [1.0, 1.0, 1.0]
                    },
                    "mesh_key": "builtin:cube"
                }
            ]
        }"#;
        let data = SceneData::from_json(old).unwrap();
        assert_eq!(data.entities[0].material_override, None);
        assert_eq!(data.entities[0].skin_slot, None);
        let loaded = World::from_scene_data(data);
        assert_eq!(loaded.entities()[0].material_override, None);
        assert_eq!(loaded.entities()[0].skin_slot, None);
    }

    #[test]
    fn update_reports_expired_entity_ids() {
        let mut world = World::new();
        let short = world.spawn_entity(
            Entity::new(Transform::default(), 0).with_lifetime(Some(0.2)),
        );
        let short_id = world.entities()[short].id;
        assert!(world.update(0.1).is_empty());
        assert_eq!(world.update(0.2), vec![short_id]);
        assert!(world.entity_by_id(short_id).is_none());
        assert!(world.update(1.0).is_empty());
    }

    #[test]
    fn missing_scene_returns_error_not_panic() {
        let missing = std::env::temp_dir().join("rage_scene_that_does_not_exist_12345.json");
        let _ = std::fs::remove_file(&missing);
        assert!(World::load_scene(&missing).is_err());
    }
}
