//! Canonical, serializable simulation state.
//!
//! A snapshot is a pure value: it carries no map, no level data and no room
//! graph, so it is cheap to clone, compare and (in the headless crate) encode
//! to canonical bytes for determinism checks. Bullets carry no room: the level
//! a bullet advances in is derived from the owning player, not stored.

use glam::Vec2;

use crate::config::{BulletId, PlayerId};
use crate::room_graph::RoomCoords;

/// The whole dynamic state of a `World`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorldSnapshot {
    pub tick: u64,
    /// Ascending `id`.
    pub players: Vec<PlayerSnapshot>,
    /// Ascending `id`; only active bullets.
    pub bullets: Vec<BulletSnapshot>,
    pub next_bullet_id: BulletId,
}

/// One spawned player plus the per-player tick bookkeeping.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlayerSnapshot {
    pub id: PlayerId,
    pub pos: Vec2,
    pub vel: Vec2,
    pub w: f32,
    pub h: f32,
    pub dir: f32,
    pub grounded: bool,
    pub room: RoomCoords,
    pub last_input_seq: u16,
    pub shoot_cooldown: u8,
    pub room_change_cooldown: u8,
}

/// One active bullet. `owner_id` is the only link back to a room.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BulletSnapshot {
    pub id: BulletId,
    pub pos: Vec2,
    pub vel: Vec2,
    pub owner_id: PlayerId,
}
