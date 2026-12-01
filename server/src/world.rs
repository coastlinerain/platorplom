//! Transitional server shim (deleted in Box 6.6).
//!
//! `ServerWorld` keeps the legacy adapter-shaped surface (`spawn`, `apply_input`,
//! `update`, room changes) while every state transition runs through
//! `simulation::World` / `simulation::step`. The input latches (`pending`,
//! `seq`) and the room-change shadow cooldown stay here because they are adapter
//! concerns, not simulation state; a snapshot is the only read path.

use std::collections::HashMap;

use glam::Vec2;
use simulation::config::Config;
use simulation::entities::player::PlayerInput;
use simulation::input::InputFrame;
use simulation::rect::Rect;
use simulation::room_graph::{Direction, RoomCoords, RoomGraph};
use simulation::snapshot::WorldSnapshot;
use simulation::{World, step};

#[derive(Debug)]
pub struct BulletSpawnInfo {
    pub bullet_id: u16,
    pub x: f32,
    pub y: f32,
    pub dir: f32,
    pub owner_id: u8,
    pub seq: u16,
}

/// One server-authoritative PvP kill detected in a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerHitInfo {
    pub shooter_id: u8,
    pub victim_id: u8,
}

/// Outcome of a `RequestRoomChange`, shaped for a `RoomChangeResponse`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoomChangeInfo {
    pub accepted: bool,
    pub room: RoomCoords,
    /// Authoritative player top-left (x, y); a plain pair so the server crate
    /// does not need a new normal `glam` dependency for its public API.
    pub pos: (f32, f32),
}

pub struct ServerWorld {
    /// The delegated deterministic core: the only place state advances.
    world: World,
    /// Latest-wins held flags plus OR-latched edges per player, consumed by
    /// `update` and rebuilt into one `InputFrame` per tick.
    pending: HashMap<u8, PlayerInput>,
    /// Highest accepted input sequence per player; `step` copies it into
    /// `last_input_seq` through the `InputFrame`.
    seq: HashMap<u8, u16>,
    /// Static door data for the out-of-band room-change validation (R7-m3):
    /// `simulation::World` exposes only `tick()`/`config()`, so the shim keeps
    /// its own graph (deleted with the shim in Box 6.6).
    room_graph: RoomGraph,
    /// Transitional shadow cooldown, a countdown not a flag (R5-I): armed on
    /// every answered room request, decremented once per `update`. Never enters
    /// `simulation::World`; deleted in Box 6.6.
    room_change_cooldown: HashMap<u8, u8>,
    start_time: std::time::Instant,
}

impl ServerWorld {
    pub fn new() -> Self {
        Self {
            world: World::new(Config::default()),
            pending: HashMap::new(),
            seq: HashMap::new(),
            room_graph: RoomGraph::new(),
            room_change_cooldown: HashMap::new(),
            start_time: std::time::Instant::now(),
        }
    }

    pub fn spawn(&mut self, id: u8) {
        self.world.spawn_player(id);
        self.pending.insert(id, PlayerInput::default());
        self.seq.insert(id, 0);
        self.room_change_cooldown.insert(id, 0);
    }

    pub fn remove(&mut self, id: u8) {
        self.world.remove_player(id);
        self.pending.remove(&id);
        self.seq.remove(&id);
        self.room_change_cooldown.remove(&id);
    }

    /// Applies movement/shoot input to the per-player latch.
    ///
    /// Held flags overwrite (latest wins), edge flags OR-accumulate until the
    /// next `update` consumes them, and only a newer `seq` replaces the acked
    /// one. Room membership is deliberately absent: rooms change only through
    /// `spawn`, `force_teleport` and `apply_room_change`.
    pub fn apply_input(&mut self, id: u8, input: PlayerInput, seq: u16) {
        let pending = self.pending.entry(id).or_default();

        pending.move_left = input.move_left;
        pending.move_right = input.move_right;
        pending.jump |= input.jump;
        pending.shoot |= input.shoot;

        let current = self.seq.entry(id).or_insert(0);
        if simulation::is_newer_seq(seq, *current) {
            *current = seq;
        }
    }

    /// Validates and applies a client room-change request.
    ///
    /// Returns `None` only for an unknown player (no state, no response) or
    /// while the shadow cooldown is active (the request is silently dropped, so
    /// a client gets at most one response per window). A rejection returns
    /// `Some` with the unchanged authoritative room/position, mutates nothing,
    /// and arms the cooldown; an acceptance teleports through
    /// `World::teleport_player` (which resolves the target level with the
    /// out-of-range fallback, R7-MA) and arms the cooldown too.
    pub fn apply_room_change(&mut self, id: u8, direction: Direction) -> Option<RoomChangeInfo> {
        // The requester's room and rect come from the snapshot; `coords()` is
        // deleted and a snapshot is the only read path (R6-m3).
        let snapshot = self.world.snapshot();
        let player = snapshot.players.iter().find(|player| player.id == id)?;
        let from = player.room;
        let current_pos = (player.pos.x, player.pos.y);
        let player_rect = Rect::new(player.pos.x, player.pos.y, player.w, player.h);

        // Rate-limit every response so a modified client cannot ping-pong its
        // room (or farm rejections) at packet rate.
        if self.room_change_cooldown.get(&id).copied().unwrap_or(0) > 0 {
            return None;
        }

        let armed = self.world.config().room_change_cooldown_ticks;

        // Connectivity + authoritative position-at-door, validated against the
        // shim's own static graph and the delegated config (R7-m3).
        if !self
            .room_graph
            .can_enter(from, direction, player_rect, self.world.config())
        {
            self.room_change_cooldown.insert(id, armed);
            return Some(RoomChangeInfo {
                accepted: false,
                room: from,
                pos: current_pos,
            });
        }

        // `can_enter` guarantees a door for `(from, direction)`; avoid `unwrap`.
        let door = self.room_graph.door(from, direction)?;

        self.world
            .teleport_player(id, door.target, Vec2::new(door.entry.0, door.entry.1));
        self.room_change_cooldown.insert(id, armed);

        Some(RoomChangeInfo {
            accepted: true,
            room: door.target,
            pos: door.entry,
        })
    }

    /// Server-forced teleport that bypasses `can_enter` and the cooldown.
    ///
    /// Used by join/respawn/test setup only; no packet reaches it. No-op for an
    /// unspawned id so it never creates a phantom coord, and the target level is
    /// resolved with the out-of-range fallback (R7-MA).
    pub fn force_teleport(&mut self, id: u8, room: RoomCoords, pos: (f32, f32)) {
        self.world
            .teleport_player(id, room, Vec2::new(pos.0, pos.1));
    }

    /// Runs one authoritative tick.
    ///
    /// Returns the `BulletSpawnInfo`s for accepted shots and the
    /// `PlayerHitInfo`s for kills detected this tick, rebuilt from the
    /// `SimulationOutput` so the wire shape is unchanged. Victims are respawned
    /// by `step` before this returns, so callers only broadcast the deaths.
    ///
    /// The `dt` argument is ignored on purpose (R7-m1): `step` always advances
    /// by the fixed `TICK_DT`.
    pub fn update(&mut self, _dt: f32) -> (Vec<BulletSpawnInfo>, Vec<PlayerHitInfo>) {
        // One tick of shadow room-change cooldown per player; `saturating_sub`
        // keeps a zeroed cooldown at zero.
        for cooldown in self.room_change_cooldown.values_mut() {
            *cooldown = cooldown.saturating_sub(1);
        }

        // One `InputFrame` per spawned player: held flags from the latch, the
        // highest accepted seq. Room changes stay out of band in this box, so
        // `room` is always `None`.
        let snapshot = self.world.snapshot();
        let frames: Vec<InputFrame> = snapshot
            .players
            .iter()
            .map(|player| {
                let pending = self.pending.get(&player.id).copied().unwrap_or_default();
                InputFrame {
                    player_id: player.id,
                    seq: self.seq.get(&player.id).copied().unwrap_or(0),
                    move_left: pending.move_left,
                    move_right: pending.move_right,
                    jump: pending.jump,
                    shoot: pending.shoot,
                    room: None,
                }
            })
            .collect();

        // Edge flags are consumed by exactly one tick; the next input packet
        // re-latches them.
        for pending in self.pending.values_mut() {
            pending.jump = false;
            pending.shoot = false;
        }

        let output = step(&mut self.world, &frames);

        // A death drops the victim's held input, exactly as the legacy
        // server-side respawn did. `step` preserves the cooldowns and seq.
        for victim in &output.respawns {
            self.pending.insert(*victim, PlayerInput::default());
        }

        let shots = output
            .bullet_spawns
            .iter()
            .map(|spawn| BulletSpawnInfo {
                bullet_id: spawn.bullet_id,
                x: spawn.x,
                y: spawn.y,
                dir: spawn.dir,
                owner_id: spawn.owner_id,
                seq: spawn.seq,
            })
            .collect();

        let hits = output
            .player_hits
            .iter()
            .map(|hit| PlayerHitInfo {
                shooter_id: hit.shooter_id,
                victim_id: hit.victim_id,
            })
            .collect();

        (shots, hits)
    }

    /// Get current server tick number.
    pub fn current_tick(&self) -> u64 {
        self.world.tick()
    }

    /// Get elapsed time since server start in milliseconds.
    pub fn elapsed_ms(&self) -> u64 {
        self.start_time.elapsed().as_millis() as u64
    }

    /// Get current wall-clock time in milliseconds since UNIX_EPOCH.
    /// Used for clock synchronization with clients (NTP-style offset).
    pub fn wall_time_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64
    }

    /// The whole dynamic state as a value. The latch's accepted seq is overlaid
    /// so a client sees its input acknowledged as soon as the server latches it
    /// (the legacy `max_seq` behaviour); `step` catches the delegated world up on
    /// the next `update`.
    pub fn snapshot(&self) -> WorldSnapshot {
        let mut snapshot = self.world.snapshot();
        for player in &mut snapshot.players {
            if let Some(&seq) = self.seq.get(&player.id) {
                player.last_input_seq = seq;
            }
        }
        snapshot
    }

    /// Replace the delegated world's dynamic state (F-B2/R4-B2).
    ///
    /// This is the only staging write path once `players_mut` is deleted: the
    /// e2e harness clones `snapshot()`, mutates one `PlayerSnapshot` and applies
    /// it back. `tick`, the bullet allocator and every other player come from
    /// the clone, so staging stays local.
    pub fn apply_snapshot(&mut self, snapshot: &WorldSnapshot) {
        self.world.apply_snapshot(snapshot);
    }

    /// Read-only view of one player's shoot cooldown (R7-MB), read from the
    /// delegated world. Deleted with the shim in Box 6.6.
    pub fn shoot_cooldown(&self, id: u8) -> u8 {
        self.world
            .snapshot()
            .players
            .iter()
            .find(|player| player.id == id)
            .map(|player| player.shoot_cooldown)
            .unwrap_or(0)
    }

    /// Read-only view of one player's transitional shadow room-change cooldown
    /// (R7-MB/R5-I). Same lifetime as `shoot_cooldown`: deleted with the shim in
    /// Box 6.6.
    pub fn room_change_cooldown(&self, id: u8) -> u8 {
        self.room_change_cooldown.get(&id).copied().unwrap_or(0)
    }
}

impl Default for ServerWorld {
    fn default() -> Self {
        Self::new()
    }
}

// Task 4 (Boxes 4.1–4.2) — the shim's inline tests, rewritten against the
// delegated `snapshot()`/`apply_snapshot()` API.
//
// Box 4.1 deletes `players()`, `players_mut()`, `coords()`, `max_seq()`, the
// private hitscan helper, its respawn helper and its `level` helper: the whole
// movement/hit/room pipeline now comes from `simulation::step`. So every
// assertion below reads state through `snapshot()` and stages state through
// "clone the snapshot, mutate one player, `apply_snapshot`" — the same write
// path the e2e harness uses (F-B2).
//
// RED before Box 4.1: `ServerWorld` has no `snapshot()`/`apply_snapshot()` yet,
// so this module does not compile. That is the honest RED for a delegation
// refactor: the tests target the shim's post-box surface, not today's.
//
// Dropped on purpose (coverage moved, not lost):
// * the wall-occlusion case: the shim no longer owns `levels`, so a test cannot
//   edit the map through it — `simulation` owns that case
//   (`step`/parity `move_left_into_wall`), and the server runs the same map;
// * the "held input is dropped on death" case: `pending` is shim state and the
//   plan leaves the respawn→latch interaction unspecified (see the Task 4 RED
//   report).
#[cfg(test)]
mod tests {
    use super::ServerWorld;
    use glam::Vec2;
    use simulation::config::{Config, TICK_DT};
    use simulation::entities::player::PlayerInput;
    use simulation::room_graph::Direction;
    use simulation::snapshot::PlayerSnapshot;

    /// One authoritative tick. `update(_dt)` ignores its argument once it
    /// delegates to `step`, but the legacy signature still takes it.
    fn tick() -> f32 {
        TICK_DT
    }

    /// Place an already-spawned player: `force_teleport` for room/position, then
    /// a snapshot round trip for direction and `grounded`.
    ///
    /// `snapshot()` → mutate one `PlayerSnapshot` → `apply_snapshot` is the only
    /// legal write path once `players_mut` is deleted (F-B2). The round trip
    /// preserves the tick and every other player, so staging stays local.
    fn place(
        world: &mut ServerWorld,
        id: u8,
        room: (u8, u8),
        pos: (f32, f32),
        dir: f32,
        grounded: bool,
    ) {
        world.force_teleport(id, room, pos);

        let mut snapshot = world.snapshot();
        let staged = snapshot
            .players
            .iter_mut()
            .find(|player| player.id == id)
            .expect("player in snapshot");
        staged.pos = Vec2::new(pos.0, pos.1);
        staged.vel = Vec2::ZERO;
        staged.dir = dir;
        staged.grounded = grounded;
        world.apply_snapshot(&snapshot);
    }

    /// Spawn `id`, then place it at `pos` in `room` facing `dir`.
    fn stage(
        world: &mut ServerWorld,
        id: u8,
        room: (u8, u8),
        pos: (f32, f32),
        dir: f32,
        grounded: bool,
    ) {
        world.spawn(id);
        place(world, id, room, pos, dir, grounded);
    }

    /// The player's snapshot entry, cloned so the assertion owns the value.
    fn player(world: &ServerWorld, id: u8) -> PlayerSnapshot {
        world
            .snapshot()
            .players
            .into_iter()
            .find(|player| player.id == id)
            .unwrap_or_else(|| panic!("player {id} is not in the snapshot"))
    }

    // -----------------------------------------------------------------------
    // Input latching and movement (AC-29, AC-34 partial)
    // -----------------------------------------------------------------------

    #[test]
    fn input_held_flags_latest_wins() {
        let mut world = ServerWorld::new();
        world.spawn(0);

        world.apply_input(
            0,
            PlayerInput {
                move_left: true,
                ..Default::default()
            },
            0,
        );
        world.apply_input(
            0,
            PlayerInput {
                move_right: true,
                ..Default::default()
            },
            0,
        );

        // Held flags overwrite: the latest input (move_right) wins and the
        // authoritative body moves right.
        world.update(tick());
        assert!(player(&world, 0).pos.x > 100.0);
        assert_eq!(player(&world, 0).dir, 1.0);
    }

    #[test]
    fn input_edge_flags_latch_and_clear() {
        let mut world = ServerWorld::new();
        world.spawn(0);

        world.apply_input(
            0,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            0,
        );
        world.apply_input(
            0,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            0,
        );

        // Two shoot edges OR-latch into a single shot: exactly one is consumed.
        let (shots, _hits) = world.update(tick());
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0].owner_id, 0);
        assert_eq!(shots[0].dir, 1.0);

        // The latch is cleared by the tick that consumed it: no re-fire without
        // a fresh input.
        let (shots, _hits) = world.update(tick());
        assert!(shots.is_empty());
    }

    #[test]
    fn input_edge_flag_not_lost_between_ticks() {
        let mut world = ServerWorld::new();
        world.spawn(0);

        // Tick 1: no inputs yet.
        world.update(tick());

        // The shoot edge arrives between ticks.
        world.apply_input(
            0,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            0,
        );

        // Tick 2: the latched edge fires instead of being dropped.
        let (shots, _hits) = world.update(tick());
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0].owner_id, 0);
        assert_eq!(shots[0].dir, 1.0);
    }

    #[test]
    fn apply_input_update_drives_authoritative_position() {
        let mut world = ServerWorld::new();
        world.spawn(0);

        world.apply_input(
            0,
            PlayerInput {
                move_right: true,
                ..Default::default()
            },
            0,
        );

        world.update(tick());

        assert!(player(&world, 0).pos.x > 100.0);
        assert_eq!(player(&world, 0).dir, 1.0);
    }

    #[test]
    fn apply_input_update_jump_moves_up_when_grounded() {
        let mut world = ServerWorld::new();
        stage(&mut world, 0, (0, 0), (100.0, 100.0), 1.0, true);

        world.apply_input(
            0,
            PlayerInput {
                jump: true,
                ..Default::default()
            },
            0,
        );

        world.update(tick());

        // Net vertical velocity (jump force + gravity) * dt is negative.
        assert!(player(&world, 0).pos.y < 100.0);
    }

    #[test]
    fn current_tick_counts_updates_and_matches_the_snapshot() {
        let mut world = ServerWorld::new();
        world.spawn(0);

        assert_eq!(world.current_tick(), 0);
        assert_eq!(world.snapshot().tick, 0);

        world.update(tick());
        world.update(tick());

        assert_eq!(world.current_tick(), 2);
        assert_eq!(
            world.snapshot().tick,
            world.current_tick(),
            "`current_tick` is the delegated world tick, not a second counter"
        );
    }

    // -----------------------------------------------------------------------
    // Sequenced input (AC-28/AC-29 of the old server suite)
    // -----------------------------------------------------------------------

    #[test]
    fn max_seq_updated_on_apply_input() {
        let mut world = ServerWorld::new();
        world.spawn(0);

        // Initial state: the acked seq is 0 for a newly-spawned player.
        assert_eq!(player(&world, 0).last_input_seq, 0);

        world.apply_input(0, PlayerInput::default(), 5);
        assert_eq!(player(&world, 0).last_input_seq, 5);

        // An older seq is ignored.
        world.apply_input(0, PlayerInput::default(), 3);
        assert_eq!(player(&world, 0).last_input_seq, 5);

        // A newer seq overwrites.
        world.apply_input(0, PlayerInput::default(), 10);
        assert_eq!(player(&world, 0).last_input_seq, 10);
    }

    #[test]
    fn playerpos_broadcast_includes_last_seq() {
        let mut world = ServerWorld::new();
        world.spawn(0);

        assert_eq!(player(&world, 0).last_input_seq, 0);

        world.apply_input(0, PlayerInput::default(), 7);
        assert_eq!(player(&world, 0).last_input_seq, 7);

        // A second player starts at 0.
        world.spawn(1);
        assert_eq!(player(&world, 1).last_input_seq, 0);
    }

    #[test]
    fn remove_drops_the_player_from_the_snapshot() {
        let mut world = ServerWorld::new();
        world.spawn(1);
        world.spawn(2);

        world.remove(1);

        let snapshot = world.snapshot();
        assert_eq!(snapshot.players.len(), 1);
        assert!(
            snapshot.players.iter().all(|player| player.id != 1),
            "a removed player must not linger in the snapshot"
        );

        // The world keeps ticking without it.
        world.update(tick());
        assert_eq!(world.snapshot().players.len(), 1);
    }

    // -----------------------------------------------------------------------
    // Shots: `BulletSpawnInfo` rebuilt from `SimulationOutput` (D6, AC-9/12)
    // -----------------------------------------------------------------------

    #[test]
    fn shoot_emits_bulletspawninfo() {
        let mut world = ServerWorld::new();
        stage(&mut world, 0, (0, 0), (100.0, 100.0), 1.0, true);

        world.apply_input(
            0,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            5,
        );

        let (shots, _hits) = world.update(tick());

        assert_eq!(shots.len(), 1);
        let shot = &shots[0];
        assert_eq!(shot.bullet_id, 0, "the first bullet of a fresh world");
        assert_eq!(shot.dir, 1.0);
        assert_eq!(shot.owner_id, 0);
        assert_eq!(shot.seq, 5, "the shot carries the acked input seq");
        // Spawn position is the player centre: 100 + 30/2 / 100 + 38/2.
        assert!((shot.x - 115.0).abs() < 1.0, "x was {}", shot.x);
        assert!((shot.y - 119.0).abs() < 1.0, "y was {}", shot.y);
    }

    #[test]
    fn shoot_cooldown_enforced() {
        let mut world = ServerWorld::new();
        stage(&mut world, 0, (0, 0), (100.0, 100.0), 1.0, true);

        // Tick 1: fire.
        world.apply_input(
            0,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            1,
        );
        let (shots, _hits) = world.update(tick());
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0].bullet_id, 0);

        // Ticks 2-5: the cooldown counts down, nothing fires.
        for _ in 0..4 {
            let (shots, _hits) = world.update(tick());
            assert!(shots.is_empty());
        }

        // Tick 6: the cooldown expired, a fresh shoot input fires again.
        world.apply_input(
            0,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            5,
        );
        let (shots, _hits) = world.update(tick());
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0].bullet_id, 1, "the id increments");
        assert_eq!(shots[0].seq, 5);
    }

    /// The Box 3.1 cooldown accessor survives Box 4.1 (it is deleted with the
    /// shim in Box 6.6) and now reports the delegated world's cooldown.
    #[test]
    fn shoot_cooldown_accessor_reports_the_delegated_world() {
        let mut world = ServerWorld::new();
        stage(&mut world, 0, (0, 0), (100.0, 100.0), 1.0, true);

        assert_eq!(world.shoot_cooldown(0), 0);

        world.apply_input(
            0,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            1,
        );
        world.update(tick());

        let armed = Config::default().shoot_cooldown_ticks;
        assert_eq!(
            world.shoot_cooldown(0),
            armed,
            "a shot arms the cooldown at fire time; the countdown starts next tick"
        );

        world.update(tick());
        assert_eq!(world.shoot_cooldown(0), armed - 1);
    }

    // -----------------------------------------------------------------------
    // Hits and respawns, driven end to end through `update`
    // (the private hitscan helper is gone in Box 4.2)
    // -----------------------------------------------------------------------

    #[test]
    fn update_reports_hit_on_the_same_room_line() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 200.0), 1.0, true);
        stage(&mut world, 2, (0, 0), (400.0, 200.0), 1.0, true);

        world.apply_input(
            1,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            3,
        );

        let (shots, hits) = world.update(tick());

        assert_eq!(
            hits,
            vec![super::PlayerHitInfo {
                shooter_id: 1,
                victim_id: 2
            }]
        );
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0].owner_id, 1);
        assert_eq!(shots[0].seq, 3);
        assert_eq!(shots[0].dir, 1.0);
        // Impact x (the victim's left edge), not the origin (115) nor the room
        // edge (800) — the owner decision recorded by the fixtures.
        assert!(
            (shots[0].x - 400.0).abs() < 0.01,
            "expected impact x 400, got {}",
            shots[0].x
        );
    }

    #[test]
    fn update_misses_a_victim_in_another_room() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 200.0), 1.0, true);
        stage(&mut world, 2, (0, 1), (400.0, 200.0), 1.0, true);

        world.apply_input(
            1,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            1,
        );

        let (shots, hits) = world.update(tick());

        assert!(hits.is_empty(), "a victim in another room cannot be hit");
        assert_eq!(shots.len(), 1);
        assert!(
            (shots[0].x - 115.0).abs() < 0.01,
            "a miss keeps the historical origin spawn, got {}",
            shots[0].x
        );
    }

    #[test]
    fn update_hits_the_nearer_victim() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 200.0), 1.0, true);
        stage(&mut world, 2, (0, 0), (300.0, 200.0), 1.0, true);
        stage(&mut world, 3, (0, 0), (500.0, 200.0), 1.0, true);

        world.apply_input(
            1,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            1,
        );

        let (shots, hits) = world.update(tick());

        assert_eq!(
            hits,
            vec![super::PlayerHitInfo {
                shooter_id: 1,
                victim_id: 2
            }]
        );
        assert_eq!(shots.len(), 1);
        assert!((shots[0].x - 300.0).abs() < 0.01);
    }

    #[test]
    fn update_never_hits_the_shooter() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 200.0), 1.0, true);

        world.apply_input(
            1,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            1,
        );

        let (shots, hits) = world.update(tick());

        assert!(hits.is_empty(), "the shooter is never a candidate");
        assert_eq!(shots.len(), 1);
    }

    #[test]
    fn update_tie_breaks_on_the_lower_victim_id() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 200.0), 1.0, true);
        stage(&mut world, 5, (0, 0), (400.0, 200.0), 1.0, true);
        stage(&mut world, 2, (0, 0), (400.0, 200.0), 1.0, true);

        world.apply_input(
            1,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            1,
        );

        let (_shots, hits) = world.update(tick());

        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].victim_id, 2,
            "an exact distance tie keeps the lower id"
        );
    }

    #[test]
    fn update_dedupes_one_victim_per_tick() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 200.0), 1.0, true);
        stage(&mut world, 3, (0, 0), (700.0, 200.0), -1.0, true);
        stage(&mut world, 2, (0, 0), (400.0, 200.0), 1.0, true);

        world.apply_input(
            1,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            1,
        );
        world.apply_input(
            3,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            2,
        );

        let (shots, hits) = world.update(tick());

        // At most one death per victim per tick, credited to the lowest
        // shooter id; both bullets exist, in ascending-shooter order.
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0],
            super::PlayerHitInfo {
                shooter_id: 1,
                victim_id: 2
            }
        );
        assert_eq!(shots.len(), 2);
        assert_eq!(shots[0].owner_id, 1);
        assert_eq!(shots[1].owner_id, 3);
    }

    #[test]
    fn update_respawns_the_victim_at_the_canonical_spawn() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 200.0), 1.0, true);
        stage(&mut world, 2, (0, 0), (400.0, 200.0), 1.0, true);

        world.apply_input(
            1,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            3,
        );

        let (shots, hits) = world.update(tick());
        assert_eq!(shots.len(), 1);
        assert_eq!(
            hits,
            vec![super::PlayerHitInfo {
                shooter_id: 1,
                victim_id: 2
            }]
        );

        // The victim is rebuilt from the canonical spawn inside `step`.
        let victim = player(&world, 2);
        assert_eq!(victim.pos, Vec2::new(100.0, 100.0));
        assert_eq!(victim.vel, Vec2::ZERO);
        assert_eq!(victim.dir, 1.0);
        assert!(!victim.grounded);
        assert_eq!(victim.room, (0, 0));

        // The shooter is untouched.
        let shooter = player(&world, 1);
        assert_eq!(shooter.dir, 1.0);
        assert_eq!(shooter.pos.x, 100.0);
    }

    // -----------------------------------------------------------------------
    // Room membership: `apply_room_change` / `force_teleport`
    // (authoritative room membership, AC-34 partial)
    // -----------------------------------------------------------------------

    #[test]
    fn apply_room_change_accepts_at_door() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (766.0, 320.0), 1.0, true);

        let info = world
            .apply_room_change(1, Direction::East)
            .expect("known player");

        assert!(info.accepted);
        assert_eq!(info.room, (1, 0));
        assert_eq!(info.pos, (10.0, 321.0));
        assert_eq!(player(&world, 1).room, (1, 0));
        assert_eq!(player(&world, 1).pos, Vec2::new(10.0, 321.0));
    }

    #[test]
    fn apply_room_change_accepts_within_lead_tolerance() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (730.0, 320.0), 1.0, true);

        let info = world
            .apply_room_change(1, Direction::East)
            .expect("known player");

        assert!(info.accepted);
        assert_eq!(info.room, (1, 0));
        assert_eq!(info.pos, (10.0, 321.0));
        assert_eq!(player(&world, 1).room, (1, 0));
    }

    #[test]
    fn apply_room_change_rejects_beyond_lead_tolerance() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (700.0, 320.0), 1.0, true);

        let info = world
            .apply_room_change(1, Direction::East)
            .expect("known player");

        assert!(!info.accepted);
        assert_eq!(info.room, (0, 0));
        assert_eq!(info.pos, (700.0, 320.0));
        assert_eq!(player(&world, 1).room, (0, 0));
    }

    #[test]
    fn apply_room_change_rejects_no_door() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 100.0), 1.0, true);

        for direction in [Direction::North, Direction::West] {
            let info = world.apply_room_change(1, direction).expect("known player");
            assert!(!info.accepted);
            assert_eq!(info.room, (0, 0));
            assert_eq!(info.pos, (100.0, 100.0));
            assert_eq!(player(&world, 1).room, (0, 0));
            assert_eq!(player(&world, 1).pos, Vec2::new(100.0, 100.0));

            // A rejection arms the cooldown; let it expire and undo any drift
            // before the next direction.
            for _ in 0..Config::default().room_change_cooldown_ticks {
                world.update(tick());
            }
            place(&mut world, 1, (0, 0), (100.0, 100.0), 1.0, true);
        }
    }

    #[test]
    fn apply_room_change_rejects_off_trigger() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 200.0), 1.0, true);

        let info = world
            .apply_room_change(1, Direction::East)
            .expect("known player");

        assert!(!info.accepted);
        assert_eq!(player(&world, 1).room, (0, 0));
        assert_eq!(player(&world, 1).pos, Vec2::new(100.0, 200.0));
    }

    #[test]
    fn apply_room_change_drops_requests_during_cooldown() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (766.0, 320.0), 1.0, true);

        let first = world
            .apply_room_change(1, Direction::East)
            .expect("known player");
        assert!(first.accepted);

        assert_eq!(
            world.apply_room_change(1, Direction::West),
            None,
            "the cooldown must drop the request without answering it"
        );

        for _ in 0..Config::default().room_change_cooldown_ticks {
            world.update(tick());
        }

        let accepted = world
            .apply_room_change(1, Direction::West)
            .expect("the window reopens after the cooldown");
        assert!(accepted.accepted);
        assert_eq!(accepted.room, (0, 0));
        assert_eq!(accepted.pos, (760.0, 321.0));
        assert_eq!(player(&world, 1).room, (0, 0));
    }

    #[test]
    fn apply_room_change_teleports_to_entry_and_preserves_player_state() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 320.0), -1.0, true);

        // Arm the shoot cooldown through a real shot, then return to the door
        // band; the accessor reads the delegated world.
        world.apply_input(
            1,
            PlayerInput {
                shoot: true,
                ..Default::default()
            },
            9,
        );
        world.update(tick());
        let armed = world.shoot_cooldown(1);
        assert!(armed > 0, "the shot must arm the shoot cooldown");

        world.force_teleport(1, (0, 0), (766.0, 320.0));

        // Prove `grounded` is recomputed by the teleport, not inherited.
        let mut snapshot = world.snapshot();
        snapshot
            .players
            .iter_mut()
            .find(|player| player.id == 1)
            .expect("player in snapshot")
            .grounded = false;
        world.apply_snapshot(&snapshot);

        let info = world
            .apply_room_change(1, Direction::East)
            .expect("known player");
        assert!(info.accepted);

        let player = player(&world, 1);
        assert_eq!(player.pos, Vec2::new(10.0, 321.0));
        assert_eq!(player.vel, Vec2::ZERO, "a room change zeroes velocity");
        assert_eq!(player.dir, -1.0, "a room change preserves the facing");
        assert!(player.grounded, "grounded is recomputed in (1,0)");
        assert_eq!(player.room, (1, 0));
        assert_eq!(
            player.last_input_seq, 9,
            "a room change preserves the acked seq"
        );
        assert_eq!(
            world.shoot_cooldown(1),
            armed,
            "a room change preserves the shoot cooldown"
        );
    }

    #[test]
    fn apply_room_change_returns_none_for_missing_player() {
        let mut world = ServerWorld::new();

        assert_eq!(world.apply_room_change(9, Direction::East), None);
        assert!(
            world.snapshot().players.is_empty(),
            "an unknown id must not create state"
        );
    }

    #[test]
    fn apply_room_change_rate_limits_rejections() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 200.0), 1.0, true);

        let first = world
            .apply_room_change(1, Direction::North)
            .expect("known player");
        assert!(!first.accepted);
        assert_eq!(first.room, (0, 0));
        assert_eq!(first.pos, (100.0, 200.0));

        assert_eq!(
            world.apply_room_change(1, Direction::North),
            None,
            "a rejection must arm the cooldown: one response per window"
        );

        for _ in 0..Config::default().room_change_cooldown_ticks {
            world.update(tick());
        }

        let again = world
            .apply_room_change(1, Direction::North)
            .expect("the window reopens");
        assert!(!again.accepted);
        assert_eq!(again.room, (0, 0));
        assert_eq!(player(&world, 1).room, (0, 0));
    }

    /// **R5-I** — the transitional shadow cooldown is a countdown, not a flag:
    /// it must decrement on every `update`, or one rejected request would
    /// suppress every later request for the rest of the match.
    #[test]
    fn shadow_room_cooldown_decrements_on_every_update() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (766.0, 320.0), 1.0, true);

        let armed = Config::default().room_change_cooldown_ticks;
        assert_eq!(world.room_change_cooldown(1), 0);

        assert!(
            world
                .apply_room_change(1, Direction::East)
                .expect("known player")
                .accepted
        );
        assert_eq!(
            world.room_change_cooldown(1),
            armed,
            "an acceptance arms the shadow cooldown"
        );

        for expected in (0..armed).rev() {
            world.update(tick());
            assert_eq!(
                world.room_change_cooldown(1),
                expected,
                "every update must decrement the shadow cooldown once"
            );
        }

        // The window is open again: the request is answered, not dropped.
        let reopened = world.apply_room_change(1, Direction::West);
        assert!(
            reopened.is_some(),
            "a zeroed shadow cooldown must let the next request through"
        );
    }

    #[test]
    fn apply_input_never_changes_the_room() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 100.0), 1.0, true);

        world.force_teleport(1, (1, 0), (100.0, 100.0));
        world.apply_input(
            1,
            PlayerInput {
                move_right: true,
                ..Default::default()
            },
            1,
        );
        assert_eq!(player(&world, 1).room, (1, 0));

        world.update(tick());
        assert_eq!(
            player(&world, 1).room,
            (1, 0),
            "an input-driven tick never changes the room"
        );
    }

    #[test]
    fn force_teleport_bypasses_doors() {
        let mut world = ServerWorld::new();
        stage(&mut world, 1, (0, 0), (100.0, 100.0), 1.0, false);

        // A non-zero velocity proves the teleport zeroes it.
        let mut snapshot = world.snapshot();
        let staged = snapshot
            .players
            .iter_mut()
            .find(|player| player.id == 1)
            .expect("player in snapshot");
        staged.vel = Vec2::new(50.0, -20.0);
        staged.grounded = false;
        world.apply_snapshot(&snapshot);

        world.force_teleport(1, (1, 1), (10.0, 401.0));

        let player = player(&world, 1);
        assert_eq!(player.room, (1, 1));
        assert_eq!(player.pos, Vec2::new(10.0, 401.0));
        assert_eq!(player.vel, Vec2::ZERO);
        assert!(
            player.grounded,
            "grounded is recomputed in (1,1) at (10, 401)"
        );
    }

    #[test]
    fn force_teleport_out_of_range_room_falls_back_to_origin() {
        let mut world = ServerWorld::new();
        world.spawn(0);

        world.force_teleport(0, (255, 255), (100.0, 100.0));
        world.apply_input(
            0,
            PlayerInput {
                move_right: true,
                ..Default::default()
            },
            0,
        );

        world.update(tick());

        let player = player(&world, 0);
        assert!(
            player.pos.x > 100.0,
            "the out-of-range room must resolve through the origin fallback, not panic"
        );
        assert_eq!(player.room, (255, 255), "the stored room is not rewritten");
    }
}
