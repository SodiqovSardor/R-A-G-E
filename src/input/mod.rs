use std::collections::HashSet;

use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta};
use winit::keyboard::{KeyCode, PhysicalKey};

#[derive(Default)]
pub struct Input {
    keys_held: HashSet<KeyCode>,
    keys_pressed: HashSet<KeyCode>,
    keys_released: HashSet<KeyCode>,
    mouse_held: HashSet<MouseButton>,
    mouse_pressed: HashSet<MouseButton>,
    mouse_released: HashSet<MouseButton>,
    pub cursor_pos: (f32, f32),
    pub cursor_valid: bool,
    pub mouse_delta: (f32, f32),
    pub scroll_delta: f32,
    last_cursor: Option<(f32, f32)>,
    cursor_captured: bool,
}

impl Input {
    pub fn handle_key(&mut self, event: &KeyEvent) {
        if let PhysicalKey::Code(code) = event.physical_key {
            self.handle_key_code(code, event.state, event.repeat);
        }
    }

    pub fn handle_key_code(&mut self, code: KeyCode, state: ElementState, repeat: bool) {
        match state {
            ElementState::Pressed => {
                self.keys_held.insert(code);
                if !repeat {
                    self.keys_pressed.insert(code);
                }
            }
            ElementState::Released => {
                self.keys_held.remove(&code);
                self.keys_released.insert(code);
            }
        }
    }

    pub fn handle_mouse_button(&mut self, button: MouseButton, state: ElementState) {
        match state {
            ElementState::Pressed => {
                self.mouse_held.insert(button);
                self.mouse_pressed.insert(button);
            }
            ElementState::Released => {
                self.mouse_held.remove(&button);
                self.mouse_released.insert(button);
            }
        }
    }

    pub fn handle_cursor_moved(&mut self, x: f32, y: f32) {
        if let Some((last_x, last_y)) = self.last_cursor {
            if !self.cursor_captured {
                self.mouse_delta.0 += x - last_x;
                self.mouse_delta.1 += y - last_y;
            }
        }
        self.last_cursor = Some((x, y));
        self.cursor_pos = (x, y);
        self.cursor_valid = true;
    }

    pub fn handle_cursor_left(&mut self) {
        self.last_cursor = None;
        self.cursor_valid = false;
    }

    pub fn handle_mouse_motion(&mut self, dx: f32, dy: f32) {
        if self.cursor_captured {
            self.mouse_delta.0 += dx;
            self.mouse_delta.1 += dy;
        }
    }

    pub fn handle_scroll(&mut self, delta: MouseScrollDelta) {
        self.scroll_delta += match delta {
            MouseScrollDelta::LineDelta(_, y) => y,
            MouseScrollDelta::PixelDelta(pos) => pos.y as f32 / 60.0,
        };
    }

    pub fn set_cursor_captured(&mut self, captured: bool) {
        self.cursor_captured = captured;
        if captured {
            self.last_cursor = None;
        }
    }

    #[allow(dead_code)] // Public input state query reserved for games.
    pub fn is_cursor_captured(&self) -> bool {
        self.cursor_captured
    }

    #[allow(dead_code)] // Public frame hook reserved for game loops.
    pub fn begin_frame(&mut self) {
        self.clear_transient_state();
    }

    pub fn end_frame(&mut self) {
        self.clear_transient_state();
    }

    fn clear_transient_state(&mut self) {
        self.keys_pressed.clear();
        self.keys_released.clear();
        self.mouse_pressed.clear();
        self.mouse_released.clear();
        self.mouse_delta = (0.0, 0.0);
        self.scroll_delta = 0.0;
    }

    pub fn on_focus_lost(&mut self) {
        self.keys_held.clear();
        self.keys_pressed.clear();
        self.keys_released.clear();
        self.mouse_held.clear();
        self.mouse_pressed.clear();
        self.mouse_released.clear();
        self.mouse_delta = (0.0, 0.0);
        self.scroll_delta = 0.0;
        self.last_cursor = None;
        self.cursor_valid = false;
    }

    pub fn key_held(&self, key: KeyCode) -> bool {
        self.keys_held.contains(&key)
    }

    pub fn key_pressed(&self, key: KeyCode) -> bool {
        self.keys_pressed.contains(&key)
    }

    /// Return true once for a pending key press and clear that edge, so later
    /// substeps and `update` in the same frame do not see it again.
    pub fn consume_key_pressed(&mut self, key: KeyCode) -> bool {
        self.keys_pressed.remove(&key)
    }

    #[allow(dead_code)] // Public edge-triggered input query reserved for games.
    pub fn key_released(&self, key: KeyCode) -> bool {
        self.keys_released.contains(&key)
    }

    pub fn mouse_held(&self, button: MouseButton) -> bool {
        self.mouse_held.contains(&button)
    }

    pub fn mouse_pressed(&self, button: MouseButton) -> bool {
        self.mouse_pressed.contains(&button)
    }

    #[allow(dead_code)] // Public edge-triggered input query reserved for games.
    pub fn mouse_released(&self, button: MouseButton) -> bool {
        self.mouse_released.contains(&button)
    }

    pub fn is_key_down(&self, key: KeyCode) -> bool {
        self.key_held(key)
    }

    pub fn axis_2d(&self) -> (f32, f32) {
        let mut x = 0.0;
        let mut y = 0.0;
        if self.key_held(KeyCode::KeyD) || self.key_held(KeyCode::ArrowRight) {
            x += 1.0;
        }
        if self.key_held(KeyCode::KeyA) || self.key_held(KeyCode::ArrowLeft) {
            x -= 1.0;
        }
        if self.key_held(KeyCode::KeyW) || self.key_held(KeyCode::ArrowUp) {
            y += 1.0;
        }
        if self.key_held(KeyCode::KeyS) || self.key_held(KeyCode::ArrowDown) {
            y -= 1.0;
        }
        (x, y)
    }

    #[allow(dead_code)] // Public input axis helper reserved for games.
    pub fn vertical_axis(&self) -> f32 {
        let mut value = 0.0;
        if self.key_held(KeyCode::Space) {
            value += 1.0;
        }
        if self.key_held(KeyCode::ShiftLeft) || self.key_held(KeyCode::ShiftRight) {
            value -= 1.0;
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_press_hold_release_lifecycle() {
        let mut input = Input::default();
        input.handle_key_code(KeyCode::KeyW, ElementState::Pressed, false);
        assert!(input.key_held(KeyCode::KeyW));
        assert!(input.key_pressed(KeyCode::KeyW));
        assert!(!input.key_released(KeyCode::KeyW));

        input.end_frame();
        assert!(input.key_held(KeyCode::KeyW));
        assert!(!input.key_pressed(KeyCode::KeyW));

        input.handle_key_code(KeyCode::KeyW, ElementState::Pressed, true);
        assert!(!input.key_pressed(KeyCode::KeyW));
        assert!(input.key_held(KeyCode::KeyW));

        input.handle_key_code(KeyCode::KeyW, ElementState::Released, false);
        assert!(!input.key_held(KeyCode::KeyW));
        assert!(input.key_released(KeyCode::KeyW));

        input.end_frame();
        assert!(!input.key_released(KeyCode::KeyW));
    }

    #[test]
    fn focus_lost_clears_stuck_input() {
        let mut input = Input::default();
        input.handle_key_code(KeyCode::KeyW, ElementState::Pressed, false);
        input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);
        input.handle_cursor_moved(10.0, 20.0);
        input.handle_cursor_moved(15.0, 20.0);
        assert!(input.mouse_delta.0 > 0.0);

        input.on_focus_lost();
        assert!(!input.key_held(KeyCode::KeyW));
        assert!(!input.mouse_held(MouseButton::Left));
        assert_eq!(input.mouse_delta, (0.0, 0.0));
        assert!(!input.cursor_valid);
    }

    #[test]
    fn axes_and_mouse_buttons() {
        let mut input = Input::default();
        input.handle_key_code(KeyCode::KeyW, ElementState::Pressed, false);
        input.handle_key_code(KeyCode::KeyD, ElementState::Pressed, false);
        input.handle_key_code(KeyCode::Space, ElementState::Pressed, false);
        assert_eq!(input.axis_2d(), (1.0, 1.0));
        assert_eq!(input.vertical_axis(), 1.0);

        input.handle_mouse_button(MouseButton::Right, ElementState::Pressed);
        assert!(input.mouse_held(MouseButton::Right));
        assert!(input.mouse_pressed(MouseButton::Right));
        input.end_frame();
        assert!(input.mouse_held(MouseButton::Right));
        assert!(!input.mouse_pressed(MouseButton::Right));
        input.handle_mouse_button(MouseButton::Right, ElementState::Released);
        assert!(input.mouse_released(MouseButton::Right));
    }

    #[test]
    fn consume_key_pressed_fires_once_across_fixed_substeps_and_update() {
        let mut input = Input::default();
        input.handle_key_code(KeyCode::Space, ElementState::Pressed, false);

        // First fixed substep jumps and consumes the edge.
        assert!(input.consume_key_pressed(KeyCode::Space));
        // Later substeps and update do not see the same press again.
        assert!(!input.consume_key_pressed(KeyCode::Space));
        assert!(!input.key_pressed(KeyCode::Space));
        assert!(!input.consume_key_pressed(KeyCode::Space));
        // The key is still held until release.
        assert!(input.key_held(KeyCode::Space));

        // A new press in a later frame works again.
        input.end_frame();
        input.handle_key_code(KeyCode::Space, ElementState::Released, false);
        input.handle_key_code(KeyCode::Space, ElementState::Pressed, false);
        assert!(input.consume_key_pressed(KeyCode::Space));
    }
}
