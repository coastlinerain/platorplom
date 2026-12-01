//! The events produced by one `step`.
//!
//! `SimulationOutput` is the write-side counterpart of `WorldSnapshot`: the
//! server adapter turns these events into packets, and the client adapter
//! applies them to its predicted world. It deliberately has **no**
//! `player_positions` field — positions are read from `snapshot(&world)`.

use crate::config::{BulletId, PlayerId};
use crate::room_graph::RoomCoords;

/// Everything that happened during one tick, sorted for deterministic output.
#[derive(Debug, Clone, PartialEq)]
pub struct SimulationOutput {
    pub tick: u64,
    /// Sorted by `player_id`.
    pub acked_inputs: Vec<InputAck>,
    /// Sorted by `bullet_id`.
    pub bullet_spawns: Vec<BulletSpawn>,
    /// Sorted by `victim_id`.
    pub player_hits: Vec<PlayerHit>,
    /// Sorted.
    pub respawns: Vec<PlayerId>,
    /// Sorted by `player_id`.
    pub room_changes: Vec<RoomChange>,
}

/// The highest sequenced input consumed for one player this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputAck {
    pub player_id: PlayerId,
    pub seq: u16,
}

/// A bullet that must exist on every replica after this tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BulletSpawn {
    pub bullet_id: BulletId,
    pub x: f32,
    pub y: f32,
    /// Horizontal direction, `1.0` or `-1.0`.
    pub dir: f32,
    pub owner_id: PlayerId,
    /// Sequence of the firing input, so clients can restore cooldown state.
    pub seq: u16,
}

/// A hitscan hit resolved at fire time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerHit {
    pub shooter_id: PlayerId,
    pub victim_id: PlayerId,
}

/// The result of a door request: accepted (with canonical entry) or rejected.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoomChange {
    pub player_id: PlayerId,
    pub accepted: bool,
    pub room: RoomCoords,
    pub pos: (f32, f32),
}
