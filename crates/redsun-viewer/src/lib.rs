//! Window-independent state of the live project viewer.
//!
//! The viewer loads a project, simulates its first scene with the same fixed
//! step the headless commands use, and describes each frame as a draw list.
//! Keeping this apart from the window makes it testable without a display.

use std::path::{Path, PathBuf};

use redsun_core::StableId;
use redsun_core::project_io::load_project;
use redsun_core::scene::{SceneRuntime, TransformIntegrationSystem};
use redsun_core::simulation::FixedScheduler;
use redsun_render::drawlist::DrawList;
use redsun_render::scene2d::{Camera2D, build_draw_list};

/// Length of one simulation tick, in microseconds (about 60 ticks per second).
pub const TICK_MICROS: u32 = 16_666;
/// Most ticks run for one frame. Beyond this the simulation drops time instead
/// of trying to catch up, so a slow frame cannot snowball.
pub const MAX_TICKS_PER_FRAME: u64 = 5;
/// Size used to choose the first camera, before a window size is known.
const INITIAL_FIT_SIZE: u32 = 600;
const MAX_MM_PER_PIXEL: u32 = 1_000_000;

/// The simulated scene plus camera and playback controls.
pub struct ViewerState {
    directory: PathBuf,
    scene_id: StableId,
    scene: SceneRuntime,
    scheduler: FixedScheduler<SceneRuntime>,
    camera: Camera2D,
    paused: bool,
    accumulator_micros: u64,
    ticks: u64,
}

impl ViewerState {
    /// Loads the first scene (in stable ID order) of the project in `directory`.
    ///
    /// # Errors
    ///
    /// Returns a message when the project cannot be loaded or has no scenes.
    pub fn open(directory: &Path) -> Result<Self, String> {
        let mut project = load_project(directory).map_err(|error| error.to_string())?;
        let (scene_id, scene) = project
            .scenes_mut()
            .next()
            .ok_or_else(|| "project has no scenes".to_owned())?;
        let scene = scene.clone();
        let camera = Camera2D::fit(&scene, INITIAL_FIT_SIZE, INITIAL_FIT_SIZE);
        let mut scheduler =
            FixedScheduler::new(TICK_MICROS, 0).map_err(|error| error.to_string())?;
        scheduler
            .add_system(10, "transform-integration", TransformIntegrationSystem)
            .map_err(|error| error.to_string())?;
        Ok(Self {
            directory: directory.to_path_buf(),
            scene_id,
            scene,
            scheduler,
            camera,
            paused: false,
            accumulator_micros: 0,
            ticks: 0,
        })
    }

    /// Reloads the project from disk and restarts the simulation. The camera is
    /// refitted. On failure the current state is kept.
    ///
    /// # Errors
    ///
    /// Returns a message when the project can no longer be loaded.
    pub fn reset(&mut self) -> Result<(), String> {
        let paused = self.paused;
        *self = Self::open(&self.directory)?;
        self.paused = paused;
        Ok(())
    }

    /// Adds elapsed wall-clock time and runs the whole ticks it pays for.
    /// Returns how many ticks ran. While paused, time is discarded.
    pub fn advance_micros(&mut self, elapsed_micros: u64) -> u64 {
        if self.paused {
            self.accumulator_micros = 0;
            return 0;
        }
        self.accumulator_micros += elapsed_micros;
        let tick = u64::from(TICK_MICROS);
        let due = (self.accumulator_micros / tick).min(MAX_TICKS_PER_FRAME);
        for _ in 0..due {
            self.scheduler.tick(&mut self.scene);
        }
        self.ticks += due;
        self.accumulator_micros %= tick;
        due
    }

    /// Pauses or resumes the simulation.
    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
    }

    /// Whether the simulation is paused.
    #[must_use]
    pub const fn paused(&self) -> bool {
        self.paused
    }

    /// Ticks simulated since the project was opened or reset.
    #[must_use]
    pub const fn ticks(&self) -> u64 {
        self.ticks
    }

    /// The camera currently in use.
    #[must_use]
    pub const fn camera(&self) -> Camera2D {
        self.camera
    }

    /// Zooms in: each pixel covers half as many millimetres (at least one).
    pub fn zoom_in(&mut self) {
        self.camera.mm_per_pixel = (self.camera.mm_per_pixel / 2).max(1);
    }

    /// Zooms out: each pixel covers twice as many millimetres.
    pub fn zoom_out(&mut self) {
        self.camera.mm_per_pixel = self
            .camera
            .mm_per_pixel
            .saturating_mul(2)
            .min(MAX_MM_PER_PIXEL);
    }

    /// Moves the view by a number of pixels; positive X is right, positive Y is up.
    pub fn pan_pixels(&mut self, right: i32, up: i32) {
        let scale = i64::from(self.camera.mm_per_pixel);
        let shift = |center: i32, pixels: i32| {
            let moved = i64::from(center) + i64::from(pixels) * scale;
            i32::try_from(moved.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(center)
        };
        self.camera.center_x_mm = shift(self.camera.center_x_mm, right);
        self.camera.center_y_mm = shift(self.camera.center_y_mm, up);
    }

    /// Describes the current frame at the given size.
    ///
    /// # Errors
    ///
    /// Returns a message for an unsupported size.
    pub fn draw_list(&self, width: u32, height: u32) -> Result<DrawList, String> {
        build_draw_list(&self.scene, &self.camera, width, height)
            .map(|(list, _)| list)
            .map_err(|error| error.to_string())
    }

    /// One-line summary for the window title.
    #[must_use]
    pub fn title(&self) -> String {
        format!(
            "RedSun viewer - scene {} - tick {} - {} mm/px{}",
            self.scene_id,
            self.ticks,
            self.camera.mm_per_pixel,
            if self.paused { " - PAUSED" } else { "" }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn demo() -> ViewerState {
        ViewerState::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/render-demo"))
            .unwrap()
    }

    fn first_frame_bytes(state: &ViewerState) -> Vec<u8> {
        use redsun_render::renderer::{Renderer, SoftwareRenderer};
        let list = state.draw_list(128, 128).unwrap();
        SoftwareRenderer.render(&list).unwrap().pixels().to_vec()
    }

    #[test]
    fn whole_ticks_are_paid_for_by_elapsed_time() {
        let mut state = demo();
        assert_eq!(state.advance_micros(10_000), 0);
        assert_eq!(state.advance_micros(10_000), 1);
        assert_eq!(state.ticks(), 1);
        assert_eq!(state.advance_micros(16_666 * 2), 2);
    }

    #[test]
    fn a_slow_frame_is_capped_and_the_rest_dropped() {
        let mut state = demo();
        assert_eq!(state.advance_micros(10_000_000), MAX_TICKS_PER_FRAME);
        assert_eq!(state.advance_micros(0), 0);
    }

    #[test]
    fn pausing_freezes_the_simulation_and_discards_time() {
        let mut state = demo();
        state.toggle_pause();
        assert!(state.paused());
        assert_eq!(state.advance_micros(1_000_000), 0);
        state.toggle_pause();
        assert_eq!(state.advance_micros(0), 0);
    }

    #[test]
    fn simulation_moves_the_picture_and_reset_restores_it() {
        let mut state = demo();
        let before = first_frame_bytes(&state);
        for _ in 0..30 {
            state.advance_micros(u64::from(TICK_MICROS));
        }
        assert_ne!(first_frame_bytes(&state), before);
        state.reset().unwrap();
        assert_eq!(state.ticks(), 0);
        assert_eq!(first_frame_bytes(&state), before);
    }

    #[test]
    fn zoom_and_pan_change_the_camera_predictably() {
        let mut state = demo();
        let start = state.camera();
        state.zoom_out();
        assert_eq!(state.camera().mm_per_pixel, start.mm_per_pixel * 2);
        state.zoom_in();
        state.zoom_in();
        assert_eq!(state.camera().mm_per_pixel, (start.mm_per_pixel / 2).max(1));
        let scale = i32::try_from(state.camera().mm_per_pixel).unwrap();
        state.pan_pixels(10, -4);
        assert_eq!(state.camera().center_x_mm, start.center_x_mm + 10 * scale);
        assert_eq!(state.camera().center_y_mm, start.center_y_mm - 4 * scale);
    }

    #[test]
    fn zoom_in_never_reaches_zero() {
        let mut state = demo();
        for _ in 0..40 {
            state.zoom_in();
        }
        assert_eq!(state.camera().mm_per_pixel, 1);
    }

    #[test]
    fn a_missing_project_is_an_error() {
        assert!(ViewerState::open(Path::new("/definitely/not/a/project")).is_err());
    }
}
