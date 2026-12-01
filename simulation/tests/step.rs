//! Boxes 3.4–3.6 — `step` phases 1–9 (Task 3 RED).
//!
//! `step(world, inputs)` is the only state-advancing entry point (rule 5). Every
//! expectation below is derived from the spec's phase table and the legacy
//! `ServerWorld::update` order, with the two documented encodings:
//!
//! * a shot armed at tick N leaves `shoot_cooldown == 5` (not 4) at the end of
//!   that tick, so the next shot is allowed at N+5 (Box 3.2 pin);
//! * an accepted room change ends the tick at the canonical entry with
//!   `room_change_cooldown == Config::room_change_cooldown_ticks`.

mod common;

use glam::Vec2;
use simulation::World;
use simulation::config::{Config, TICK_DT};
use simulation::input::InputFrame;
use simulation::output::{InputAck, PlayerHit, SimulationOutput};
use simulation::room_graph::Direction;
use simulation::{snapshot, step};

// ---------------------------------------------------------------------------
// Phase 2 + the AC-17 signature
// ---------------------------------------------------------------------------

/// AC-17: one `World` and the frames, no `dt`, no clock, no RNG.
#[test]
fn step_signature_is_world_and_frames() {
    let f: fn(&mut World, &[InputFrame]) -> SimulationOutput = step;

    let mut world = common::world();
    let out = f(&mut world, &[]);

    assert_eq!(out.tick, 1);
    assert_eq!(world.tick(), 1);
    assert!(out.acked_inputs.is_empty());
    assert!(out.bullet_spawns.is_empty());
    assert!(out.player_hits.is_empty());
    assert!(out.respawns.is_empty());
    assert!(out.room_changes.is_empty());
}

/// AC-13/AC-14: unknown ids are dropped without spawning, duplicates are
/// last-wins after the stable sort.
#[test]
fn unknown_and_duplicate_frames() {
    let mut world = common::world();
    common::stage_player(&mut world, 0, Vec2::new(100.0, 100.0), 1.0, false, (0, 0));

    let unknown = common::moving_right(7, 3);
    let first = InputFrame {
        move_right: true,
        ..common::frame(0, 1)
    };
    let second = InputFrame {
        move_left: true,
        ..common::frame(0, 2)
    };

    let out = step(&mut world, &[unknown, first, second]);

    let snapshot = world.snapshot();
    assert_eq!(
        snapshot.players.len(),
        1,
        "a frame for an unspawned player must not spawn it"
    );
    assert_eq!(
        out.acked_inputs,
        vec![InputAck {
            player_id: 0,
            seq: 2
        }],
        "only the applied frame is acked, and duplicates collapse to the last"
    );

    let player = common::player(&world, 0);
    assert_eq!(player.last_input_seq, 2);
    assert_eq!(player.dir, -1.0, "the last duplicate wins");
    assert!(player.pos.x < 100.0);
}

// ---------------------------------------------------------------------------
// Phase 3 — movement
// ---------------------------------------------------------------------------

/// Phase 3 orders `Player::update(TICK_DT, level, input, &config)`: movement
/// reads the world's `Config`, and `Player::update` ignores `shoot`.
#[test]
fn movement_uses_config_and_ignores_shoot() {
    let config = Config {
        move_speed: 600.0,
        ..Config::default()
    };
    let mut world = World::new(config);
    common::stage_player(&mut world, 0, Vec2::new(100.0, 100.0), 1.0, false, (0, 0));

    let out = step(&mut world, &[common::moving_right(0, 1)]);

    let player = common::player(&world, 0);
    assert_eq!(
        player.pos.x,
        100.0 + 600.0 * TICK_DT,
        "one tick of `config.move_speed`"
    );
    assert_eq!(player.vel.x, 600.0 * TICK_DT);
    assert_eq!(player.dir, 1.0);
    assert!(
        out.bullet_spawns.is_empty(),
        "movement must not spawn bullets; shooting is phase 5"
    );

    // A shoot-only frame leaves the movement half untouched: `Player::update`
    // ignores `input.shoot`, and `step` owns the shot.
    let before_x = common::player(&world, 0).pos.x;
    let out = step(&mut world, &[common::shooting(0, 2)]);
    assert_eq!(common::player(&world, 0).pos.x, before_x);
    assert_eq!(
        out.bullet_spawns.len(),
        1,
        "the shoot edge is consumed by `step`, not by `Player::update`"
    );
}

#[test]
fn movement_is_stopped_by_a_wall() {
    let mut world = common::world();
    common::stage_player(&mut world, 0, Vec2::new(100.0, 100.0), 1.0, true, (0, 0));

    for seq in 0..120 {
        step(&mut world, &[common::moving_left(0, seq)]);
    }

    let player = common::player(&world, 0);
    assert!(
        player.pos.x >= 40.0,
        "the column-0 wall must stop the player, got x = {}",
        player.pos.x
    );
    assert!(
        player.pos.x < 100.0,
        "the player did move left before hitting the wall"
    );
    assert_eq!(player.dir, -1.0);
}

/// Phase 1 decrements both cooldowns for every player, ascending id.
#[test]
fn cooldowns_saturate_at_zero() {
    let mut world = common::world();
    common::spawn_and_patch(&mut world, 0, |player| {
        player.shoot_cooldown = 0;
        player.room_change_cooldown = 1;
    });

    step(&mut world, &[]);
    let player = common::player(&world, 0);

    assert_eq!(player.shoot_cooldown, 0, "saturating_sub keeps 0 at 0");
    assert_eq!(player.room_change_cooldown, 0);
}

// ---------------------------------------------------------------------------
// Phases 5/7 — a miss
// ---------------------------------------------------------------------------

/// Scenario 4: shoot and miss. The bullet spawns at the post-movement origin,
/// persists, and advances in phase 7 of the same tick.
#[test]
fn shoot_miss_spawns_at_origin_and_persists() {
    let mut world = common::world();
    common::stage_player(&mut world, 0, Vec2::new(100.0, 200.0), 1.0, true, (0, 0));

    let out = step(&mut world, &[common::shooting(0, 5)]);

    assert_eq!(out.player_hits.len(), 0);
    assert_eq!(out.respawns.len(), 0);
    assert_eq!(out.bullet_spawns.len(), 1);

    let spawn = out.bullet_spawns[0];
    // Post-movement origin: one tick of gravity has already been applied.
    let origin_y = 200.0 + common::gravity_step() + 19.0;
    assert_eq!(spawn.bullet_id, 0);
    assert_eq!(spawn.owner_id, 0);
    assert_eq!(spawn.seq, 5);
    assert_eq!(spawn.dir, 1.0);
    assert_eq!(spawn.x, 115.0, "origin is pos.x + w/2");
    assert_eq!(spawn.y, origin_y, "origin is pos.y + h/2");

    let snapshot = world.snapshot();
    assert_eq!(snapshot.bullets.len(), 1, "a miss persists the bullet");
    assert_eq!(snapshot.bullets[0].id, 0);
    assert_eq!(snapshot.bullets[0].owner_id, 0);
    assert_eq!(
        snapshot.bullets[0].pos.x,
        spawn.x + Config::default().bullet_speed * TICK_DT,
        "phase 7 advances the bullet in the same tick"
    );
    assert_eq!(snapshot.bullets[0].pos.y, spawn.y);
    assert_eq!(snapshot.next_bullet_id, 1);
    assert_eq!(
        common::player(&world, 0).shoot_cooldown,
        Config::default().shoot_cooldown_ticks,
        "shooting arms the cooldown at fire time and does not decrement it"
    );
}

// ---------------------------------------------------------------------------
// Phases 5/6 — a hit
// ---------------------------------------------------------------------------

/// Scenario 5: shoot and hit. The spawn event carries the impact X, the victim
/// dies and respawns in the same tick.
#[test]
fn shoot_hit_spawns_at_impact_and_respawns() {
    let mut world = common::world();
    common::stage_player(&mut world, 1, Vec2::new(100.0, 200.0), 1.0, true, (0, 0));
    common::stage_player(&mut world, 2, Vec2::new(400.0, 200.0), 1.0, true, (0, 0));

    let out = step(&mut world, &[common::shooting(1, 3)]);

    assert_eq!(
        out.player_hits,
        vec![PlayerHit {
            shooter_id: 1,
            victim_id: 2,
        }]
    );
    assert_eq!(out.respawns, vec![2]);
    assert_eq!(out.bullet_spawns.len(), 1);
    assert_eq!(
        out.bullet_spawns[0].x, 400.0,
        "a hit spawns the event at the impact X (the victim's near edge)"
    );
    assert_eq!(
        out.bullet_spawns[0].y,
        200.0 + common::gravity_step() + 19.0
    );

    let victim = common::player(&world, 2);
    assert_eq!(victim.pos, Vec2::new(100.0, 100.0), "phase 6 respawns");
    assert_eq!(victim.vel, Vec2::ZERO);
    assert_eq!(victim.dir, 1.0);
    assert!(!victim.grounded);
    assert_eq!(victim.room, (0, 0));
    assert_eq!(
        world.snapshot().bullets.len(),
        0,
        "a hit is hitscan: the bullet is not persisted"
    );
}

/// Scenario 6: two shooters hit the same victim in one tick. One death, credited
/// to the lowest shooter id; both bullets are emitted in ascending id order.
#[test]
fn lowest_shooter_id_credited_and_one_death_per_tick() {
    let mut world = common::world();
    common::stage_player(&mut world, 1, Vec2::new(100.0, 200.0), 1.0, true, (0, 0));
    common::stage_player(&mut world, 3, Vec2::new(700.0, 200.0), -1.0, true, (0, 0));
    common::stage_player(&mut world, 2, Vec2::new(400.0, 200.0), 1.0, true, (0, 0));

    let out = step(
        &mut world,
        &[common::shooting(3, 2), common::shooting(1, 1)],
    );

    assert_eq!(
        out.player_hits,
        vec![PlayerHit {
            shooter_id: 1,
            victim_id: 2,
        }],
        "exactly one death, credited to the lowest shooter id"
    );
    assert_eq!(out.respawns, vec![2]);
    assert_eq!(out.bullet_spawns.len(), 2);
    assert_eq!(out.bullet_spawns[0].bullet_id, 0);
    assert_eq!(out.bullet_spawns[0].owner_id, 1);
    assert_eq!(
        out.bullet_spawns[0].x, 400.0,
        "shooter 1 hits the victim's left edge"
    );
    assert_eq!(out.bullet_spawns[1].bullet_id, 1);
    assert_eq!(out.bullet_spawns[1].owner_id, 3);
    assert_eq!(
        out.bullet_spawns[1].x, 430.0,
        "shooter 3 fires leftwards and hits the victim's right edge"
    );

    // The victim is only respawned once.
    assert_eq!(common::player(&world, 2).pos, Vec2::new(100.0, 100.0));
}

// ---------------------------------------------------------------------------
// Phase 4 — room changes (scenarios 7/8/9)
// ---------------------------------------------------------------------------

#[test]
fn room_change_accepted_rejected_silent_in_cooldown() {
    // --- accepted -----------------------------------------------------------
    let mut accepted = common::world();
    common::stage_player(&mut accepted, 0, Vec2::new(766.0, 320.0), 1.0, true, (0, 0));

    let out = step(
        &mut accepted,
        &[InputFrame {
            room: Some(Direction::East),
            ..common::frame(0, 4)
        }],
    );

    assert_eq!(out.room_changes.len(), 1);
    let change = out.room_changes[0];
    assert!(change.accepted);
    assert_eq!(change.player_id, 0);
    assert_eq!(change.room, (1, 0));
    assert_eq!(change.pos, (10.0, 321.0), "canonical door entry");

    let player = common::player(&accepted, 0);
    assert_eq!(player.room, (1, 0));
    assert_eq!(player.pos, Vec2::new(10.0, 321.0));
    assert_eq!(player.vel, Vec2::ZERO);
    assert_eq!(player.dir, 1.0, "an accepted change preserves dir");
    assert_eq!(player.last_input_seq, 4, "and the acked seq");
    assert!(
        player.grounded,
        "grounded is recomputed in the target level"
    );
    assert_eq!(
        player.room_change_cooldown,
        Config::default().room_change_cooldown_ticks,
        "acceptance arms the cooldown"
    );

    // --- rejected ----------------------------------------------------------
    let mut rejected = common::world();
    common::stage_player(&mut rejected, 0, Vec2::new(100.0, 200.0), 1.0, true, (0, 0));

    let out = step(
        &mut rejected,
        &[InputFrame {
            room: Some(Direction::East),
            ..common::frame(0, 1)
        }],
    );

    assert_eq!(out.room_changes.len(), 1);
    let change = out.room_changes[0];
    assert!(!change.accepted, "not at the door trigger");
    assert_eq!(change.room, (0, 0));
    assert_eq!(change.pos.0, 100.0);
    let player = common::player(&rejected, 0);
    assert_eq!(player.room, (0, 0));
    assert_eq!(player.pos.x, 100.0, "a rejection mutates nothing");
    assert_eq!(
        player.room_change_cooldown,
        Config::default().room_change_cooldown_ticks,
        "a rejection arms the cooldown too"
    );

    // --- silently dropped during the cooldown ------------------------------
    let mut suppressed = common::world();
    common::spawn_and_patch(&mut suppressed, 0, |player| {
        player.pos = Vec2::new(766.0, 320.0);
        player.grounded = true;
        player.room = (0, 0);
        player.room_change_cooldown = 3;
    });

    let out = step(
        &mut suppressed,
        &[InputFrame {
            room: Some(Direction::East),
            ..common::frame(0, 1)
        }],
    );

    assert!(
        out.room_changes.is_empty(),
        "a request during cooldown produces no event at all"
    );
    let player = common::player(&suppressed, 0);
    assert_eq!(player.room, (0, 0), "and no teleport");
    assert_eq!(
        player.room_change_cooldown, 2,
        "phase 1 decremented, no re-arm"
    );
}

/// Phase order: a death in the same tick as an accepted room change wins —
/// respawn is the last state-mutating phase.
#[test]
fn room_change_then_death_respawns_to_origin() {
    let mut world = common::world();
    // Victim at the east door of room (0,0).
    common::stage_player(&mut world, 1, Vec2::new(766.0, 320.0), 1.0, true, (0, 0));
    // Shooter already in the target room, facing the canonical entry.
    common::stage_player(&mut world, 2, Vec2::new(100.0, 320.0), -1.0, true, (1, 0));

    let out = step(
        &mut world,
        &[
            InputFrame {
                room: Some(Direction::East),
                ..common::frame(1, 9)
            },
            common::shooting(2, 1),
        ],
    );

    assert_eq!(out.room_changes.len(), 1);
    assert!(out.room_changes[0].accepted);
    assert_eq!(out.room_changes[0].room, (1, 0));
    assert_eq!(
        out.player_hits,
        vec![PlayerHit {
            shooter_id: 2,
            victim_id: 1,
        }]
    );
    assert_eq!(out.respawns, vec![1]);

    let victim = common::player(&world, 1);
    assert_eq!(
        victim.room,
        (0, 0),
        "phase 6 respawn overrides the phase-4 room change"
    );
    assert_eq!(victim.pos, Vec2::new(100.0, 100.0));
    assert_eq!(
        victim.room_change_cooldown,
        Config::default().room_change_cooldown_ticks,
        "the respawn preserves the cooldown armed in phase 4"
    );
}

// ---------------------------------------------------------------------------
// Phase 7 — bullets
// ---------------------------------------------------------------------------

#[test]
fn bullet_advances_deactivates_and_drops() {
    let mut world = common::world();
    common::stage_player(&mut world, 0, Vec2::new(100.0, 100.0), 1.0, false, (0, 0));

    // Advances freely in the empty middle of room (0,0).
    world.spawn_bullet(&simulation::output::BulletSpawn {
        bullet_id: 0,
        x: 100.0,
        y: 219.0,
        dir: 1.0,
        owner_id: 0,
        seq: 0,
    });
    // Already inside the column-19 wall: deactivated this tick and dropped.
    world.spawn_bullet(&simulation::output::BulletSpawn {
        bullet_id: 1,
        x: 780.0,
        y: 219.0,
        dir: 1.0,
        owner_id: 0,
        seq: 0,
    });

    let out = step(&mut world, &[]);

    assert!(out.bullet_spawns.is_empty());
    let snapshot = world.snapshot();
    assert_eq!(snapshot.bullets.len(), 1, "inactive bullets are dropped");
    assert_eq!(snapshot.bullets[0].id, 0);
    assert_eq!(
        snapshot.bullets[0].pos.x,
        100.0 + Config::default().bullet_speed * TICK_DT
    );
    assert_eq!(snapshot.bullets[0].pos.y, 219.0);
}

/// B8 (branch 1/2) through `step`: a bullet has no room of its own; the level
/// comes from its owner, else the lowest-id spawned player's room.
#[test]
fn bullet_level_uses_owner_room_then_lowest_id() {
    // Room (0,0) row 5 is open from column 1 to 18; room (1,0) row 5 is walled
    // from column 1 to 14. A bullet at (300, 219) is inside that wall, so the
    // resolved room decides whether it survives — an observable difference, not
    // a bare position delta.
    let bullet = |bullet_id, owner_id| simulation::output::BulletSpawn {
        bullet_id,
        x: 300.0,
        y: 219.0,
        dir: 1.0,
        owner_id,
        seq: 0,
    };

    // Branch 1: the owner's room wins.
    let mut owner_room = common::world();
    common::stage_player(
        &mut owner_room,
        0,
        Vec2::new(100.0, 100.0),
        1.0,
        false,
        (0, 0),
    );
    owner_room.spawn_bullet(&bullet(0, 0));
    step(&mut owner_room, &[]);
    let snapshot = owner_room.snapshot();
    assert_eq!(
        snapshot.bullets.len(),
        1,
        "branch 1: the owner's room (0,0) is open at row 5"
    );
    assert_eq!(
        snapshot.bullets[0].pos.x,
        300.0 + Config::default().bullet_speed * TICK_DT
    );

    // Branch 2: an absent owner falls back to the lowest-id player's room.
    let mut fallback = common::world();
    common::stage_player(
        &mut fallback,
        4,
        Vec2::new(100.0, 100.0),
        1.0,
        false,
        (0, 0),
    );
    fallback.spawn_bullet(&bullet(0, 99));
    step(&mut fallback, &[]);
    assert_eq!(
        fallback.snapshot().bullets.len(),
        1,
        "branch 2: the lowest-id player's room (0,0) is open at row 5"
    );

    // Control: the same bullet is dropped when the resolved room has the wall.
    let mut control = common::world();
    common::stage_player(&mut control, 0, Vec2::new(100.0, 100.0), 1.0, false, (1, 0));
    control.spawn_bullet(&bullet(0, 0));
    step(&mut control, &[]);
    assert!(
        control.snapshot().bullets.is_empty(),
        "room (1,0) has a wall at (row 5, col 7), so the same bullet dies"
    );
}

/// B8 on a client-shaped world: one local player, bullets owned by an absent
/// remote id. They advance in the *local* room's level.
#[test]
fn remote_bullet_advances_in_local_room() {
    let bullet = simulation::output::BulletSpawn {
        bullet_id: 0,
        x: 300.0,
        y: 219.0,
        dir: 1.0,
        owner_id: 7,
        seq: 0,
    };

    let mut open = common::world();
    common::stage_player(&mut open, 0, Vec2::new(100.0, 100.0), 1.0, false, (0, 0));
    open.spawn_bullet(&bullet);
    step(&mut open, &[]);
    let snapshot = open.snapshot();
    assert_eq!(snapshot.bullets.len(), 1);
    assert_eq!(
        snapshot.bullets[0].pos.x,
        300.0 + Config::default().bullet_speed * TICK_DT,
        "a remote bullet advances against the local player's room"
    );
    assert_eq!(
        snapshot.players.len(),
        1,
        "the local world still holds only the local player"
    );

    let mut walled = common::world();
    common::stage_player(&mut walled, 0, Vec2::new(100.0, 100.0), 1.0, false, (1, 0));
    walled.spawn_bullet(&bullet);
    step(&mut walled, &[]);
    assert!(
        walled.snapshot().bullets.is_empty(),
        "the same remote bullet dies in the room whose level has the wall"
    );
}

/// B8 branch 3: no players at all — the bullet is deactivated and dropped.
#[test]
fn bullet_without_any_player_is_dropped() {
    let mut world = common::world();
    world.spawn_bullet(&simulation::output::BulletSpawn {
        bullet_id: 0,
        x: 100.0,
        y: 219.0,
        dir: 1.0,
        owner_id: 0,
        seq: 0,
    });

    step(&mut world, &[]);

    assert!(world.snapshot().bullets.is_empty());
    assert!(world.snapshot().players.is_empty());
}

/// AC-19: `next_bullet_id` wraps and scans forward for a free id.
#[test]
fn bullet_id_wraps_and_scans_free_id() {
    let mut world = common::world();
    common::stage_player(&mut world, 0, Vec2::new(100.0, 200.0), 1.0, true, (0, 0));
    world.spawn_bullet(&simulation::output::BulletSpawn {
        bullet_id: u16::MAX,
        x: 700.0,
        y: 219.0,
        dir: 1.0,
        owner_id: 0,
        seq: 0,
    });

    // The allocator restarts at the occupied u16::MAX.
    let mut staged = snapshot(&world);
    staged.next_bullet_id = u16::MAX;
    world.apply_snapshot(&staged);

    let out = step(&mut world, &[common::shooting(0, 1)]);

    assert_eq!(out.bullet_spawns.len(), 1);
    assert_eq!(
        out.bullet_spawns[0].bullet_id, 0,
        "wrap skips the occupied u16::MAX and takes the free id 0"
    );

    let snapshot = world.snapshot();
    assert_eq!(snapshot.next_bullet_id, 1);
    let ids: Vec<u16> = snapshot.bullets.iter().map(|b| b.id).collect();
    assert_eq!(ids, vec![0, u16::MAX], "ascending id, both active");
}

// ---------------------------------------------------------------------------
// Shoot cooldown cadence
// ---------------------------------------------------------------------------

#[test]
fn shoot_cooldown_is_five_ticks() {
    let mut world = common::world();
    common::stage_player(&mut world, 0, Vec2::new(100.0, 200.0), 1.0, true, (0, 0));

    let first = step(&mut world, &[common::shooting(0, 1)]);
    assert_eq!(first.bullet_spawns.len(), 1, "fire at N");
    assert_eq!(
        common::player(&world, 0).shoot_cooldown,
        Config::default().shoot_cooldown_ticks,
        "armed at fire time, not decremented in the same tick"
    );

    // N+1 .. N+4: the cooldown blocks the shot even though `shoot` is held.
    for seq in 2..=5 {
        let blocked = step(&mut world, &[common::shooting(0, seq)]);
        assert!(
            blocked.bullet_spawns.is_empty(),
            "tick N+{} must not fire",
            seq - 1
        );
    }
    assert_eq!(common::player(&world, 0).shoot_cooldown, 1);

    // N+5: phase 1 takes the cooldown to 0 and the shot is allowed again.
    let again = step(&mut world, &[common::shooting(0, 6)]);
    assert_eq!(again.bullet_spawns.len(), 1, "fire again at N+5");
    assert_eq!(again.bullet_spawns[0].bullet_id, 1);
}

// ---------------------------------------------------------------------------
// Phase 8/9 — tick and output ordering
// ---------------------------------------------------------------------------

/// AC-18: tick wrap at `u64::MAX`.
#[test]
fn tick_wraps_at_u64_max() {
    let mut world = common::world();
    world.spawn_player(0);

    let mut staged = snapshot(&world);
    staged.tick = u64::MAX;
    world.apply_snapshot(&staged);

    let out = step(&mut world, &[]);

    assert_eq!(world.tick(), 0, "wrapping_add(1)");
    assert_eq!(out.tick, 0, "the output reports the post-increment value");
}

/// AC-22: every output vector is sorted by its id, whatever order the caller
/// used. `player_hits` is sorted by victim id, which here is *not* shooter
/// order.
#[test]
fn output_vectors_sorted() {
    let mut world = common::world();
    // Shooter 1 → victim 4, shooter 2 → victim 3.
    common::stage_player(&mut world, 1, Vec2::new(100.0, 100.0), 1.0, true, (0, 0));
    common::stage_player(&mut world, 2, Vec2::new(100.0, 200.0), 1.0, true, (0, 0));
    common::stage_player(&mut world, 3, Vec2::new(400.0, 200.0), 1.0, true, (0, 0));
    common::stage_player(&mut world, 4, Vec2::new(400.0, 100.0), 1.0, true, (0, 0));

    // Deliberately shuffled caller order.
    let out = step(
        &mut world,
        &[
            common::shooting(2, 20),
            common::frame(4, 40),
            common::shooting(1, 10),
            common::frame(3, 30),
        ],
    );

    let acked: Vec<u8> = out.acked_inputs.iter().map(|ack| ack.player_id).collect();
    assert_eq!(acked, vec![1, 2, 3, 4], "acked_inputs sorted by player_id");

    let spawn_ids: Vec<u16> = out.bullet_spawns.iter().map(|b| b.bullet_id).collect();
    assert_eq!(spawn_ids, vec![0, 1], "bullet_spawns sorted by bullet_id");

    let hits: Vec<(u8, u8)> = out
        .player_hits
        .iter()
        .map(|hit| (hit.shooter_id, hit.victim_id))
        .collect();
    assert_eq!(
        hits,
        vec![(2, 3), (1, 4)],
        "player_hits sorted by victim_id, not shooter_id"
    );
    assert_eq!(out.respawns, vec![3, 4], "respawns sorted");
    assert!(out.room_changes.is_empty());
}
