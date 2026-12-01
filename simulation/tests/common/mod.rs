//! Shared helpers for the Task 3 (`World` / `step` / prediction / parity)
//! integration tests.
//!
//! Everything here is test-only glue: it stages a `World` through the two
//! public hooks the spec allows (`spawn_player` + `apply_snapshot`), builds
//! `InputFrame`s and renders a byte-exact canonical text projection so the
//! determinism tests can compare state without a serialization crate
//! (`simulation` has no dev-dependencies by design, see ADR-0005).
//!
//! `tests/common/mod.rs` is a module, not a test target, so each integration
//! test includes it with `mod common;`.

#![allow(dead_code)]

use glam::Vec2;
use simulation::World;
use simulation::config::{Config, PlayerId, TICK_DT};
use simulation::entities::player::PlayerInput;
use simulation::input::InputFrame;
use simulation::level::Level;
use simulation::maps::Map;
use simulation::snapshot::PlayerSnapshot;

// ---------------------------------------------------------------------------
// Worlds and staging
// ---------------------------------------------------------------------------

/// A fresh `World` with the default tunables (the parity/legacy values).
pub fn world() -> World {
    World::new(Config::default())
}

/// Spawn `id` and replace its dynamic state. `apply_snapshot` is the only
/// staging hook the spec gives tests (there is no `players_mut`).
pub fn stage_player(
    world: &mut World,
    id: PlayerId,
    pos: Vec2,
    dir: f32,
    grounded: bool,
    room: (u8, u8),
) {
    world.spawn_player(id);
    patch_player(world, id, |player| {
        player.pos = pos;
        player.vel = Vec2::ZERO;
        player.dir = dir;
        player.grounded = grounded;
        player.room = room;
    });
}

/// Spawn `id` and let the caller patch its snapshot fields.
pub fn spawn_and_patch<F>(world: &mut World, id: PlayerId, patch: F)
where
    F: FnOnce(&mut PlayerSnapshot),
{
    world.spawn_player(id);
    patch_player(world, id, patch);
}

/// Apply `patch` to one already-spawned player through a snapshot round-trip.
pub fn patch_player<F>(world: &mut World, id: PlayerId, patch: F)
where
    F: FnOnce(&mut PlayerSnapshot),
{
    let mut snapshot = world.snapshot();
    let player = snapshot
        .players
        .iter_mut()
        .find(|player| player.id == id)
        .unwrap_or_else(|| panic!("player {id} is not spawned"));
    patch(player);
    world.apply_snapshot(&snapshot);
}

/// The snapshot of one player, panicking with the id when it is absent.
pub fn player(world: &World, id: PlayerId) -> PlayerSnapshot {
    world
        .snapshot()
        .players
        .into_iter()
        .find(|player| player.id == id)
        .unwrap_or_else(|| panic!("player {id} is not spawned"))
}

/// The level of one room of the current map, rebuilt from the static map data.
/// Used as the independent source of truth for `grounded`/collision
/// expectations (never by indexing `World`'s private `levels`).
pub fn map_level(room: (u8, u8)) -> Level {
    let map = Map::new();
    Level::new(
        map.grids[room.1 as usize][room.0 as usize].clone(),
        map.data[room.1 as usize][room.0 as usize].clone(),
    )
}

// ---------------------------------------------------------------------------
// Frames and per-tick displacement
// ---------------------------------------------------------------------------

/// One `InputFrame` with every flag clear.
pub fn frame(player_id: PlayerId, seq: u16) -> InputFrame {
    InputFrame {
        player_id,
        seq,
        ..InputFrame::default()
    }
}

/// A held-`move_right` frame.
pub fn moving_right(player_id: PlayerId, seq: u16) -> InputFrame {
    InputFrame {
        move_right: true,
        ..frame(player_id, seq)
    }
}

/// A held-`move_left` frame.
pub fn moving_left(player_id: PlayerId, seq: u16) -> InputFrame {
    InputFrame {
        move_left: true,
        ..frame(player_id, seq)
    }
}

/// A `shoot` edge frame.
pub fn shooting(player_id: PlayerId, seq: u16) -> InputFrame {
    InputFrame {
        shoot: true,
        ..frame(player_id, seq)
    }
}

/// Movement intent as the `PlayerInput` the `step` phases build.
pub fn player_input(frame: &InputFrame) -> PlayerInput {
    frame.to_player_input()
}

/// `move_speed * TICK_DT` — one tick of horizontal displacement.
pub fn move_step() -> f32 {
    Config::default().move_speed * TICK_DT
}

/// `gravity * TICK_DT` — one tick of vertical velocity.
pub fn gravity_step() -> f32 {
    Config::default().gravity * TICK_DT
}

// ---------------------------------------------------------------------------
// Canonical text and digests (ADR-0005: no serialization crate in `simulation`)
// ---------------------------------------------------------------------------

/// Hex bits of an `f32`: byte-exact, and distinguishes `0.0` from `-0.0`.
pub fn bits(value: f32) -> String {
    format!("{:08x}", value.to_bits())
}

/// The full dynamic state as canonical text: every float as its bit pattern,
/// players and bullets ascending by id (their snapshot order).
pub fn canonical_text(world: &World) -> String {
    let snapshot = world.snapshot();
    let mut out = format!("tick {} next {} |", snapshot.tick, snapshot.next_bullet_id);

    for player in &snapshot.players {
        out.push_str(&format!(
            " p{} {} {} {} {} {} {} {} {} {} {} {} {} {} |",
            player.id,
            bits(player.pos.x),
            bits(player.pos.y),
            bits(player.vel.x),
            bits(player.vel.y),
            bits(player.w),
            bits(player.h),
            bits(player.dir),
            u8::from(player.grounded),
            player.room.0,
            player.room.1,
            player.last_input_seq,
            player.shoot_cooldown,
            player.room_change_cooldown,
        ));
    }

    for bullet in &snapshot.bullets {
        out.push_str(&format!(
            " b{} {} {} {} {} {} |",
            bullet.id,
            bits(bullet.pos.x),
            bits(bullet.pos.y),
            bits(bullet.vel.x),
            bits(bullet.vel.y),
            bullet.owner_id,
        ));
    }

    out
}

/// Physics only: the same projection with the input bookkeeping removed, so a
/// seq-only variation can be compared (AC-14).
pub fn physics_text(world: &World) -> String {
    let snapshot = world.snapshot();
    let mut out = format!("tick {} next {} |", snapshot.tick, snapshot.next_bullet_id);

    for player in &snapshot.players {
        out.push_str(&format!(
            " p{} {} {} {} {} {} {} {} {} {} {} {} |",
            player.id,
            bits(player.pos.x),
            bits(player.pos.y),
            bits(player.vel.x),
            bits(player.vel.y),
            bits(player.w),
            bits(player.h),
            bits(player.dir),
            u8::from(player.grounded),
            player.room.0,
            player.room.1,
            player.shoot_cooldown,
        ));
    }

    for bullet in &snapshot.bullets {
        out.push_str(&format!(
            " b{} {} {} {} {} {} |",
            bullet.id,
            bits(bullet.pos.x),
            bits(bullet.pos.y),
            bits(bullet.vel.x),
            bits(bullet.vel.y),
            bullet.owner_id,
        ));
    }

    out
}

/// FNV-1a 64 (spec "Canonical bytes and digest"): the regression/CI aid.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x100_0000_01b3;

    let mut hash = OFFSET_BASIS;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// A tiny deterministic generator so the 10,000-tick scripts need no `rand`
/// dependency and are reproducible from the seed alone.
pub struct Lcg(u64);

impl Lcg {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
}

/// One frame per player, generated from `seed`; the same seed yields the same
/// frames on every platform (no floats, no entropy).
pub fn scripted_frames(seed: u64, players: &[PlayerId], seq: u16) -> Vec<InputFrame> {
    let mut generator = Lcg::new(seed);
    players
        .iter()
        .map(|&player_id| {
            let bits = generator.next_u64();
            InputFrame {
                player_id,
                seq,
                move_left: bits & 1 != 0,
                move_right: bits & 2 != 0,
                jump: bits & 4 != 0,
                shoot: bits & 8 != 0,
                room: None,
            }
        })
        .collect()
}
