use std::path::Path;

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::scene::entity::Entity;
use crate::scene::transform::Transform;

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
        }
    }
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

    pub fn progress(&self) -> f32 {
        if self.duration <= 0.0 {
            1.0
        } else {
            (self.elapsed / self.duration).clamp(0.0, 1.0)
        }
    }

    pub fn reset(&mut self) {
        self.elapsed = 0.0;
        self.running = true;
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
    pub entities: Vec<Entity>,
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
}

impl World {
    pub fn new() -> Self {
        Self {
            entities: Vec::new(),
            environment: EnvironmentSettings::default(),
            point_lights: Vec::new(),
            phase: GamePhase::Playing,
        }
    }

    pub fn spawn(&mut self, transform: Transform, mesh_id: usize) -> usize {
        self.entities.push(Entity::new(transform, mesh_id));
        self.entities.len() - 1
    }

    pub fn spawn_entity(&mut self, entity: Entity) -> usize {
        self.entities.push(entity);
        self.entities.len() - 1
    }

    pub fn clear(&mut self) {
        self.entities.clear();
        self.point_lights.clear();
    }

    pub fn entity(&self, index: usize) -> Option<&Entity> {
        self.entities.get(index)
    }

    pub fn entity_mut(&mut self, index: usize) -> Option<&mut Entity> {
        self.entities.get_mut(index)
    }

    pub fn find_by_name(&self, name: &str) -> Option<usize> {
        self.entities.iter().position(|entity| entity.name == name)
    }

    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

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

    /// Advance per-entity spin animations. Returns immediately when paused or not playing.
    pub fn update(&mut self, dt: f32) {
        if !self.is_playing() {
            return;
        }
        for entity in &mut self.entities {
            if entity.spin.length_squared() > 0.0 {
                entity.transform.rotation += entity.spin * dt;
            }
        }
    }

    pub fn to_scene_data(&self) -> SceneData {
        SceneData {
            environment: self.environment.clone(),
            point_lights: self.point_lights.clone(),
            phase: self.phase,
            entities: self.entities.clone(),
        }
    }

    pub fn from_scene_data(data: SceneData) -> Self {
        Self {
            entities: data.entities,
            environment: data.environment,
            point_lights: data.point_lights,
            phase: data.phase,
        }
    }

    pub fn save_scene(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let path = path.as_ref();
        let json = self.to_scene_data().to_json()?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|err| format!("create scene directory failed: {err}"))?;
            }
        }
        std::fs::write(path, json)
            .map_err(|err| format!("write scene {} failed: {err}", path.display()))
    }

    pub fn load_scene(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let json = std::fs::read_to_string(path)
            .map_err(|err| format!("read scene {} failed: {err}", path.display()))?;
        let data = SceneData::from_json(&json)?;
        Ok(Self::from_scene_data(data))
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
    fn phase_and_spin_update() {
        let mut world = World::new();
        let index = world.spawn_entity(
            Entity::new(Transform::default(), 0).with_spin(Vec3::new(0.0, 1.0, 0.0)),
        );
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
        let parsed = SceneData::from_json(&json).unwrap();
        assert_eq!(parsed, world.to_scene_data());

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
    fn missing_scene_returns_error_not_panic() {
        let missing = std::env::temp_dir().join("rage_scene_that_does_not_exist_12345.json");
        let _ = std::fs::remove_file(&missing);
        assert!(World::load_scene(&missing).is_err());
    }
}
