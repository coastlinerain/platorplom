use game::level::Level;
use macroquad::prelude::*;
use std::fmt;

/// The only level geometry the camera needs. Implemented for both the legacy
/// `game::level::Level` (remote/editor paths) and the `simulation::level::Level`
/// the rebuilt client `World` renders after Task 5 (Box 5.1). Keeping it a local
/// trait avoids a dependency from `camera` on either concrete level type.
pub trait LevelBounds {
    fn pixel_width(&self) -> f32;
    fn pixel_height(&self) -> f32;
}

impl LevelBounds for Level {
    fn pixel_width(&self) -> f32 {
        self.pixel_width()
    }

    fn pixel_height(&self) -> f32 {
        self.pixel_height()
    }
}

impl LevelBounds for simulation::level::Level {
    fn pixel_width(&self) -> f32 {
        self.pixel_width()
    }

    fn pixel_height(&self) -> f32 {
        self.pixel_height()
    }
}

impl fmt::Debug for GameCamera {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GameCamera")
            .field("cam", &self.cam)
            .field("smoothing", &self.smoothing)
            .field("current_target", &self.current_target)
            .finish()
    }
}

pub struct GameCamera {
    pub cam: Camera2D,
    pub smoothing: f32,
    pub current_target: Vec2,
    /// Viewport size in pixels, injected from the render loop via
    /// `set_viewport` so the camera has no macroquad window dependency
    /// (testable headlessly, matching the input decoupling in Box 2a).
    pub view_width: f32,
    pub view_height: f32,
}

impl GameCamera {
    pub fn new() -> Self {
        Self {
            cam: Camera2D::default(),
            smoothing: 0.15,
            current_target: vec2(0.0, 0.0),
            view_width: 1280.0,
            view_height: 720.0,
        }
    }

    /// Update the viewport dimensions the camera uses for centering and zoom.
    /// Called once per render frame by the GUI loop (which has a window); the
    /// camera itself never queries `screen_width`/`screen_height`.
    pub fn set_viewport(&mut self, width: f32, height: f32) {
        self.view_width = width;
        self.view_height = height;
    }

    pub fn update<L: LevelBounds>(&mut self, player_pos: Vec2, player_size: Vec2, level: &L) {
        let view_width = self.view_width / 2.0;
        let view_height = self.view_height / 2.0;

        let target_x = player_pos.x + player_size.x / 2.0;
        let target_y = player_pos.y + player_size.y / 2.0;

        self.current_target.x += (target_x - self.current_target.x) * self.smoothing;
        self.current_target.y += (target_y - self.current_target.y) * self.smoothing;

        let half_vw = view_width / 2.0;
        let half_vh = view_height / 2.0;

        let clamped_x = if level.pixel_width() < view_width {
            level.pixel_width() / 2.0 // Centrar en X
        } else {
            self.current_target
                .x
                .clamp(half_vw, level.pixel_width() - half_vw)
        };

        let clamped_y = if level.pixel_height() < view_height {
            level.pixel_height() / 2.0 // Centrar en Y
        } else {
            self.current_target
                .y
                .clamp(half_vh, level.pixel_height() - half_vh)
        };

        self.cam = Camera2D {
            target: vec2(clamped_x, clamped_y),
            zoom: vec2(2.0 / view_width, 2.0 / view_height),
            ..Default::default()
        };
    }

    pub fn apply(&self) {
        set_camera(&self.cam);
    }
}

impl Default for GameCamera {
    fn default() -> Self {
        Self::new()
    }
}
