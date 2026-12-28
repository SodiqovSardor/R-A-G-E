use std::time::{Duration, Instant};

use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::{CursorGrabMode, Window};

pub struct WindowConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub resizable: bool,
    /// Public window option reserved for games that boot with captured input.
    #[allow(dead_code)]
    pub start_captured: bool,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "R-A-G-E".to_string(),
            width: 1280,
            height: 720,
            resizable: true,
            start_captured: false,
        }
    }
}

pub fn create_window(event_loop: &ActiveEventLoop, config: &WindowConfig) -> Window {
    let attributes = Window::default_attributes()
        .with_title(config.title.clone())
        .with_inner_size(LogicalSize::new(config.width as f64, config.height as f64))
        .with_resizable(config.resizable);

    event_loop
        .create_window(attributes)
        .expect("Failed to create Wayland window")
}

/// Capture or release the pointer. Returns true only when the compositor
/// granted a lock or confine grab.
pub fn set_cursor_captured(window: &Window, captured: bool) -> bool {
    if captured {
        for mode in [CursorGrabMode::Locked, CursorGrabMode::Confined] {
            if window.set_cursor_grab(mode).is_ok() {
                let _ = window.set_cursor_visible(false);
                return true;
            }
        }
        eprintln!(
            "Warning: cursor lock/confine unavailable; hold left mouse button to look around."
        );
        let _ = window.set_cursor_visible(true);
        false
    } else {
        let _ = window.set_cursor_grab(CursorGrabMode::None);
        let _ = window.set_cursor_visible(true);
        false
    }
}

pub struct TitleUpdater {
    interval: Duration,
    last_update: Option<Instant>,
}

impl TitleUpdater {
    pub fn new(interval: Duration) -> Self {
        Self {
            interval,
            last_update: None,
        }
    }

    pub fn update(&mut self, window: &Window, title: &str) {
        let now = Instant::now();
        let due = self
            .last_update
            .map(|last| now.duration_since(last) >= self.interval)
            .unwrap_or(true);
        if due {
            window.set_title(title);
            self.last_update = Some(now);
        }
    }
}

impl Default for TitleUpdater {
    fn default() -> Self {
        Self::new(Duration::from_millis(350))
    }
}
