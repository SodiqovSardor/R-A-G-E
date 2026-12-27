pub mod time;
pub mod window;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use winit::window::Window;

use crate::audio::Audio;
use crate::core::time::Time;
use crate::input::Input;
use crate::renderer::Renderer;

fn join_asset_root(root: &Path, relative: &Path) -> PathBuf {
    if relative.starts_with("assets") {
        root.join(relative)
    } else {
        root.join("assets").join(relative)
    }
}

/// Resolve an asset path using an explicit lookup order.
///
/// Absolute paths are returned unchanged. For relative paths, existing files
/// are checked from the working directory first, then from the executable
/// directory, then from the project manifest directory.
pub fn resolve_asset_path(
    relative: &str,
    cwd: Option<&Path>,
    exe_dir: Option<&Path>,
    manifest_dir: &Path,
) -> PathBuf {
    let path = Path::new(relative);
    if path.is_absolute() {
        return path.to_path_buf();
    }
    let manifest_default = join_asset_root(manifest_dir, path);
    if let Some(cwd) = cwd {
        let candidate = join_asset_root(cwd, path);
        if candidate.exists() {
            return candidate;
        }
    }
    if let Some(exe_dir) = exe_dir {
        let candidate = join_asset_root(exe_dir, path);
        if candidate.exists() {
            return candidate;
        }
    }
    manifest_default
}

/// Resolve a path relative to the project's `assets/` directory.
///
/// Absolute paths are returned unchanged. Relative paths are checked from the
/// working directory, then the executable directory, then the project root.
/// Paths already rooted at `assets/` are also accepted.
pub fn asset_path(relative: &str) -> PathBuf {
    let cwd = std::env::current_dir().ok();
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    resolve_asset_path(relative, cwd.as_deref(), exe_dir.as_deref(), manifest_dir)
}

/// Resolve a compiled shader path for development and packaged builds.
pub fn shader_path(file_name: &str) -> PathBuf {
    let manifest_default = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("shaders")
        .join(file_name);
    if let Ok(cwd) = std::env::current_dir() {
        let candidate = cwd.join("shaders").join(file_name);
        if candidate.exists() {
            return candidate;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = dir.join("shaders").join(file_name);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    manifest_default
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

    #[test]
    fn asset_path_falls_back_from_cwd_to_exe_to_manifest() {
        let base = std::env::temp_dir().join(format!(
            "rage_asset_path_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        let cwd = base.join("cwd");
        let exe_dir = base.join("exe");
        let manifest_dir = base.join("manifest");
        std::fs::create_dir_all(exe_dir.join("assets/models")).unwrap();
        std::fs::create_dir_all(manifest_dir.join("assets/models")).unwrap();
        std::fs::write(exe_dir.join("assets/models/book.glb"), b"exe").unwrap();
        std::fs::write(manifest_dir.join("assets/models/book.glb"), b"manifest").unwrap();

        let from_exe = resolve_asset_path(
            "models/book.glb",
            Some(&cwd),
            Some(&exe_dir),
            &manifest_dir,
        );
        assert_eq!(from_exe, exe_dir.join("assets/models/book.glb"));

        std::fs::create_dir_all(cwd.join("assets/models")).unwrap();
        std::fs::write(cwd.join("assets/models/book.glb"), b"cwd").unwrap();
        let from_cwd = resolve_asset_path(
            "models/book.glb",
            Some(&cwd),
            Some(&exe_dir),
            &manifest_dir,
        );
        assert_eq!(from_cwd, cwd.join("assets/models/book.glb"));

        let from_manifest = resolve_asset_path(
            "models/missing.glb",
            Some(&cwd),
            Some(&exe_dir),
            &manifest_dir,
        );
        assert_eq!(from_manifest, manifest_dir.join("assets/models/missing.glb"));

        let absolute = resolve_asset_path(
            "/tmp/rage_absolute.xyz",
            Some(&cwd),
            Some(&exe_dir),
            &manifest_dir,
        );
        assert_eq!(absolute, PathBuf::from("/tmp/rage_absolute.xyz"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
