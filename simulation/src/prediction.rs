//! Pure client-side prediction and reconciliation.
//!
//! The local player is simulated one tick ahead of the server. The ring buffer
//! keeps the last 64 movement inputs; when an authoritative correction arrives,
//! `reconcile` adopts the server state and replays the still-unacknowledged
//! entries through `step`. `shoot` is intentionally absent from an entry: a
//! replayed prediction tick must never spawn a bullet (D7).

use glam::Vec2;

use crate::config::PlayerId;
use crate::input::InputFrame;
use crate::room_graph::RoomCoords;
use crate::world::World;

/// One unacknowledged movement input. No `shoot`, no `room`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InputEntry {
    pub seq: u16,
    pub move_left: bool,
    pub move_right: bool,
    pub jump: bool,
}

/// Fixed-capacity (64) ring buffer of unacknowledged inputs.
#[derive(Debug)]
pub struct InputRingBuffer {
    entries: [Option<InputEntry>; 64],
    head: usize,
    len: usize,
}

impl InputRingBuffer {
    pub fn new() -> Self {
        Self {
            entries: [None; 64],
            head: 0,
            len: 0,
        }
    }

    /// Insert `entry`, evicting the oldest one when the buffer is full.
    pub fn push(&mut self, entry: InputEntry) {
        if self.len == 64 {
            // Evict the oldest entry: advance head past it.
            self.head = (self.head + 1) % 64;
            self.len -= 1;
        }
        let index = (self.head + self.len) % 64;
        self.entries[index] = Some(entry);
        self.len += 1;
    }

    /// Remove every entry whose seq is not newer than `last_seq` (wrapping
    /// comparison, so an ack across `u16::MAX` still drains correctly).
    pub fn drain_acknowledged(&mut self, last_seq: u16) {
        let kept: Vec<InputEntry> = self
            .replay_order()
            .copied()
            .filter(|entry| crate::is_newer_seq(entry.seq, last_seq))
            .collect();

        self.head = 0;
        self.len = 0;
        for entry in kept {
            self.push(entry);
        }
    }

    /// Iterate the remaining entries oldest → newest.
    pub fn replay_order(&self) -> impl Iterator<Item = &InputEntry> {
        (0..self.len).filter_map(move |offset| {
            let index = (self.head + offset) % 64;
            self.entries[index].as_ref()
        })
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Remove all entries (used when the local room changes).
    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
        for entry in &mut self.entries {
            *entry = None;
        }
    }

    pub fn len(&self) -> usize {
        self.len
    }
}

impl Default for InputRingBuffer {
    fn default() -> Self {
        Self::new()
    }
}

/// One authoritative correction for the local player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerCorrection {
    pub player_id: PlayerId,
    pub room: RoomCoords,
    pub pos: Vec2,
    pub dir: f32,
    pub last_acked_seq: u16,
}

/// Reconcile the predicted world against `correction`.
///
/// Order is fixed: stale check → update `last_acked_seq` → apply the
/// room/position/direction correction (skipped when its rect is solid in the
/// target level, but the ack still advances) → drain acked entries → replay the
/// remaining entries FIFO as `step` calls with `shoot = false`, `room = None` →
/// return the new `last_acked_seq`.
pub fn reconcile(
    world: &mut World,
    buffer: &mut InputRingBuffer,
    last_acked_seq: &mut u16,
    correction: &PlayerCorrection,
) -> u16 {
    // 1. Stale check: only process a newer ack.
    if !crate::is_newer_seq(correction.last_acked_seq, *last_acked_seq) {
        return *last_acked_seq;
    }

    // 2. Update the ack.
    *last_acked_seq = correction.last_acked_seq;

    // 3. Apply the authoritative room/position/direction. `apply_correction`
    // resolves the level through the out-of-range fallback and skips only the
    // application when the corrected rect is solid.
    world.apply_correction(
        correction.player_id,
        correction.room,
        correction.pos,
        correction.dir,
    );

    // 4. Discard acknowledged inputs.
    buffer.drain_acknowledged(correction.last_acked_seq);

    // 5. Replay the rest, movement only.
    for entry in buffer.replay_order() {
        let frame = InputFrame {
            player_id: correction.player_id,
            seq: entry.seq,
            move_left: entry.move_left,
            move_right: entry.move_right,
            jump: entry.jump,
            shoot: false,
            room: None,
        };
        crate::world::step(world, &[frame]);
    }

    *last_acked_seq
}
