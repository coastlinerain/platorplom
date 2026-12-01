//! Box 3.7 — pure prediction and reconciliation (AC-25, D7).
//!
//! `reconcile` order is fixed by the spec: stale check → update
//! `last_acked_seq` → apply room/pos/dir (skip only the *application* when the
//! corrected rect is solid, R7-MA) → `drain_acknowledged` → FIFO replay as
//! `step` with `shoot = false` and `room = None` → return `*last_acked_seq`.
//!
//! RED until Box 3.7 lands: `simulation::prediction` does not exist yet.

mod common;

use glam::Vec2;
use simulation::World;
use simulation::prediction::{InputEntry, InputRingBuffer, PlayerCorrection, reconcile};

fn entry(seq: u16, move_right: bool, move_left: bool, jump: bool) -> InputEntry {
    InputEntry {
        seq,
        move_left,
        move_right,
        jump,
    }
}

fn one_player_world() -> World {
    let mut world = common::world();
    common::stage_player(&mut world, 0, Vec2::new(100.0, 100.0), 1.0, false, (0, 0));
    world
}

fn correction(room: (u8, u8), pos: Vec2, dir: f32, last_acked_seq: u16) -> PlayerCorrection {
    PlayerCorrection {
        player_id: 0,
        room,
        pos,
        dir,
        last_acked_seq,
    }
}

// ---------------------------------------------------------------------------
// InputRingBuffer
// ---------------------------------------------------------------------------

#[test]
fn buffer_push_replay_fifo() {
    let mut buffer = InputRingBuffer::new();

    for seq in [10, 20, 30] {
        buffer.push(entry(seq, false, false, false));
    }

    let order: Vec<u16> = buffer.replay_order().map(|entry| entry.seq).collect();
    assert_eq!(order, vec![10, 20, 30], "replay is oldest → newest");
    assert_eq!(buffer.len(), 3);
    assert!(!buffer.is_empty());
}

#[test]
fn buffer_full_evicts_oldest() {
    let mut buffer = InputRingBuffer::new();

    for seq in 0..64u16 {
        buffer.push(entry(seq, false, false, false));
    }
    assert_eq!(buffer.len(), 64);

    buffer.push(entry(64, false, false, false));

    assert_eq!(buffer.len(), 64, "capacity is 64");
    let order: Vec<u16> = buffer.replay_order().map(|entry| entry.seq).collect();
    assert_eq!(order.first().copied(), Some(1), "seq 0 was evicted");
    assert_eq!(order.last().copied(), Some(64));
}

#[test]
fn drain_acknowledged_removes_older_seqs() {
    let mut buffer = InputRingBuffer::new();

    for seq in [1, 2, 3, 4] {
        buffer.push(entry(seq, false, false, false));
    }

    buffer.drain_acknowledged(2);

    let order: Vec<u16> = buffer.replay_order().map(|entry| entry.seq).collect();
    assert_eq!(order, vec![3, 4], "everything ≤ last_seq is dropped");
}

#[test]
fn drain_acknowledged_empty_buffer_is_noop() {
    let mut buffer = InputRingBuffer::new();

    buffer.drain_acknowledged(5);

    assert!(buffer.is_empty());
    assert_eq!(buffer.len(), 0);
}

/// D7: `shoot` is absent from the entry by construction, not by a flag. The
/// exhaustive destructuring below stops compiling if a `shoot` field is added.
#[test]
fn input_entry_has_no_shoot() {
    let entry = InputEntry {
        seq: 3,
        move_left: false,
        move_right: true,
        jump: false,
    };

    let InputEntry {
        seq,
        move_left,
        move_right,
        jump,
    } = entry;

    assert_eq!(seq, 3);
    assert!(!move_left);
    assert!(move_right);
    assert!(!jump);
}

// ---------------------------------------------------------------------------
// reconcile
// ---------------------------------------------------------------------------

#[test]
fn reconcile_replays_unacked_entries() {
    let mut world = one_player_world();
    let mut buffer = InputRingBuffer::new();
    for seq in 1..=5 {
        buffer.push(entry(seq, true, false, false));
    }

    let mut last_acked_seq = 0u16;
    let returned = reconcile(
        &mut world,
        &mut buffer,
        &mut last_acked_seq,
        &correction((0, 0), Vec2::new(100.0, 100.0), 1.0, 3),
    );

    assert_eq!(returned, 3);
    assert_eq!(last_acked_seq, 3);

    let remaining: Vec<u16> = buffer.replay_order().map(|entry| entry.seq).collect();
    assert_eq!(remaining, vec![4, 5], "only the unacked entries remain");

    // Two replayed move_right ticks from the corrected position.
    let step_px = common::move_step();
    let expected = (100.0 + step_px) + step_px;
    assert_eq!(common::player(&world, 0).pos.x, expected);
    assert_eq!(common::player(&world, 0).dir, 1.0);
}

#[test]
fn reconcile_replay_forces_shoot_false_and_no_room() {
    let mut world = one_player_world();
    let mut buffer = InputRingBuffer::new();
    // A jump + move_right entry; there is no seq 5 shoot intent anywhere.
    buffer.push(entry(5, true, false, true));

    let mut last_acked_seq = 0u16;
    reconcile(
        &mut world,
        &mut buffer,
        &mut last_acked_seq,
        &correction((0, 0), Vec2::new(100.0, 100.0), 1.0, 4),
    );

    let snapshot = world.snapshot();
    assert!(
        snapshot.bullets.is_empty(),
        "replay must never spawn a bullet (shoot = false)"
    );
    assert_eq!(
        snapshot.players[0].room,
        (0, 0),
        "replay must never request a room change (room = None)"
    );
    assert!(
        snapshot.players[0].pos.x > 100.0,
        "the movement half of the entry did replay"
    );
}

#[test]
fn reconcile_stale_correction_ignored() {
    let mut world = one_player_world();
    let mut buffer = InputRingBuffer::new();
    buffer.push(entry(10, true, false, false));

    let mut last_acked_seq = 5u16;
    let returned = reconcile(
        &mut world,
        &mut buffer,
        &mut last_acked_seq,
        &correction((0, 0), Vec2::new(999.0, 999.0), -1.0, 3),
    );

    assert_eq!(returned, 5, "a stale correction returns the unchanged seq");
    assert_eq!(last_acked_seq, 5);

    let player = common::player(&world, 0);
    assert_eq!(player.pos, Vec2::new(100.0, 100.0), "position untouched");
    assert_eq!(player.dir, 1.0, "direction untouched");
    assert_eq!(buffer.len(), 1, "nothing was drained");
}

#[test]
fn reconcile_solid_correction_skips_apply_but_still_acks() {
    let mut world = one_player_world();
    let mut buffer = InputRingBuffer::new();
    buffer.push(entry(1, true, false, false));
    buffer.push(entry(2, true, false, false));

    // (0,0) is inside the wall ring of room (0,0): the corrected rect is solid.
    let mut last_acked_seq = 0u16;
    let returned = reconcile(
        &mut world,
        &mut buffer,
        &mut last_acked_seq,
        &correction((0, 0), Vec2::new(0.0, 0.0), -1.0, 1),
    );

    assert_eq!(returned, 1, "the ack still advances");
    let remaining: Vec<u16> = buffer.replay_order().map(|entry| entry.seq).collect();
    assert_eq!(remaining, vec![2], "the ack still drains");

    let player = common::player(&world, 0);
    assert_eq!(
        player.pos.x,
        100.0 + common::move_step(),
        "the solid correction was skipped and only seq 2 replayed from the old position"
    );
    assert_eq!(player.dir, 1.0, "the corrected direction was not applied");
}

/// R7-MA: a correction for a room outside the matrix must not index-panic. The
/// solid guard resolves the target level through the `levels[0][0]` fallback
/// and reconciliation still runs.
#[test]
fn reconcile_out_of_range_room_uses_origin_fallback() {
    let mut world = one_player_world();
    let mut buffer = InputRingBuffer::new();
    buffer.push(entry(2, true, false, false));

    let mut last_acked_seq = 0u16;
    let returned = reconcile(
        &mut world,
        &mut buffer,
        &mut last_acked_seq,
        &correction((99, 99), Vec2::new(100.0, 100.0), 1.0, 1),
    );

    assert_eq!(returned, 1);
    let player = common::player(&world, 0);
    assert_eq!(player.room, (99, 99), "the corrected room is adopted");
    assert!(
        player.pos.x > 100.0,
        "replay still runs against the fallback level"
    );
}

#[test]
fn reconcile_returns_new_last_acked_seq() {
    let mut world = one_player_world();
    let mut buffer = InputRingBuffer::new();

    let mut last_acked_seq = 0u16;
    let returned = reconcile(
        &mut world,
        &mut buffer,
        &mut last_acked_seq,
        &correction((0, 0), Vec2::new(120.0, 100.0), 1.0, 7),
    );

    assert_eq!(returned, 7, "the new last_acked_seq is returned");
    assert_eq!(last_acked_seq, 7);
    assert_eq!(common::player(&world, 0).pos, Vec2::new(120.0, 100.0));
    assert!(
        world.snapshot().bullets.is_empty(),
        "an empty buffer replays nothing"
    );
}

/// A replayed entry advances the world exactly like a real tick, so the
/// prediction never desyncs from `step`'s notion of time (spec step 5: "call
/// `step(world, &[frame])`").
#[test]
fn reconcile_replay_advances_the_world_tick() {
    let mut world = one_player_world();
    assert_eq!(world.tick(), 0);

    let mut buffer = InputRingBuffer::new();
    buffer.push(entry(1, true, false, false));
    buffer.push(entry(2, true, false, false));

    // The client starts with "no ack yet" = `u16::MAX`, matching the legacy
    // client and the wrapping-aware `is_newer_seq` guard: an initial `0` would
    // make an ack of `0` compare equal and be dropped as stale.
    let mut last_acked_seq = u16::MAX;
    reconcile(
        &mut world,
        &mut buffer,
        &mut last_acked_seq,
        &correction((0, 0), Vec2::new(100.0, 100.0), 1.0, 0),
    );

    assert_eq!(
        world.tick(),
        2,
        "reconcile replays through `step`, so the tick advances per entry"
    );
}
