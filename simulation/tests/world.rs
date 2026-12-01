//! Box 3.3 — `World` state and lifecycle (Task 3 RED).
//!
//! The plan puts these tests **inline** in `simulation/src/world.rs`
//! (`world::spawn_player_idempotent`, …) because two of them reach the
//! crate-private `bullet_level`/`level` helpers. The public half is mirrored
//! here as an integration target so it exercises `World` through exactly the
//! surface the adapters get; the private-helper half (`level_at` fallback and
//! `bullet_level` branch 3) is listed as an implementer handoff in the task
//! report.
//!
//! RED until Box 3.3 lands: `simulation::World` does not exist yet.

mod common;

use glam::Vec2;
use simulation::config::Config;
use simulation::output::BulletSpawn;
use simulation::{World, snapshot};

// ---------------------------------------------------------------------------
// spawn / remove
// ---------------------------------------------------------------------------

#[test]
fn spawn_player_idempotent() {
    let mut world = World::new(Config::default());

    assert!(world.spawn_player(0), "the first spawn inserts");
    assert!(!world.spawn_player(0), "a duplicate spawn is a no-op");

    let snapshot = world.snapshot();
    assert_eq!(snapshot.players.len(), 1);
    assert_eq!(snapshot.players[0].id, 0);
    assert_eq!(snapshot.players[0].pos, Vec2::new(100.0, 100.0));
    assert_eq!(snapshot.players[0].vel, Vec2::ZERO);
    assert_eq!(snapshot.players[0].room, (0, 0));
    assert_eq!(snapshot.players[0].dir, 1.0);
    assert!(!snapshot.players[0].grounded);
    assert_eq!(snapshot.players[0].last_input_seq, 0);
    assert_eq!(snapshot.players[0].shoot_cooldown, 0);
    assert_eq!(snapshot.players[0].room_change_cooldown, 0);
}

#[test]
fn remove_player_missing_false() {
    let mut world = World::new(Config::default());

    assert!(!world.remove_player(9), "removing an absent id is false");
    assert!(world.spawn_player(9));
    assert!(world.remove_player(9));
    assert!(!world.remove_player(9));
    assert!(world.snapshot().players.is_empty());
}

#[test]
fn remove_player_leaves_bullets() {
    let mut world = World::new(Config::default());
    world.spawn_player(0);
    world.spawn_bullet(&BulletSpawn {
        bullet_id: 3,
        x: 300.0,
        y: 130.0,
        dir: 1.0,
        owner_id: 0,
        seq: 0,
    });

    assert!(world.remove_player(0));

    let snapshot = world.snapshot();
    assert!(snapshot.players.is_empty());
    assert_eq!(
        snapshot.bullets.len(),
        1,
        "removing a player must not remove their bullets; they expire naturally"
    );
}

// ---------------------------------------------------------------------------
// respawn
// ---------------------------------------------------------------------------

#[test]
fn respawn_preserves_cooldowns_and_seq() {
    let mut world = World::new(Config::default());
    common::spawn_and_patch(&mut world, 0, |player| {
        player.pos = Vec2::new(400.0, 200.0);
        player.vel = Vec2::new(10.0, -20.0);
        player.dir = -1.0;
        player.grounded = true;
        player.room = (1, 0);
        player.last_input_seq = 7;
        player.shoot_cooldown = 4;
        player.room_change_cooldown = 2;
    });

    assert!(world.respawn_player(0));

    let player = common::player(&world, 0);
    assert_eq!(player.pos, Vec2::new(100.0, 100.0), "canonical spawn");
    assert_eq!(player.vel, Vec2::ZERO);
    assert_eq!(player.dir, 1.0);
    assert!(!player.grounded);
    assert_eq!(player.room, (0, 0));
    assert_eq!(player.last_input_seq, 7, "respawn preserves the acked seq");
    assert_eq!(player.shoot_cooldown, 4, "respawn preserves cooldowns");
    assert_eq!(player.room_change_cooldown, 2);
}

#[test]
fn respawn_unknown_returns_false() {
    let mut world = World::new(Config::default());
    assert!(!world.respawn_player(3));
    assert!(world.snapshot().players.is_empty());
}

#[test]
fn respawn_removes_only_victim_bullets() {
    let mut world = World::new(Config::default());
    world.spawn_player(0);
    world.spawn_player(1);

    for (bullet_id, owner_id) in [(0, 0), (1, 1), (2, 0)] {
        world.spawn_bullet(&BulletSpawn {
            bullet_id,
            x: 300.0,
            y: 130.0,
            dir: 1.0,
            owner_id,
            seq: 0,
        });
    }

    assert!(world.respawn_player(0));

    let ids: Vec<u16> = world.snapshot().bullets.iter().map(|b| b.id).collect();
    assert_eq!(ids, vec![1], "only the victim's bullets are removed");
}

// ---------------------------------------------------------------------------
// teleport
// ---------------------------------------------------------------------------

#[test]
fn teleport_preserves_dir_zeroes_vel_recomputes_grounded() {
    let mut world = World::new(Config::default());
    common::spawn_and_patch(&mut world, 0, |player| {
        player.pos = Vec2::new(100.0, 100.0);
        player.vel = Vec2::new(50.0, -20.0);
        player.dir = -1.0;
        player.grounded = false;
        player.last_input_seq = 9;
        player.shoot_cooldown = 3;
    });
    world.spawn_bullet(&BulletSpawn {
        bullet_id: 0,
        x: 100.0,
        y: 219.0,
        dir: 1.0,
        owner_id: 0,
        seq: 0,
    });

    let entry = Vec2::new(10.0, 321.0);
    world.teleport_player(0, (1, 0), entry);

    let player = common::player(&world, 0);
    assert_eq!(player.pos, entry);
    assert_eq!(player.room, (1, 0));
    assert_eq!(player.vel, Vec2::ZERO, "teleport zeroes velocity");
    assert_eq!(player.dir, -1.0, "teleport preserves direction");
    assert_eq!(player.last_input_seq, 9);
    assert_eq!(player.shoot_cooldown, 3);
    assert_eq!(
        player.grounded,
        common::map_level((1, 0)).grounded(simulation::rect::Rect::new(10.0, 321.0, 30.0, 38.0)),
        "grounded is recomputed from the target level"
    );
    assert_eq!(
        world.snapshot().bullets.len(),
        1,
        "teleport preserves bullets (it is not a respawn)"
    );
}

#[test]
fn teleport_unknown_is_noop() {
    let mut world = World::new(Config::default());

    world.teleport_player(4, (1, 0), Vec2::new(10.0, 321.0));

    assert!(
        world.snapshot().players.is_empty(),
        "an unknown id must not create a phantom player or coord"
    );
}

/// R7-MA: an out-of-range room (a client-staged `(99,99)`, a bogus
/// `RoomChangeResponse`, `force_teleport(255,255)`) must resolve to
/// `levels[0][0]` instead of index-panicking.
#[test]
fn out_of_range_room_falls_back_to_origin() {
    let mut world = World::new(Config::default());
    world.spawn_player(0);

    world.teleport_player(0, (255, 255), Vec2::new(100.0, 100.0));

    let player = common::player(&world, 0);
    assert_eq!(
        player.room,
        (255, 255),
        "the requested room is stored, not clamped"
    );
    assert_eq!(
        player.grounded,
        common::map_level((0, 0)).grounded(simulation::rect::Rect::new(100.0, 100.0, 30.0, 38.0)),
        "grounded must come from the levels[0][0] fallback"
    );

    // The same fallback must also make movement safe when `step` runs.
    simulation::step(&mut world, &[common::moving_right(0, 1)]);
    assert!(
        common::player(&world, 0).pos.x > 100.0,
        "a player parked in an out-of-range room still moves against levels[0][0]"
    );
}

// ---------------------------------------------------------------------------
// bullets
// ---------------------------------------------------------------------------

#[test]
fn spawn_bullet_dedupes_by_id() {
    let mut world = World::new(Config::default());

    world.spawn_bullet(&BulletSpawn {
        bullet_id: 5,
        x: 100.0,
        y: 100.0,
        dir: 1.0,
        owner_id: 0,
        seq: 1,
    });
    // Re-applying a spawn (reliable_ordered duplicate) is a no-op — including
    // when the position differs; documented trade-off in Box 3.3.
    world.spawn_bullet(&BulletSpawn {
        bullet_id: 5,
        x: 500.0,
        y: 500.0,
        dir: -1.0,
        owner_id: 1,
        seq: 2,
    });

    let snapshot = world.snapshot();
    assert_eq!(snapshot.bullets.len(), 1);
    assert_eq!(snapshot.bullets[0].id, 5);
    assert_eq!(snapshot.bullets[0].pos, Vec2::new(100.0, 100.0));
    assert_eq!(snapshot.bullets[0].owner_id, 0);
}

#[test]
fn clear_bullets() {
    let mut world = World::new(Config::default());

    for bullet_id in [1, 2] {
        world.spawn_bullet(&BulletSpawn {
            bullet_id,
            x: 100.0,
            y: 100.0,
            dir: 1.0,
            owner_id: 0,
            seq: 0,
        });
    }
    assert_eq!(world.snapshot().bullets.len(), 2);

    world.clear_bullets();

    assert!(world.snapshot().bullets.is_empty());
}

// ---------------------------------------------------------------------------
// snapshot transfer and ordering
// ---------------------------------------------------------------------------

#[test]
fn from_snapshot_round_trip() {
    let mut world = common::world();
    common::stage_player(&mut world, 0, Vec2::new(100.0, 200.0), 1.0, true, (0, 0));
    common::stage_player(&mut world, 2, Vec2::new(400.0, 200.0), -1.0, false, (1, 0));
    world.spawn_bullet(&BulletSpawn {
        bullet_id: 7,
        x: 300.0,
        y: 130.0,
        dir: 1.0,
        owner_id: 0,
        seq: 0,
    });
    simulation::step(&mut world, &[common::moving_right(0, 1)]);

    let snapshot = world.snapshot();
    let restored = World::from_snapshot(&snapshot, Config::default());

    assert_eq!(restored.tick(), world.tick(), "the tick transfers");
    assert_eq!(
        restored.snapshot(),
        snapshot,
        "D10: the snapshot round-trips"
    );
    assert_eq!(
        simulation::snapshot(&restored),
        snapshot,
        "the free `snapshot(&World)` wrapper is the adapter-facing path"
    );
}

#[test]
fn snapshot_is_ascending() {
    let mut world = World::new(Config::default());

    for id in [5, 1, 3] {
        world.spawn_player(id);
    }
    // Inserted out of order on purpose.
    for (bullet_id, x) in [(9, 300.0), (2, 130.0)] {
        world.spawn_bullet(&BulletSpawn {
            bullet_id,
            x,
            y: 130.0,
            dir: 1.0,
            owner_id: 3,
            seq: 0,
        });
    }

    let snapshot = world.snapshot();
    let player_ids: Vec<u8> = snapshot.players.iter().map(|p| p.id).collect();
    let bullet_ids: Vec<u16> = snapshot.bullets.iter().map(|b| b.id).collect();

    assert_eq!(player_ids, vec![1, 3, 5]);
    assert_eq!(bullet_ids, vec![2, 9]);
}

#[test]
fn snapshot_tracks_tick_and_next_bullet_id() {
    let mut world = World::new(Config::default());
    world.spawn_player(0);
    assert_eq!(world.tick(), 0);

    let out = simulation::step(&mut world, &[common::shooting(0, 1)]);

    assert_eq!(out.tick, 1);
    assert_eq!(world.tick(), 1);
    assert_eq!(world.snapshot().next_bullet_id, 1);
    assert_eq!(world.config().bullet_speed, Config::default().bullet_speed);
}

#[test]
fn apply_snapshot_replaces_dynamic_state() {
    let mut world = common::world();
    common::stage_player(&mut world, 0, Vec2::new(100.0, 200.0), 1.0, true, (0, 0));

    let mut staged = snapshot(&world);
    staged.tick = 42;
    staged.players[0].pos = Vec2::new(321.0, 123.0);
    staged.players[0].grounded = false;
    staged.next_bullet_id = 11;
    world.apply_snapshot(&staged);

    let after = world.snapshot();
    assert_eq!(after, staged, "apply_snapshot replaces the whole state");
    assert_eq!(world.tick(), 42);
    assert_eq!(after.next_bullet_id, 11);
}

// ---------------------------------------------------------------------------
// The tick bookkeeping phase 8 guarantees.
// ---------------------------------------------------------------------------

#[test]
fn step_advances_exactly_one_tick_per_call() {
    let mut world = World::new(Config::default());
    world.spawn_player(0);

    for expected in 1..=10 {
        let out = simulation::step(&mut world, &[]);
        assert_eq!(out.tick, expected);
        assert_eq!(world.tick(), expected);
    }
}
