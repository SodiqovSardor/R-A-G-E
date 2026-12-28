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

/// Return true when a file exists through the asset lookup layer.
pub fn asset_exists(relative: &str) -> bool {
    asset_path(relative).is_file()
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

/// Read an asset file through the single asset lookup layer.
///
/// A future embedded or APK asset backend only needs to replace this function
/// (and [`shader_path`]) so the rest of the engine keeps working.
pub fn read_asset_bytes(relative_path: &str) -> Result<Vec<u8>, String> {
    let path = asset_path(relative_path);
    std::fs::read(&path).map_err(|err| format!("failed to read asset {}: {err}", path.display()))
}

/// Read a compiled shader (`.spv`) through the single shader lookup layer.
pub fn read_shader_bytes(relative_path: &str) -> Result<Vec<u8>, String> {
    let path = shader_path(relative_path);
    std::fs::read(&path)
        .map_err(|err| format!("failed to read shader {}: {err}", path.display()))
}

/// Pick a writable-looking cache directory without assuming it exists.
///
/// Prefers `XDG_CACHE_HOME`, then `LOCALAPPDATA`, then `HOME/.cache`, and
/// finally a `.cache` folder beside `fallback_dir`. Paths are joined with
/// [`PathBuf`] so no platform separator is hardcoded.
pub fn cache_path_in(
    filename: &str,
    xdg_cache_home: Option<&str>,
    local_app_data: Option<&str>,
    home: Option<&str>,
    fallback_dir: &Path,
) -> PathBuf {
    fn non_empty(value: Option<&str>) -> Option<&str> {
        value.filter(|value| !value.trim().is_empty())
    }
    let base = if let Some(dir) = non_empty(xdg_cache_home) {
        PathBuf::from(dir)
    } else if let Some(dir) = non_empty(local_app_data) {
        PathBuf::from(dir)
    } else if let Some(dir) = non_empty(home) {
        PathBuf::from(dir).join(".cache")
    } else {
        fallback_dir.join(".cache")
    };
    base.join(filename)
}

/// Cache file path for engine data such as the pipeline cache.
///
/// The directory is not created here and may be read-only; callers must
/// ignore write errors.
pub fn cache_path(filename: &str) -> PathBuf {
    let xdg = std::env::var("XDG_CACHE_HOME").ok();
    let local_app_data = std::env::var("LOCALAPPDATA").ok();
    let home = std::env::var("HOME").ok();
    let fallback = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    cache_path_in(
        filename,
        xdg.as_deref(),
        local_app_data.as_deref(),
        home.as_deref(),
        &fallback,
    )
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

impl EngineContext {
    /// Capture or release the pointer on the window and keep `self.input` in
    /// sync with the result. Returns true only when capture was granted.
    pub fn set_cursor_captured(&mut self, captured: bool) -> bool {
        let captured = crate::core::window::set_cursor_captured(&self.window, captured);
        self.input.set_cursor_captured(captured);
        captured
    }
}

/// Application/game callbacks driven by the engine event loop.
pub trait Game {
    fn init(&mut self, _ctx: &mut EngineContext) {}
    fn update(&mut self, _ctx: &mut EngineContext) {}
    fn fixed_update(&mut self, _ctx: &mut EngineContext, _fixed_dt: f32) {}
    fn render(&mut self, _ctx: &mut EngineContext) {}
    fn on_focus_lost(&mut self, _ctx: &mut EngineContext) {}
    /// Called on a non-repeat Escape press before the key reaches `ctx.input`.
    /// Return true when the game handled it; return false to let the runner
    /// exit. Defaults to [`Self::handles_escape`], so existing games keep their
    /// previous behavior.
    fn on_escape(&mut self, _ctx: &mut EngineContext) -> bool {
        self.handles_escape()
    }
    /// Return true when the game handles Escape itself (for example pause)
    /// instead of the runner exiting on Escape.
    fn handles_escape(&self) -> bool {
        false
    }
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
    fn cache_path_prefers_platform_environment_then_fallback() {
        let fallback = Path::new("/tmp/rage-fallback");
        assert_eq!(
            cache_path_in("rage_pipeline.cache", Some("/xdg"), Some("/local"), Some("/home"), fallback),
            PathBuf::from("/xdg").join("rage_pipeline.cache")
        );
        assert_eq!(
            cache_path_in("rage_pipeline.cache", None, Some("/local"), Some("/home"), fallback),
            PathBuf::from("/local").join("rage_pipeline.cache")
        );
        assert_eq!(
            cache_path_in("rage_pipeline.cache", Some(""), None, Some("/home"), fallback),
            PathBuf::from("/home").join(".cache").join("rage_pipeline.cache")
        );
        assert_eq!(
            cache_path_in("rage_pipeline.cache", None, None, None, fallback),
            fallback.join(".cache").join("rage_pipeline.cache")
        );
        let resolved = cache_path("rage_pipeline.cache");
        assert!(resolved.ends_with("rage_pipeline.cache"));
        assert!(resolved.is_absolute());
    }

    #[test]
    fn read_asset_and_shader_bytes_report_missing_files() {
        assert!(read_asset_bytes("models/definitely_missing_rage_file.glb").is_err());
        assert!(read_shader_bytes("definitely_missing_rage_file.spv").is_err());
    }

    #[test]
    fn asset_exists_checks_files_quietly() {
        assert!(!asset_exists("models/definitely_missing_rage_file.glb"));
        assert!(asset_exists(
            "models/Closed Green Book. by Viyan_Yeah_me - oj3R7trZ1T.glb"
        ));
        let path = std::env::temp_dir().join(format!(
            "rage_asset_exists_test_{}_{}.bin",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::write(&path, b"x").unwrap();
        let key = path.to_string_lossy().into_owned();
        assert!(asset_exists(&key));
        let _ = std::fs::remove_file(&path);
        assert!(!asset_exists(&key));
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
