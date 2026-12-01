//! Transitional `client::World` shim (deleted in Box 7.6).
//!
//! Box 5.1 rewrites the client's local body onto a `simulation::World` and
//! routes prediction/reconciliation through `simulation::prediction`. These are
//! the additive accessors the `e2e` harness and the client tests stage and read
//! through, so no scenario reaches into `local_world`/`other_players` fields
//! directly.

use glam::Vec2;
use simulation::config::{PlayerId, ROOM_CHANGE_RETRY_TICKS};
use simulation::input::{InputFrame, InputIntent};
use simulation::output::SimulationOutput;
use simulation::prediction::InputEntry;
use simulation::room_graph::{Direction, RoomCoords};
use simulation::snapshot::WorldSnapshot;

use crate::world::game::World;

/// One remote player as the client sees it (`pos` is the raw last packet,
/// `coords` the server-reported room), for the `e2e` remote-view assertions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RemotePlayerView {
    pub id: PlayerId,
    pub pos: Vec2,
    pub coords: RoomCoords,
}

impl World {
    /// The local player plus the unified bullet list (own and remote both live
    /// in `local_world`; `owner_id` is the only split).
    pub fn snapshot(&self) -> WorldSnapshot {
        simulation::snapshot(&self.local_world)
    }

    /// The local player's current room.
    pub fn snapshot_room(&self) -> RoomCoords {
        self.snapshot()
            .players
            .first()
            .map(|player| player.room)
            .unwrap_or((0, 0))
    }

    /// Stage the predicted position: clone/mutate/`apply_snapshot` (no mutable
    /// world view exists).
    pub fn stage_local(&mut self, pos: Vec2) {
        let mut snapshot = self.snapshot();
        if let Some(player) = snapshot.players.first_mut() {
            player.pos = pos;
        }
        self.local_world.apply_snapshot(&snapshot);
    }

    /// Stage the predicted room, including an out-of-range one: prediction,
    /// `teleport_player` and `reconcile` all resolve it through the `level`
    /// fallback, so nothing panics (R7-MA).
    pub fn stage_local_room(&mut self, room: RoomCoords) {
        let mut snapshot = self.snapshot();
        if let Some(player) = snapshot.players.first_mut() {
            player.room = room;
        }
        self.local_world.apply_snapshot(&snapshot);
    }

    /// Clone snapshot, set `grounded`, `apply_snapshot` (R5-B, R7-n3).
    pub fn stage_local_grounded(&mut self, grounded: bool) {
        let mut snapshot = self.snapshot();
        if let Some(player) = snapshot.players.first_mut() {
            player.grounded = grounded;
        }
        self.local_world.apply_snapshot(&snapshot);
    }

    /// One accumulated simulation tick with no staged input (the accumulator
    /// test drives one call per fixed step).
    pub fn tick_local(&mut self) {
        let _ = self.advance_local_input(InputIntent::default());
    }

    /// Build the server-bound frame, append its movement-only prediction entry,
    /// run one `step`, then detect a door under the predicted body.
    pub fn advance_local_input(&mut self, intent: InputIntent) -> (InputFrame, SimulationOutput) {
        self.input_seq = self.input_seq.wrapping_add(1);
        let seq = self.input_seq;

        let server_frame = InputFrame {
            player_id: self.player_id,
            seq,
            move_left: intent.move_left,
            move_right: intent.move_right,
            jump: intent.jump,
            shoot: intent.shoot,
            room: self.pending_room_change,
        };

        // The prediction copy must never spawn a bullet and never request a
        // room change locally (both stay server-authoritative).
        let prediction_frame = InputFrame {
            shoot: false,
            room: None,
            ..server_frame
        };

        // `shoot` is intentionally absent from an entry (D7).
        self.input_buffer.push(InputEntry {
            seq,
            move_left: intent.move_left,
            move_right: intent.move_right,
            jump: intent.jump,
        });

        let output = simulation::step(&mut self.local_world, &[prediction_frame]);
        self.client_tick = self.local_world.tick();
        self.detect_room_change();

        (server_frame, output)
    }

    /// Take the door request detected during the previous prediction tick.
    /// The harness sends it as the separate `RequestRoomChange` packet; the
    /// `room` field on the returned frame is local-only.
    pub fn take_pending_room(&mut self) -> Option<Direction> {
        self.pending_room_change.take()
    }

    pub fn set_last_acked_seq(&mut self, seq: u16) {
        self.last_acked_seq = seq;
    }

    pub fn last_acked_seq(&self) -> u16 {
        self.last_acked_seq
    }

    pub fn set_room_change_armed(&mut self, armed: bool) {
        self.room_change_armed = armed;
    }

    pub fn door_armed(&self) -> bool {
        self.room_change_armed
    }

    /// Remote views, ascending id. Remote bodies are never simulated.
    pub fn remote_players(&self) -> Vec<RemotePlayerView> {
        let mut views: Vec<RemotePlayerView> = self
            .other_players
            .values()
            .map(|nemesis| RemotePlayerView {
                id: nemesis.id,
                pos: nemesis.pos,
                coords: (nemesis.coords.0 as u8, nemesis.coords.1 as u8),
            })
            .collect();
        views.sort_by_key(|view| view.id);
        views
    }

    /// Number of interpolation snapshots that still carry a live timestamp.
    pub fn remote_interp_snapshot_count(&self, id: PlayerId) -> usize {
        self.other_interp
            .get(&id)
            .map(|interp| {
                interp
                    .timestamps
                    .iter()
                    .filter(|slot| slot.is_some())
                    .count()
            })
            .unwrap_or(0)
    }

    /// The last room a remote id was reported in, across **all** rooms.
    pub fn remote_room(&self, id: PlayerId) -> Option<RoomCoords> {
        self.other_players
            .get(&id)
            .map(|nemesis| (nemesis.coords.0 as u8, nemesis.coords.1 as u8))
    }

    /// Adopt an authoritative room/position (accepted door response, or a
    /// defensive different-room rejection): teleport, clear the unacked old-room
    /// inputs and start disarmed (anti-bounce).
    pub(crate) fn adopt_room(&mut self, room: RoomCoords, pos: Vec2) {
        self.local_world.teleport_player(self.player_id, room, pos);
        self.input_buffer = simulation::prediction::InputRingBuffer::new();
        self.pending_room_change = None;
        self.room_change_retry = 0;
        self.room_change_armed = false;
        self.snap_prev_state();
    }

    /// Snap the body back to an authoritative rejection position without
    /// changing room, then arm the retry backoff.
    pub(crate) fn snap_back(&mut self, pos: Vec2) {
        let room = self.snapshot_room();
        self.local_world.teleport_player(self.player_id, room, pos);
        self.input_buffer = simulation::prediction::InputRingBuffer::new();
        self.pending_room_change = None;
        self.room_change_retry = ROOM_CHANGE_RETRY_TICKS;
        self.snap_prev_state();
    }

    /// A reconcile correction moved the local player to a new room: old-room
    /// inputs must not replay into it, and the door detector starts disarmed.
    pub(crate) fn on_local_room_changed(&mut self) {
        self.input_buffer = simulation::prediction::InputRingBuffer::new();
        self.pending_room_change = None;
        self.room_change_retry = 0;
        self.room_change_armed = false;
        self.snap_prev_state();
    }

    /// Apply a server-authoritative self `PlayerDied`: canonical respawn, drop
    /// every bullet, and clear the unacked input ring so it cannot replay.
    pub(crate) fn respawn_local(&mut self) {
        self.local_world.respawn_player(self.player_id);
        self.local_world.clear_bullets();
        self.input_buffer = simulation::prediction::InputRingBuffer::new();
        self.pending_room_change = None;
        self.room_change_retry = 0;
        self.room_change_armed = true;
        self.client_tick = 0;
        self.server_tick_offset = 0;
        self.clock_offset_ms = 0;
        self.last_server_tick = 0;
        self.last_server_time_ms = 0;
        self.last_acked_server_tick = 0;
        self.snap_prev_state();
    }

    /// Geometric door detection under the predicted body. It only records the
    /// request; sending stays outside (`take_pending_room` for the harness,
    /// `update_network` for `App`).
    fn detect_room_change(&mut self) {
        if self.pending_room_change.is_some() {
            return;
        }

        if self.room_change_retry > 0 {
            self.room_change_retry -= 1;
            return;
        }

        let snapshot = self.snapshot();
        let Some(player) = snapshot.players.first() else {
            return;
        };
        let rect = simulation::rect::Rect::new(player.pos.x, player.pos.y, player.w, player.h);

        match self.room_graph.door_at(player.room, rect) {
            // Left every trigger band while grounded: safe to detect again. An
            // airborne exit must not re-arm, or landing in the entry band would
            // bounce straight back.
            None => {
                if player.grounded {
                    self.room_change_armed = true;
                }
            }
            // Still inside the entry band of the door just used: no bounce.
            Some(_) if !self.room_change_armed => {}
            Some(door) => {
                self.pending_room_change = Some(door.direction);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::World;
    use crate::network::packet_io::PacketIO;
    use protocol::GamePacket;
    use simulation::input::InputIntent;
    use simulation::maps::Map;
    use simulation::room_graph::Direction;

    struct DummyPacketIO;

    impl PacketIO for DummyPacketIO {
        fn try_recv(&mut self) -> Option<GamePacket> {
            None
        }

        fn send(&mut self, _packet: GamePacket) {}
    }

    fn make_world(player_id: u8) -> World {
        World::new(Map::new(), Box::new(DummyPacketIO), player_id)
    }

    fn player_pos(world: &World) -> glam::Vec2 {
        world.snapshot().players[0].pos
    }

    /// Box 5.1: the shim starts with the local player at the canonical spawn and
    /// an empty remote view.
    #[test]
    fn new_world_has_one_spawned_local_player() {
        let world = make_world(7);
        let snapshot = world.snapshot();

        assert_eq!(world.player_id(), 7);
        assert_eq!(snapshot.players.len(), 1);
        assert_eq!(snapshot.players[0].pos, glam::Vec2::new(100.0, 100.0));
        assert_eq!(snapshot.players[0].room, (0, 0));
        assert!(world.remote_players().is_empty());
    }

    /// Box 5.1: `tick_local` advances the local world by exactly one step.
    #[test]
    fn tick_local_advances_one_step() {
        let mut world = make_world(1);
        world.tick_local();
        world.tick_local();

        assert_eq!(world.snapshot().tick, 2);
        assert_eq!(world.client_tick, 2);
    }

    /// Box 5.1/5.2: the door request detected this tick is attached to the next
    /// server-bound frame and can be taken exactly once.
    #[test]
    fn pending_room_is_attached_to_the_next_frame() {
        let mut world = make_world(1);
        world.stage_local(glam::Vec2::new(766.0, 320.0));

        let _ = world.advance_local_input(InputIntent::default());
        let (frame, _) = world.advance_local_input(InputIntent::default());

        assert_eq!(frame.room, Some(Direction::East));
        assert_eq!(world.take_pending_room(), Some(Direction::East));
        assert_eq!(world.take_pending_room(), None);
    }

    /// Box 5.2: the prediction frame clears shoot, so one `step` can never
    /// invent a bullet.
    #[test]
    fn prediction_never_spawns_a_bullet() {
        let mut world = make_world(1);
        let (frame, _) = world.advance_local_input(InputIntent {
            shoot: true,
            ..InputIntent::default()
        });

        assert!(frame.shoot);
        assert!(world.snapshot().bullets.is_empty());
    }

    /// Box 5.2: an out-of-range staged room resolves through the legacy
    /// fallback instead of panicking.
    #[test]
    fn out_of_range_staged_room_falls_back_to_the_origin_level() {
        let mut world = make_world(1);
        world.stage_local_room((99, 99));
        let before = player_pos(&world);

        let _ = world.advance_local_input(InputIntent {
            move_right: true,
            ..InputIntent::default()
        });

        assert_eq!(world.snapshot_room(), (99, 99));
        assert!(player_pos(&world).x > before.x);
    }

    /// Box 5.2: the ack accessor pair is the only way tests stage reconciliation.
    #[test]
    fn last_acked_seq_round_trips_through_the_setter() {
        let mut world = make_world(1);
        assert_eq!(world.last_acked_seq(), u16::MAX);

        world.set_last_acked_seq(42);
        assert_eq!(world.last_acked_seq(), 42);
    }
}
