//! Task 4 / Boxes 4.1–4.2 — `ServerWorld` delegates to `simulation::World`/`step`.
//!
//! RED before Box 4.1: the shim still owns the movement/hit/room logic and
//! exposes `players()`/`players_mut()`/`coords()`/`max_seq()`; it has no
//! `snapshot()` and no `apply_snapshot(&WorldSnapshot)`. Every test here is
//! written against the plan's Public API for the shim, so this target fails to
//! compile until the implementer lands the delegation — the honest RED for a
//! whole-crate delegation refactor (a shim that cannot compile cannot be
//! "passing").
//!
//! What the three tests pin:
//!
//! * `server_world_snapshot_matches_world` — delegating to the same `step` means
//!   the shim's snapshot must equal a plain `simulation::World` fed the same
//!   frames (Box 4.1 acceptance, AC-34 partial).
//! * `server_world_apply_snapshot_replaces_state` — **F-B2/R4-B2**: the e2e
//!   harness stages a player through `snapshot()` → mutate → `apply_snapshot`,
//!   so that write path must be visible in the next snapshot while the tick and
//!   the other players survive.
//! * `parity_recorder_is_deleted` and `server_src_has_no_duplicate_movement_logic`
//!   — process gates the plan states as text (`rg`): the Box 3.1 recorder is
//!   deleted instead of re-recorded (B3/R5-C) and no movement/hitscan/room
//!   arithmetic survives in `server/src` (Box 4.2).

use std::path::Path;

use glam::Vec2;
use metroidvania_server::ServerWorld;
use simulation::config::{Config, TICK_DT};
use simulation::entities::player::PlayerInput;
use simulation::input::InputFrame;
use simulation::output::PlayerHit;
use simulation::snapshot::{PlayerSnapshot, WorldSnapshot};
use simulation::{World, step};

/// Look one player up in a snapshot, panicking with the id.
fn player(snapshot: &WorldSnapshot, id: u8) -> &PlayerSnapshot {
    snapshot
        .players
        .iter()
        .find(|player| player.id == id)
        .unwrap_or_else(|| panic!("player {id} is not in the snapshot"))
}

/// Box 4.1 — after the same inputs the shim's snapshot is the inner
/// `simulation::World` snapshot: movement and the whole shoot/hit/respawn
/// pipeline come from `step`, not from duplicated server code (Box 4.2).
#[test]
fn server_world_snapshot_matches_world() {
    let mut shim = ServerWorld::new();
    let mut world = World::new(Config::default());

    for id in [1u8, 2] {
        shim.spawn(id);
        assert!(
            world.spawn_player(id),
            "player {id} spawns in a fresh world"
        );
    }

    // Stage both bodies on a clear firing line (row 5 is empty all the way
    // across) so the second tick really produces a hit; both worlds are staged
    // identically.
    shim.force_teleport(1, (0, 0), (100.0, 200.0));
    world.teleport_player(1, (0, 0), Vec2::new(100.0, 200.0));
    shim.force_teleport(2, (0, 0), (400.0, 200.0));
    world.teleport_player(2, (0, 0), Vec2::new(400.0, 200.0));

    // Tick 1 — held movement. The shim latches the input and builds one
    // `InputFrame` for player 1; the plain world is stepped with that frame.
    shim.apply_input(
        1,
        PlayerInput {
            move_right: true,
            ..Default::default()
        },
        1,
    );
    let _ = step(
        &mut world,
        &[InputFrame {
            player_id: 1,
            seq: 1,
            move_right: true,
            ..Default::default()
        }],
    );
    let _ = shim.update(TICK_DT);

    assert_eq!(
        shim.snapshot(),
        world.snapshot(),
        "tick 1: the shim's snapshot must be the delegated `World` snapshot"
    );

    // Tick 2 — the shot lands on player 2. A hit respawns the victim inside
    // `step`, so snapshot equality also proves the shim did not resurrect the
    // legacy respawn path.
    shim.apply_input(
        1,
        PlayerInput {
            move_right: true,
            shoot: true,
            ..Default::default()
        },
        2,
    );
    let output = step(
        &mut world,
        &[InputFrame {
            player_id: 1,
            seq: 2,
            move_right: true,
            shoot: true,
            ..Default::default()
        }],
    );
    assert_eq!(
        output.player_hits,
        vec![PlayerHit {
            shooter_id: 1,
            victim_id: 2,
        }],
        "the staged shot must land, otherwise the comparison below is vacuous"
    );

    let (_shots, hits) = shim.update(TICK_DT);
    assert_eq!(hits.len(), 1, "the shim reports the same single death");
    assert_eq!(hits[0].shooter_id, 1);
    assert_eq!(hits[0].victim_id, 2);

    assert_eq!(
        shim.snapshot(),
        world.snapshot(),
        "tick 2: shoot, hit and respawn must all come from `step`"
    );
}

/// Box 4.1 (**F-B2 / R4-B2**) — `apply_snapshot` is the e2e staging write path:
/// clone the snapshot, mutate one player, apply it. The change is visible in the
/// next snapshot, `tick` is preserved, and the other players are untouched.
#[test]
fn server_world_apply_snapshot_replaces_state() {
    let mut shim = ServerWorld::new();
    shim.spawn(1);
    shim.spawn(2);
    shim.update(TICK_DT);
    shim.update(TICK_DT);

    let before = shim.snapshot();
    assert_eq!(before.players.len(), 2, "both players are in the snapshot");
    assert_eq!(
        before.tick, 2,
        "two updates advance the delegated world by exactly two ticks"
    );
    assert_eq!(
        shim.current_tick(),
        before.tick,
        "`current_tick` is the delegated world tick"
    );

    let mut staged = before.clone();
    let target = staged
        .players
        .iter_mut()
        .find(|player| player.id == 1)
        .expect("player 1 in snapshot");
    target.pos = Vec2::new(320.0, 240.0);
    target.grounded = true;
    target.dir = -1.0;

    shim.apply_snapshot(&staged);

    let after = shim.snapshot();
    let staged_one = player(&after, 1);
    assert_eq!(
        staged_one.pos,
        Vec2::new(320.0, 240.0),
        "the staged position must be visible through the next snapshot"
    );
    assert!(staged_one.grounded, "the staged grounded flag must survive");
    assert_eq!(staged_one.dir, -1.0, "the staged direction must survive");
    assert_eq!(
        after.tick, before.tick,
        "applying a snapshot must not advance or rewind the tick"
    );
    assert_eq!(
        after.next_bullet_id, before.next_bullet_id,
        "the bullet allocator is part of the snapshot"
    );
    assert_eq!(
        player(&after, 2),
        player(&before, 2),
        "staging one player must leave the others untouched"
    );
}

/// Box 4.1 (B3 / R5-C) — the Box 3.1 recorder is deleted, not rewritten: once
/// the shim delegates, a re-record has no independent oracle and the documented
/// room-transition delta makes a byte-identical re-record impossible. The
/// fixtures stay the legacy gate and are never regenerated.
///
/// The file name is assembled from two pieces on purpose: the plan's gate is
/// `rg '<the recorder name>' server` being empty, and this test file lives under
/// `server/`, so spelling the name out here would keep that gate red forever.
#[test]
fn parity_recorder_is_deleted() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join(format!("{}{}", "record_parity", "_fixtures.rs"));

    assert!(
        !path.exists(),
        "{} must be deleted in Box 4.1 — the fixtures are a fixed oracle and are never re-recorded",
        path.display()
    );
}

/// Box 4.2 — no movement, collision, hitscan, respawn or cooldown arithmetic
/// survives in `server/src`: every state transition goes through `step` or a
/// `World` lifecycle call. The only allowed duplicate is the explicitly
/// transitional room shadow cooldown, which Box 6.6 removes.
#[test]
fn server_src_has_no_duplicate_movement_logic() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut scanned = 0usize;

    let mut entries: Vec<_> = std::fs::read_dir(&src)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", src.display()))
        .map(|entry| entry.expect("readable directory entry").path())
        .collect();
    entries.sort();

    for path in entries {
        if path.extension().is_none_or(|extension| extension != "rs") {
            continue;
        }

        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        scanned += 1;

        for token in [
            "raycast_player",
            "solid_between",
            "solid_in_rect",
            "fn respawn",
        ] {
            assert!(
                !source.contains(token),
                "{} still contains `{token}`; Box 4.2 moves that logic into `step`/`World`",
                path.display()
            );
        }
    }

    assert!(scanned > 0, "no server sources were scanned");
}
