pub mod time;
pub mod window;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use winit::window::Window;

use crate::audio::Audio;
use crate::core::time::Time;
use crate::input::Input;
use crate::renderer::Renderer;

/// Resolve a path relative to the project's `assets/` directory.
///
/// Absolute paths are returned unchanged. Paths already rooted at `assets/`
/// are also accepted as-is relative to the project root.
pub fn asset_path(relative: &str) -> PathBuf {
    let path = Path::new(relative);
    if path.is_absolute() {
        return path.to_path_buf();
    }
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    if path.starts_with("assets") {
        manifest_dir.join(path)
    } else {
        manifest_dir.join("assets").join(path)
    }
}

/// Shared engine services passed to the active [`Game`].
pub struct EngineContext {
    pub renderer: Renderer,
    pub window: Arc<Window>,
    pub input: Input,
    pub time: Time,
    pub audio: Audio,
    pub exit_requested: bool,
}

/// Application/game callbacks driven by the engine event loop.
pub trait Game {
    fn init(&mut self, _ctx: &mut EngineContext) {}
    fn update(&mut self, _ctx: &mut EngineContext) {}
    fn fixed_update(&mut self, _ctx: &mut EngineContext, _fixed_dt: f32) {}
    fn render(&mut self, _ctx: &mut EngineContext) {}
    fn on_focus_lost(&mut self, _ctx: &mut EngineContext) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_path_resolves_relative_and_absolute_paths() {
        let relative = asset_path("models/example.glb");
        assert!(relative.ends_with(Path::new("assets/models/example.glb")));
        assert!(relative.is_absolute());

        let assets_rooted = asset_path("assets/audio/test.wav");
        assert!(assets_rooted.ends_with(Path::new("assets/audio/test.wav")));
        assert!(assets_rooted.is_absolute());

        let absolute = asset_path("/tmp/opencode/absolute.png");
        assert_eq!(absolute, PathBuf::from("/tmp/opencode/absolute.png"));
    }
}
