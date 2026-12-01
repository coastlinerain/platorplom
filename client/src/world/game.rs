//! The client-side `World` shim.
//!
//! Task 5 (Box 5.1) moves the local player into a `simulation::World`; this
//! struct now owns that world plus the client-only state that has not moved to
//! an adapter yet (remote players/interpolation, camera, clock sync, the door
//! request state). Rendering reads `simulation::snapshot`.
//!
//! The transient shim is deleted in Box 7.6 once `ClientAdapter` owns the same
//! state; until then it is the only thing `App` and the `e2e` harness drive.

use crate::camera::GameCamera;
use crate::network::interpolation::RemoteInterp;
use crate::network::packet_io::PacketIO;
use crate::render::Drawable;
use game::entities::nemesis::Nemesis;
use macroquad::prelude::*;
use simulation::config::{Config, PlayerId};
use simulation::input::{InputFrame, InputIntent};
use simulation::level::Level;
use simulation::maps::Map;
use simulation::prediction::InputRingBuffer;
use simulation::room_graph::{Direction, RoomCoords, RoomGraph};
use std::collections::HashMap;
use std::fmt;

pub struct World {
    /// The one simulation body the client predicts: the local player.
    pub local_world: simulation::World,
    /// Assigned at construction (the handshake already completed); plain `u8`.
    pub player_id: PlayerId,
    /// Outgoing input sequence (`u16::MAX` means "no frame sent yet").
    pub input_seq: u16,
    /// Highest authoritative input sequence acknowledged by the server.
    pub last_acked_seq: u16,
    /// Unacknowledged movement inputs, replayed by `simulation::prediction`.
    pub input_buffer: InputRingBuffer,
    /// The handshake `PacketIO` (replaced by `NetworkTransport` in Box 7.4).
    pub network: Box<dyn PacketIO>,
    /// Static level data, kept for rendering and camera clamping. The
    /// `simulation::World` keeps its own private copy.
    pub levels_matrix: Vec<Vec<Level>>,
    /// Shared door graph used for geometric door detection.
    pub room_graph: RoomGraph,
    pub camera: GameCamera,
    /// Remote views only: never simulated (interpolation state).
    pub other_players: HashMap<PlayerId, Nemesis>,
    pub other_interp: HashMap<PlayerId, RemoteInterp>,
    /// At most one outstanding door request awaiting a server response.
    pub pending_room_change: Option<Direction>,
    /// False immediately after an accepted transition; re-armed only once the
    /// player leaves every door band.
    pub room_change_armed: bool,
    /// Ticks to wait after a rejection before requesting again.
    pub room_change_retry: u8,
    /// Sticky jump/shoot edges for the unreliable input transport.
    pub jump_sticky: u8,
    pub shoot_sticky: u8,
    /// Programmatic input staged by `App`/tests.
    pub move_left: bool,
    pub move_right: bool,
    pub pressed_jump: bool,
    pub pressed_shoot: bool,
    /// Local tick counter used to estimate the server tick for interpolation.
    pub client_tick: u64,
    pub server_tick_offset: i64,
    pub clock_offset_ms: i64,
    pub last_server_tick: u64,
    pub last_server_time_ms: u64,
    pub last_acked_server_tick: u64,
    /// Player state at the previous sim tick, used to lerp the render position.
    pub prev_player_pos: glam::Vec2,
    pub prev_player_dir: f32,
    /// Set by `handle_packet` on any `PlayerPos`; consumed by the watchdog.
    pub received_player_pos: bool,
}

impl fmt::Debug for World {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("World")
            .field("player_id", &self.player_id)
            .field("local_world", &self.local_world.snapshot())
            .field("levels_matrix", &self.levels_matrix.len())
            .field("camera", &self.camera)
            .field("other_players", &self.other_players)
            .finish()
    }
}

impl World {
    pub fn new(map: Map, network: Box<dyn PacketIO>, player_id: PlayerId) -> Self {
        // Keep a rendering copy of the static levels before the map is moved
        // into the simulation `World` (which owns its own private copy).
        let levels: Vec<Vec<Level>> = map
            .grids
            .iter()
            .zip(map.data.iter())
            .map(|(grid_row, data_row)| {
                grid_row
                    .iter()
                    .zip(data_row)
                    .map(|(grid, data)| Level::new(grid.clone(), data.clone()))
                    .collect()
            })
            .collect();

        let mut local_world = simulation::World::with_map(map, Config::default());
        // The client `World` only exists after the handshake, so the local
        // player is always spawned here (R4-m5: a plain `u8`, never `Option`).
        local_world.spawn_player(player_id);

        let (prev_player_pos, prev_player_dir) = local_world
            .snapshot()
            .players
            .first()
            .map(|player| (player.pos, player.dir))
            .unwrap_or((glam::Vec2::new(100.0, 100.0), 1.0));

        Self {
            local_world,
            player_id,
            input_seq: u16::MAX,
            last_acked_seq: u16::MAX,
            input_buffer: InputRingBuffer::new(),
            network,
            levels_matrix: levels,
            room_graph: RoomGraph::new(),
            camera: GameCamera::new(),
            other_players: HashMap::new(),
            other_interp: HashMap::new(),
            pending_room_change: None,
            room_change_armed: true,
            room_change_retry: 0,
            jump_sticky: 0,
            shoot_sticky: 0,
            move_left: false,
            move_right: false,
            pressed_jump: false,
            pressed_shoot: false,
            client_tick: 0,
            server_tick_offset: 0,
            clock_offset_ms: 0,
            last_server_tick: 0,
            last_server_time_ms: 0,
            last_acked_server_tick: 0,
            prev_player_pos,
            prev_player_dir,
            received_player_pos: false,
        }
    }

    /// The assigned local player id (plain `u8`, R4-m5).
    pub fn player_id(&self) -> PlayerId {
        self.player_id
    }

    /// The level for `room`, with the legacy out-of-range fallback to
    /// `levels[0][0]` (R7-MA) so a staged `(99,99)` never index-panics.
    pub(crate) fn level_ref(&self, room: RoomCoords) -> &Level {
        self.levels_matrix
            .get(room.1 as usize)
            .and_then(|row| row.get(room.0 as usize))
            .unwrap_or(&self.levels_matrix[0][0])
    }

    /// One accumulated simulation tick (the `App` path). Applied only in
    /// `Playing`; prediction happens before the receive/reconcile pass so the
    /// residual error stays within one movement step (spec order).
    pub fn update(&mut self, _dt: f32) {
        crate::network::world::update_network(self);
    }

    /// Snapshot the local body's current state before the step, for the render
    /// lerp between fixed ticks.
    pub(crate) fn capture_prev_state(&mut self) {
        if let Some(player) = self.local_world.snapshot().players.first() {
            self.prev_player_pos = player.pos;
            self.prev_player_dir = player.dir;
        }
    }

    /// Snap the interpolation source to the current authoritative state (room
    /// changes, respawns, corrections).
    pub(crate) fn snap_prev_state(&mut self) {
        if let Some(player) = self.local_world.snapshot().players.first() {
            self.prev_player_pos = player.pos;
            self.prev_player_dir = player.dir;
        }
    }

    /// Build this tick's intent from the staged flags, applying the sticky edges
    /// once per tick exactly like the deleted legacy predictor.
    pub(crate) fn staged_intent(&mut self) -> InputIntent {
        let (jump, jump_sticky) = advance_sticky(self.jump_sticky, self.pressed_jump);
        let (shoot, shoot_sticky) = advance_sticky(self.shoot_sticky, self.pressed_shoot);
        self.jump_sticky = jump_sticky;
        self.shoot_sticky = shoot_sticky;

        InputIntent {
            move_left: self.move_left,
            move_right: self.move_right,
            jump,
            shoot,
            room: None,
        }
    }

    /// Send the server-bound input frame (the prediction copy clears `shoot`).
    pub(crate) fn send_frame(&mut self, frame: &InputFrame) {
        self.network.send(protocol::GamePacket::PlayerInput {
            id: frame.player_id,
            move_left: frame.move_left,
            move_right: frame.move_right,
            jump: frame.jump,
            shoot: frame.shoot,
            seq: frame.seq,
        });
    }

    /// Re-center the camera on the predicted body.
    pub(crate) fn refresh_camera(&mut self) {
        let snapshot = self.local_world.snapshot();
        let Some(player) = snapshot.players.first() else {
            return;
        };
        // Direct field access keeps the `&self.levels_matrix` borrow disjoint
        // from the `&mut self.camera` borrow (`level_ref` would borrow all of
        // `self`).
        let level = self
            .levels_matrix
            .get(player.room.1 as usize)
            .and_then(|row| row.get(player.room.0 as usize))
            .unwrap_or(&self.levels_matrix[0][0]);
        self.camera
            .update(player.pos, vec2(player.w, player.h), level);
    }

    /// Interpolate the local player's render position between the previous and
    /// current sim tick, clamping `alpha` to [0, 1].
    pub fn interpolated_player_pos(&self, alpha: f32) -> glam::Vec2 {
        let a = alpha.clamp(0.0, 1.0);
        let current = self
            .local_world
            .snapshot()
            .players
            .first()
            .map(|player| player.pos)
            .unwrap_or(self.prev_player_pos);
        self.prev_player_pos.lerp(current, a)
    }

    /// Interpolate the local player's facing direction between the previous and
    /// current sim tick.
    pub fn interpolated_player_dir(&self, alpha: f32) -> f32 {
        let a = alpha.clamp(0.0, 1.0);
        let current = self
            .local_world
            .snapshot()
            .players
            .first()
            .map(|player| player.dir)
            .unwrap_or(self.prev_player_dir);
        self.prev_player_dir + (current - self.prev_player_dir) * a
    }

    pub fn draw(&self, alpha: f32) {
        self.camera.apply();

        let room = self.snapshot_room();
        let level = self.level_ref(room);
        level.draw();

        // Remote players: tick-based interpolation with a jitter buffer.
        let server_tick_estimate = self.client_tick as i64 + self.server_tick_offset;
        let same_room = |coords: (usize, usize)| coords == (room.0 as usize, room.1 as usize);
        if server_tick_estimate > 0 {
            let server_tick_estimate = server_tick_estimate as u64;
            let target_tick = server_tick_estimate
                .saturating_sub(simulation::config::INTERPOLATION_DELAY_TICKS as u64);

            for (id, nemesis) in &self.other_players {
                if !same_room(nemesis.coords) {
                    continue;
                }
                let interpolated = self.other_interp.get(id).and_then(|interp| {
                    interp.interpolate_at_tick(
                        nemesis,
                        target_tick,
                        interp.last_known_server_tick,
                        interp.last_known_arrival,
                    )
                });
                match interpolated {
                    Some((ix, iy, idir)) => {
                        crate::render::draw_nemesis_at(nemesis, ix, iy, idir);
                    }
                    None => nemesis.draw(),
                }
            }
        } else {
            for nemesis in self.other_players.values() {
                if same_room(nemesis.coords) {
                    nemesis.draw();
                }
            }
        }

        let snapshot = self.local_world.snapshot();

        // Own player at the interpolated position.
        if let Some(player) = snapshot.players.first() {
            let render_pos = self.interpolated_player_pos(alpha);
            draw_rectangle(render_pos.x, render_pos.y, player.w, player.h, RED);
        }

        // Own and remote bullets share the local `World`; draw them all.
        for bullet in &snapshot.bullets {
            draw_circle(bullet.pos.x, bullet.pos.y, 5.0, YELLOW);
        }

        set_default_camera();

        // HUD (screen-space).
        draw_text(
            format!("Level: {},{}", room.0, room.1),
            10.0,
            20.0,
            20.0,
            WHITE,
        );
        draw_text(
            format!("My ID: {}", self.player_id),
            10.0,
            40.0,
            20.0,
            GREEN,
        );
    }
}

/// Sticky edge helper for the unreliable input transport: a single press is
/// reported for three consecutive ticks. This was `network::prediction::
/// advance_sticky` before Box 5.3; the pure predictor only needs the ring buffer
/// now, so the transport-side helper lives with the client tick.
fn advance_sticky(sticky: u8, pressed: bool) -> (bool, u8) {
    let sticky = if pressed { 3 } else { sticky };
    let flag = sticky > 0;
    let next = if sticky > 0 { sticky - 1 } else { 0 };
    (flag, next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::GamePacket;
    use simulation::config::TICK_DT;

    struct DummyPacketIO;

    impl PacketIO for DummyPacketIO {
        fn try_recv(&mut self) -> Option<GamePacket> {
            None
        }

        fn send(&mut self, _packet: GamePacket) {}
    }

    fn make_world(player_id: PlayerId) -> World {
        World::new(Map::new(), Box::new(DummyPacketIO), player_id)
    }

    /// Box 5.1: the constructor spawns exactly the local player and initializes
    /// the interpolation source to the spawn state.
    #[test]
    fn world_new_initializes_prev_player_state() {
        let world = make_world(1);
        let player = world.local_world.snapshot().players[0].clone();

        assert_eq!(world.prev_player_pos, player.pos);
        assert_eq!(world.prev_player_dir, player.dir);
        assert_eq!(player.id, 1);
    }

    /// Box 5.1: one accumulated step stores the previous state before advancing.
    #[test]
    fn update_stores_previous_player_state() {
        let mut world = make_world(1);
        let before = world.local_world.snapshot().players[0].clone();

        world.move_right = true;
        world.update(TICK_DT);

        assert_eq!(world.prev_player_pos, before.pos);
        assert_eq!(world.prev_player_dir, before.dir);
        assert!(
            world.local_world.snapshot().players[0].pos.x > before.pos.x,
            "the predicted body moved right"
        );
    }

    /// Box 5.1: the fixed step advances exactly `move_speed * TICK_DT`.
    #[test]
    fn world_update_receives_fixed_tick_dt() {
        let mut world = make_world(1);
        let before_x = world.local_world.snapshot().players[0].pos.x;

        world.move_right = true;
        world.update(TICK_DT);

        let expected_dx = Config::default().move_speed * TICK_DT;
        let actual_dx = world.local_world.snapshot().players[0].pos.x - before_x;
        assert!(
            (actual_dx - expected_dx).abs() < 0.001,
            "one tick must advance by exactly move_speed * TICK_DT = {expected_dx}, got {actual_dx}"
        );
    }

    /// Box 5.1: interpolation lerps prev → current and clamps alpha.
    #[test]
    fn interpolated_player_pos_and_dir_lerp() {
        let mut world = make_world(1);
        world.prev_player_pos = glam::Vec2::new(100.0, 200.0);
        world.prev_player_dir = 0.0;
        let mut snapshot = world.local_world.snapshot();
        snapshot.players[0].pos = glam::Vec2::new(200.0, 300.0);
        snapshot.players[0].dir = std::f32::consts::FRAC_PI_2;
        world.local_world.apply_snapshot(&snapshot);

        let mid = world.interpolated_player_pos(0.5);
        assert!((mid - glam::Vec2::new(150.0, 250.0)).length() < f32::EPSILON);
        assert!(
            (world.interpolated_player_dir(0.5) - std::f32::consts::FRAC_PI_2 * 0.5).abs()
                < f32::EPSILON
        );

        assert!(
            (world.interpolated_player_pos(-1.0) - glam::Vec2::new(100.0, 200.0)).length()
                < f32::EPSILON
        );
        assert!(
            (world.interpolated_player_pos(2.0) - glam::Vec2::new(200.0, 300.0)).length()
                < f32::EPSILON
        );
    }

    /// Box 5.1: `client_tick` follows the local world's tick (one per step).
    #[test]
    fn client_tick_follows_the_local_world() {
        let mut world = make_world(1);
        for expected in 1..=3 {
            world.tick_local();
            assert_eq!(world.client_tick, expected);
            assert_eq!(world.local_world.snapshot().tick, expected);
        }
    }
}
