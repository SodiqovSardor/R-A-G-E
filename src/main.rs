mod assets;
mod audio;
mod core;
mod games;
mod input;
mod physics;
mod renderer;
mod scene;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use crate::core::time::Time;
use crate::core::window::{WindowConfig, create_window, set_cursor_captured};
use crate::core::{EngineContext, Game};
use crate::games::demo::DemoGame;
use crate::games::monolith::MonolithGame;
use crate::games::orb_rush::OrbRushGame;
use crate::games::template::TemplateGame;
use crate::games::{GameChoice, game_choice};
use crate::input::Input;
use crate::renderer::Renderer;
use winit::{
    application::ApplicationHandler,
    event::{DeviceEvent, ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    platform::wayland::EventLoopBuilderExtWayland,
    window::WindowId,
};

struct App<G: Game> {
    game: G,
    ctx: Option<EngineContext>,
}

impl<G: Game> App<G> {
    fn new(game: G) -> Self {
        Self { game, ctx: None }
    }
}

impl<G: Game> ApplicationHandler for App<G> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.ctx.is_some() {
            return;
        }
        let window = match catch_unwind(AssertUnwindSafe(|| {
            Arc::new(create_window(event_loop, &WindowConfig::default()))
        })) {
            Ok(window) => window,
            Err(_) => {
                eprintln!("Error: failed to create Wayland window; exiting.");
                event_loop.exit();
                return;
            }
        };
        let renderer = match catch_unwind(AssertUnwindSafe(|| Renderer::new(window.as_ref()))) {
            Ok(renderer) => renderer,
            Err(_) => {
                eprintln!("Error: Vulkan renderer initialization failed; exiting.");
                event_loop.exit();
                return;
            }
        };
        let mut ctx = EngineContext {
            window,
            renderer,
            input: Input::default(),
            time: Time::new(),
            audio: audio::Audio::new(),
            exit_requested: false,
        };
        self.game.init(&mut ctx);
        ctx.window.request_redraw();
        self.ctx = Some(ctx);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        let App { game, ctx } = self;

        if matches!(&event, WindowEvent::RedrawRequested) {
            let Some(ctx) = ctx.as_mut() else {
                return;
            };

            ctx.time.tick();
            loop {
                if !ctx.time.consume_fixed_step() {
                    break;
                }
                let fixed_dt = ctx.time.fixed_dt;
                game.fixed_update(ctx, fixed_dt);
            }
            game.update(ctx);

            if ctx.exit_requested {
                event_loop.exit();
                return;
            }

            game.render(ctx);
            ctx.input.end_frame();
            ctx.window.request_redraw();
            return;
        }

        let Some(ctx) = ctx.as_mut() else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && event.physical_key == PhysicalKey::Code(KeyCode::Escape)
                    && !game.handles_escape()
                {
                    event_loop.exit();
                    return;
                }
                ctx.input.handle_key(&event);
            }
            WindowEvent::CursorMoved { position, .. } => {
                ctx.input
                    .handle_cursor_moved(position.x as f32, position.y as f32);
            }
            WindowEvent::CursorLeft { .. } => ctx.input.handle_cursor_left(),
            WindowEvent::MouseInput { state, button, .. } => {
                ctx.input.handle_mouse_button(button, state);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                ctx.input.handle_scroll(delta);
            }
            WindowEvent::Focused(false) => {
                ctx.input.on_focus_lost();
                ctx.input.set_cursor_captured(false);
                let _ = set_cursor_captured(&ctx.window, false);
                game.on_focus_lost(ctx);
            }
            WindowEvent::Resized(size) => {
                ctx.renderer.resize(size.width, size.height);
                ctx.window.request_redraw();
            }
            _ => {}
        }
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        let Some(ctx) = self.ctx.as_mut() else {
            return;
        };
        if let DeviceEvent::MouseMotion { delta } = event {
            ctx.input
                .handle_mouse_motion(delta.0 as f32, delta.1 as f32);
        }
    }
}

fn run_game<G: Game>(game: G) {
    let event_loop = EventLoop::builder()
        .with_wayland()
        .build()
        .expect("Failed to create Wayland event loop");
    event_loop.set_control_flow(ControlFlow::Poll);

    let mut app = App::new(game);
    event_loop.run_app(&mut app).expect("Event loop failed");
}

fn main() {
    match game_choice(std::env::args().skip(1)) {
        GameChoice::OrbRush => run_game(OrbRushGame::default()),
        GameChoice::Demo => run_game(DemoGame::default()),
        GameChoice::Template => run_game(TemplateGame::default()),
        GameChoice::Monolith => run_game(MonolithGame::default()),
    }
}
