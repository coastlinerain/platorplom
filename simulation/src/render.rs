//! The renderer boundary.
//!
//! A `RenderFrame` is a presentation-only projection of one tick. It carries no
//! simulation state beyond what the renderer must draw, so a `Renderer` cannot
//! reach into the tick, read cooldowns or mutate anything.

use glam::Vec2;

use crate::config::{BulletId, PlayerId};
use crate::room_graph::RoomCoords;

/// One tick of presentation data.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderFrame {
    pub tick: u64,
    /// SPEC AMENDMENT (B1): the room whose level the renderer must draw.
    /// The renderer no longer owns the level matrix, so the frame names the
    /// room instead (see the spec's "Rendering" section).
    pub room: RoomCoords,
    /// Current tick; the renderer lerps it with `alpha`.
    pub local_player: Option<PlayerView>,
    /// Already interpolated and filtered to `room`; ascending `id`.
    pub remote_players: Vec<PlayerView>,
    /// Active bullets; ascending `id`.
    pub bullets: Vec<BulletView>,
    /// `[0, 1)` local interpolation factor.
    pub alpha: f32,
}

/// A player as the renderer sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerView {
    pub id: PlayerId,
    pub pos: Vec2,
    pub w: f32,
    pub h: f32,
    pub dir: f32,
}

/// A bullet as the renderer sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BulletView {
    pub id: BulletId,
    pub pos: Vec2,
    pub w: f32,
    pub h: f32,
    pub dir: f32,
}
