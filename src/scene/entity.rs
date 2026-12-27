use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::scene::transform::Transform;

fn default_tint() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

fn default_visible() -> bool {
    true
}

fn default_spin() -> Vec3 {
    Vec3::ZERO
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entity {
    pub name: String,
    pub transform: Transform,
    pub mesh_id: usize,
    #[serde(default = "default_tint")]
    pub tint: [f32; 4],
    #[serde(default = "default_visible")]
    pub visible: bool,
    #[serde(default = "default_spin")]
    pub spin: Vec3,
}

impl Entity {
    pub fn new(transform: Transform, mesh_id: usize) -> Self {
        Self {
            name: String::new(),
            transform,
            mesh_id,
            tint: default_tint(),
            visible: true,
            spin: default_spin(),
        }
    }

    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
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
}
