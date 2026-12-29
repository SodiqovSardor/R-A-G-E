use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::scene::transform::Transform;

pub const MESH_KEY_CUBE: &str = "builtin:cube";
pub const MESH_KEY_SPHERE: &str = "builtin:sphere";
pub const MESH_KEY_PLANE: &str = "builtin:plane";

/// Monotonic entity identifier. Never reused after an entity is despawned.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct EntityId(pub u64);

/// Optional per-entity PBR overrides. `None` fields keep the mesh material.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MaterialOverride {
    /// Metallic factor in `0..=1` overriding the material value.
    #[serde(default)]
    pub metallic: Option<f32>,
    /// Roughness factor in `0..=1` overriding the material value.
    #[serde(default)]
    pub roughness: Option<f32>,
    /// Emissive RGB (linear, HDR allowed) replacing the material emissive.
    #[serde(default)]
    pub emissive: Option<[f32; 3]>,
}

pub(crate) fn default_tint() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

pub(crate) fn default_visible() -> bool {
    true
}

pub(crate) fn default_spin() -> Vec3 {
    Vec3::ZERO
}

pub(crate) fn default_velocity() -> Vec3 {
    Vec3::ZERO
}

pub(crate) fn default_restitution() -> f32 {
    0.0
}

pub(crate) fn default_mass() -> f32 {
    1.0
}

pub(crate) fn default_friction() -> f32 {
    0.5
}

pub(crate) fn default_linear_damping() -> f32 {
    0.05
}

pub(crate) fn default_angular_damping() -> f32 {
    0.05
}

pub(crate) fn default_use_ccd() -> bool {
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ColliderShape {
    Box {
        half_extents: [f32; 3],
        offset: [f32; 3],
    },
    Sphere {
        radius: f32,
        offset: [f32; 3],
    },
    Capsule {
        /// Half height of the cylinder part, without the two end caps.
        half_height: f32,
        /// Radius of the cylinder and end caps.
        radius: f32,
        offset: [f32; 3],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collider {
    pub shape: ColliderShape,
    pub is_static: bool,
    pub is_trigger: bool,
    pub use_gravity: bool,
    /// Mass in kg for dynamic bodies. 0 or a negative value lets Jolt compute it
    /// from the shape density.
    #[serde(default = "default_mass")]
    pub mass: f32,
    /// Coulomb friction coefficient.
    #[serde(default = "default_friction")]
    pub friction: f32,
    /// Bounciness in `0..=1`. The entity's `restitution` is also used when larger.
    #[serde(default = "default_restitution")]
    pub restitution: f32,
    /// Linear velocity damping factor per second.
    #[serde(default = "default_linear_damping")]
    pub linear_damping: f32,
    /// Angular velocity damping factor per second.
    #[serde(default = "default_angular_damping")]
    pub angular_damping: f32,
    /// Use Jolt's linear-cast motion quality for fast bodies.
    #[serde(default = "default_use_ccd")]
    pub use_ccd: bool,
}

impl Default for Collider {
    fn default() -> Self {
        Self {
            shape: ColliderShape::Box {
                half_extents: [0.5, 0.5, 0.5],
                offset: [0.0, 0.0, 0.0],
            },
            is_static: false,
            is_trigger: false,
            use_gravity: true,
            mass: default_mass(),
            friction: default_friction(),
            restitution: default_restitution(),
            linear_damping: default_linear_damping(),
            angular_damping: default_angular_damping(),
            use_ccd: default_use_ccd(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub id: EntityId,
    pub name: String,
    pub tag: String,
    pub transform: Transform,
    pub mesh_id: usize,
    pub tint: [f32; 4],
    pub visible: bool,
    pub spin: Vec3,
    pub collider: Option<Collider>,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub restitution: f32,
    pub lifetime: Option<f32>,
    pub material_override: Option<MaterialOverride>,
    /// Optional renderer skin palette slot for skinned meshes; `None` keeps
    /// the static instanced path.
    pub skin_slot: Option<usize>,
}

impl Entity {
    pub fn new(transform: Transform, mesh_id: usize) -> Self {
        Self {
            id: EntityId(0),
            name: String::new(),
            tag: String::new(),
            transform,
            mesh_id,
            tint: default_tint(),
            visible: true,
            spin: default_spin(),
            collider: None,
            velocity: default_velocity(),
            angular_velocity: default_velocity(),
            restitution: default_restitution(),
            lifetime: None,
            material_override: None,
            skin_slot: None,
        }
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn with_tag(mut self, tag: impl Into<String>) -> Self {
        self.tag = tag.into();
        self
    }

    pub fn with_tint(mut self, tint: [f32; 4]) -> Self {
        self.tint = tint;
        self
    }

    pub fn with_spin(mut self, spin: Vec3) -> Self {
        self.spin = spin;
        self
    }

    pub fn with_visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    pub fn with_collider(mut self, collider: Collider) -> Self {
        self.collider = Some(collider);
        self
    }

    pub fn with_velocity(mut self, velocity: Vec3) -> Self {
        self.velocity = velocity;
        self
    }

    pub fn with_angular_velocity(mut self, angular_velocity: Vec3) -> Self {
        self.angular_velocity = angular_velocity;
        self
    }

    pub fn with_restitution(mut self, restitution: f32) -> Self {
        self.restitution = restitution;
        self
    }

    pub fn with_lifetime(mut self, lifetime: Option<f32>) -> Self {
        self.lifetime = lifetime;
        self
    }

    pub fn with_material_override(mut self, material_override: MaterialOverride) -> Self {
        self.material_override = Some(material_override);
        self
    }

    pub fn with_skin_slot(mut self, slot: usize) -> Self {
        self.skin_slot = Some(slot);
        self
    }
}

/// Serializable entity record used by [`crate::scene::world::SceneData`].
///
/// Stores a stable `mesh_key` string instead of a runtime `mesh_id`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntityData {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tag: String,
    pub transform: Transform,
    #[serde(default)]
    pub mesh_key: String,
    #[serde(default = "default_tint")]
    pub tint: [f32; 4],
    #[serde(default = "default_visible")]
    pub visible: bool,
    #[serde(default = "default_spin")]
    pub spin: Vec3,
    #[serde(default)]
    pub collider: Option<Collider>,
    #[serde(default = "default_velocity")]
    pub velocity: Vec3,
    #[serde(default = "default_velocity")]
    pub angular_velocity: Vec3,
    #[serde(default = "default_restitution")]
    pub restitution: f32,
    #[serde(default)]
    pub lifetime: Option<f32>,
    /// Optional per-entity PBR overrides; old scenes omit it.
    #[serde(default)]
    pub material_override: Option<MaterialOverride>,
    /// Optional skin palette slot; old scenes omit it.
    #[serde(default)]
    pub skin_slot: Option<usize>,
    /// Legacy integer mesh id accepted when reading older scene files.
    #[serde(rename = "mesh_id", default, skip_serializing)]
    pub legacy_mesh_id: Option<usize>,
}

impl EntityData {
    pub fn from_entity(entity: &Entity, mesh_key: String) -> Self {
        Self {
            name: entity.name.clone(),
            tag: entity.tag.clone(),
            transform: entity.transform,
            mesh_key,
            tint: entity.tint,
            visible: entity.visible,
            spin: entity.spin,
            collider: entity.collider,
            velocity: entity.velocity,
            angular_velocity: entity.angular_velocity,
            restitution: entity.restitution,
            lifetime: entity.lifetime,
            material_override: entity.material_override,
            skin_slot: entity.skin_slot,
            legacy_mesh_id: None,
        }
    }

    /// Return the stable mesh key, accepting legacy `mesh_id` files.
    pub fn effective_mesh_key(&self) -> &str {
        if !self.mesh_key.is_empty() {
            return &self.mesh_key;
        }
        if let Some(mesh_id) = self.legacy_mesh_id {
            return builtin_mesh_key(mesh_id).unwrap_or(MESH_KEY_CUBE);
        }
        MESH_KEY_CUBE
    }
}

pub fn builtin_mesh_key(mesh_id: usize) -> Option<&'static str> {
    match mesh_id {
        0 => Some(MESH_KEY_CUBE),
        1 => Some(MESH_KEY_SPHERE),
        2 => Some(MESH_KEY_PLANE),
        _ => None,
    }
}

pub fn builtin_mesh_id(mesh_key: &str) -> Option<usize> {
    match mesh_key {
        MESH_KEY_CUBE => Some(0),
        MESH_KEY_SPHERE => Some(1),
        MESH_KEY_PLANE => Some(2),
        _ => None,
    }
}
