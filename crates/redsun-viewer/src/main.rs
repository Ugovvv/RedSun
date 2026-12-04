//! Live viewer: opens a window showing a project's first scene, simulated in real time.
//!
//! Usage: `redsun-viewer <project-directory> [--frames N]`
//!
//! Keys: Space pause, R reload from disk, `+`/`-` or mouse wheel zoom, arrow keys pan,
//! Esc quit. `--frames N` closes the window after N frames and prints a summary,
//! which makes a quick automated smoke test possible.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use redsun_gfx_wgpu::window::{Presented, WindowRenderer};
use redsun_viewer::ViewerState;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

/// Pixels moved by one arrow-key press.
const PAN_STEP_PIXELS: i32 = 40;

struct App {
    state: ViewerState,
    window: Option<Arc<Window>>,
    renderer: Option<WindowRenderer>,
    last_frame: Instant,
    frames: u64,
    frame_limit: Option<u64>,
    failure: Option<String>,
}

impl App {
    fn fail(&mut self, event_loop: &ActiveEventLoop, message: String) {
        self.failure = Some(message);
        event_loop.exit();
    }

    fn redraw(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(window), Some(renderer)) = (&self.window, &mut self.renderer) else {
            return;
        };
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_frame);
        self.last_frame = now;
        self.state
            .advance_micros(u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX));

        let size = window.inner_size();
        renderer.resize(size.width, size.height);
        let (width, height) = renderer.size();
        let outcome = self
            .state
            .draw_list(width, height)
            .and_then(|list| renderer.present(&list).map_err(|error| error.to_string()));
        match outcome {
            Ok(Presented::Shown) => {
                self.frames += 1;
                // `is_multiple_of` needs a newer Rust than the 1.87 this crate supports.
                #[allow(clippy::manual_is_multiple_of)]
                let refresh_title = self.frames % 30 == 0;
                if refresh_title {
                    window.set_title(&self.state.title());
                }
            }
            Ok(Presented::Skipped) => {}
            Err(message) => return self.fail(event_loop, message),
        }
        if self.frame_limit.is_some_and(|limit| self.frames >= limit) {
            event_loop.exit();
        } else {
            window.request_redraw();
        }
    }

    fn key(&mut self, event_loop: &ActiveEventLoop, key: &Key) {
        match key {
            Key::Named(NamedKey::Escape) => event_loop.exit(),
            Key::Named(NamedKey::Space) => self.state.toggle_pause(),
            Key::Named(NamedKey::ArrowLeft) => self.state.pan_pixels(-PAN_STEP_PIXELS, 0),
            Key::Named(NamedKey::ArrowRight) => self.state.pan_pixels(PAN_STEP_PIXELS, 0),
            Key::Named(NamedKey::ArrowUp) => self.state.pan_pixels(0, PAN_STEP_PIXELS),
            Key::Named(NamedKey::ArrowDown) => self.state.pan_pixels(0, -PAN_STEP_PIXELS),
            Key::Character(text) => match text.as_str() {
                "+" | "=" => self.state.zoom_in(),
                "-" | "_" => self.state.zoom_out(),
                "r" | "R" => {
                    if let Err(message) = self.state.reset() {
                        eprintln!("reload failed, keeping the current scene: {message}");
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title(self.state.title())
            .with_inner_size(LogicalSize::new(960.0, 640.0));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => return self.fail(event_loop, format!("cannot open a window: {error}")),
        };
        let size = window.inner_size();
        match WindowRenderer::new(Arc::clone(&window), size.width, size.height) {
            Ok(renderer) => {
                println!(
                    "adapter: {}\nsurface format: {}",
                    renderer.adapter(),
                    renderer.format()
                );
                self.renderer = Some(renderer);
            }
            Err(error) => return self.fail(event_loop, error.to_string()),
        }
        self.last_frame = Instant::now();
        window.request_redraw();
        self.window = Some(window);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.key(event_loop, &event.logical_key);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(position) => position.y,
                };
                if lines > 0.0 {
                    self.state.zoom_in();
                } else if lines < 0.0 {
                    self.state.zoom_out();
                }
            }
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            _ => {}
        }
    }
}

fn parse_arguments() -> Result<(PathBuf, Option<u64>), String> {
    let mut arguments = std::env::args().skip(1);
    let directory = arguments
        .next()
        .ok_or("usage: redsun-viewer <project-directory> [--frames N]")?;
    let mut frame_limit = None;
    while let Some(argument) = arguments.next() {
        if argument == "--frames" {
            let value = arguments.next().ok_or("--frames needs a number")?;
            frame_limit = Some(
                value
                    .parse::<u64>()
                    .map_err(|_| "--frames needs a non-negative integer".to_owned())?,
            );
        } else {
            return Err(format!("unknown argument `{argument}`"));
        }
    }
    Ok((PathBuf::from(directory), frame_limit))
}

fn run() -> Result<(), String> {
    let (directory, frame_limit) = parse_arguments()?;
    let state = ViewerState::open(&directory)?;
    let event_loop = EventLoop::new().map_err(|error| format!("no window system: {error}"))?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        state,
        window: None,
        renderer: None,
        last_frame: Instant::now(),
        frames: 0,
        frame_limit,
        failure: None,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|error| error.to_string())?;
    println!(
        "closed after {} frame(s), {} tick(s)",
        app.frames,
        app.state.ticks()
    );
    app.failure.map_or(Ok(()), Err)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("redsun-viewer: {message}");
            ExitCode::FAILURE
        }
    }
}
