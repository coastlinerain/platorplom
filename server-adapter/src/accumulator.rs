//! `InputAccumulator` — the server input latch (Box 6.3).
//!
//! Owns exactly the legacy `ServerWorld::apply_input` / `pending` / `max_seq`
//! semantics: held flags are latest-wins, `jump`/`shoot` are OR-latched until
//! the consuming frame, and the accepted sequence only moves forward using the
//! wrapping-aware [`simulation::is_newer_seq`]. One [`InputFrame`] per spawned
//! player per tick carries the held flags, the latched edges and, at most once,
//! a pending door request.

use std::collections::BTreeMap;

use protocol::Direction;
use simulation::config::PlayerId;
use simulation::entities::player::PlayerInput;
use simulation::{InputFrame, is_newer_seq};

/// Per-player latches, keyed by player id. `BTreeMap` keeps iteration order
/// deterministic; the adapter only ever looks players up by id.
#[derive(Debug, Default)]
pub struct InputAccumulator {
    /// Held flags (overwritten) plus the OR-latched `jump`/`shoot` edges.
    pending: BTreeMap<PlayerId, PlayerInput>,
    /// Highest accepted sequence per player.
    seq: BTreeMap<PlayerId, u16>,
    /// Pending door request, consumed by the next frame.
    room: BTreeMap<PlayerId, Direction>,
}

impl InputAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Latch one client input packet.
    ///
    /// Held flags overwrite (latest wins); `jump`/`shoot` OR into the existing
    /// edges so two presses before a tick never collapse into a missed one; the
    /// acked sequence only advances when `seq` is wrapping-newer.
    pub fn apply_input(&mut self, player_id: PlayerId, input: PlayerInput, seq: u16) {
        let pending = self.pending.entry(player_id).or_default();

        pending.move_left = input.move_left;
        pending.move_right = input.move_right;
        pending.jump |= input.jump;
        pending.shoot |= input.shoot;

        let current = self.seq.entry(player_id).or_insert(0);
        if is_newer_seq(seq, *current) {
            *current = seq;
        }
    }

    /// Attach a door request to this player's next frame. Latest request wins.
    pub fn request_room(&mut self, player_id: PlayerId, direction: Direction) {
        self.room.insert(player_id, direction);
    }

    /// Highest accepted sequence, or `0` for an unknown player.
    pub fn max_seq(&self, player_id: PlayerId) -> u16 {
        self.seq.get(&player_id).copied().unwrap_or(0)
    }

    /// Build the frame for one tick, clearing the latched edges and the pending
    /// door request. Held movement flags survive: they describe the key state,
    /// not an event.
    pub fn consume(&mut self, player_id: PlayerId, seq: u16) -> InputFrame {
        let room = self.room.remove(&player_id);
        let pending = self.pending.entry(player_id).or_default();

        let frame = InputFrame {
            player_id,
            seq,
            move_left: pending.move_left,
            move_right: pending.move_right,
            jump: pending.jump,
            shoot: pending.shoot,
            room,
        };

        pending.jump = false;
        pending.shoot = false;

        frame
    }

    /// Drop every latch for a respawned or removed player. A no-op for an
    /// unknown id: it never creates state.
    pub fn reset(&mut self, player_id: PlayerId) {
        self.pending.remove(&player_id);
        self.seq.remove(&player_id);
        self.room.remove(&player_id);
    }
}
