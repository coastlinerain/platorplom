//! Task 2 RED — Boxes 2.2–2.4: input, output and snapshot value types.
//!
//! RED signal: these types do not exist until Boxes 2.2–2.4 land, so this
//! target does not compile. That is the same convention as `tests/compile_test.rs`
//! (Task 1 RED).
//!
//! **Serialization.** ADR-0005 keeps `simulation` free of a serialization
//! backend (and of dev-dependencies), so the concrete `postcard` round-trip for
//! `WorldSnapshot`/`InputFrame` lives in `headless/tests/` (Task 8). Here we pin
//! the same guarantee at this task boundary: every type that the spec marks
//! `serde::Serialize`/`Deserialize` must satisfy those bounds, and the exact
//! field set is pinned by full struct literals/patterns with no `..` (a missing
//! *or* extra field is a compile error). `SimulationOutput` is deliberately not
//! serde (it crosses the `step` seam, not the wire).

use glam::Vec2;
use protocol::Direction;
use serde::Serialize;
use serde::de::DeserializeOwned;
use simulation::{
    BulletSnapshot, BulletSpawn, InputAck, InputFrame, InputIntent, PlayerHit, PlayerSnapshot,
    RoomChange, SimulationOutput, WorldSnapshot,
};

fn assert_serde<T: Serialize + DeserializeOwned>() {}
fn assert_copy<T: Copy>() {}
fn assert_eq_impl<T: Eq>() {}
fn assert_value<T: Clone + PartialEq + std::fmt::Debug>() {}

#[test]
fn input_frame_shape_and_intent_projection() {
    let intent = InputIntent {
        move_left: true,
        move_right: false,
        jump: true,
        shoot: true,
        room: Some(Direction::West),
    };
    let frame = InputFrame::from_intent(3, 42, intent);

    // Full pattern, no `..`: pins the exact field set (no float, no timestamp).
    let InputFrame {
        player_id,
        seq,
        move_left,
        move_right,
        jump,
        shoot,
        room,
    } = frame;

    assert_eq!(player_id, 3);
    assert_eq!(seq, 42);
    assert!(move_left);
    assert!(!move_right);
    assert!(jump);
    assert!(shoot);
    assert_eq!(room, Some(Direction::West));

    // `room` is a door request, not movement: it must not leak into
    // `PlayerInput` (which has no room field).
    let player_input = frame.to_player_input();
    assert!(player_input.move_left);
    assert!(!player_input.move_right);
    assert!(player_input.jump);
    assert!(player_input.shoot);

    // Full literal, no `..`: an extra field on `InputFrame` would fail here too.
    let literal = InputFrame {
        player_id: 3,
        seq: 42,
        move_left: true,
        move_right: false,
        jump: true,
        shoot: true,
        room: Some(Direction::West),
    };
    assert_eq!(literal, frame);

    assert_copy::<InputFrame>();
    assert_eq_impl::<InputFrame>();
    assert_serde::<InputFrame>();
}

#[test]
fn input_frame_default_is_neutral() {
    let frame = InputFrame::default();

    assert_eq!(frame.player_id, 0);
    assert_eq!(frame.seq, 0);
    assert!(!frame.move_left);
    assert!(!frame.move_right);
    assert!(!frame.jump);
    assert!(!frame.shoot);
    assert_eq!(frame.room, None);
}

#[test]
fn simulation_output_shape_matches_events() {
    let output = SimulationOutput {
        tick: 17,
        acked_inputs: vec![InputAck {
            player_id: 2,
            seq: 9,
        }],
        bullet_spawns: vec![BulletSpawn {
            bullet_id: 4,
            x: 1.5,
            y: -2.5,
            dir: -1.0,
            owner_id: 2,
            seq: 9,
        }],
        player_hits: vec![PlayerHit {
            shooter_id: 2,
            victim_id: 1,
        }],
        respawns: vec![1],
        room_changes: vec![RoomChange {
            player_id: 2,
            accepted: true,
            room: (1, 0),
            pos: (10.0, 320.0),
        }],
    };

    // Full pattern, no `..`: a `player_positions` field (or any extra field)
    // would be an unmentioned-pattern-field compile error, and a missing field
    // would be a missing-field compile error (AC-22 shape).
    let SimulationOutput {
        tick,
        acked_inputs,
        bullet_spawns,
        player_hits,
        respawns,
        room_changes,
    } = output;

    assert_eq!(tick, 17);
    assert_eq!(acked_inputs.len(), 1);
    assert_eq!(bullet_spawns.len(), 1);
    assert_eq!(player_hits.len(), 1);
    assert_eq!(respawns, vec![1]);
    assert_eq!(room_changes.len(), 1);

    let InputAck { player_id, seq } = acked_inputs[0];
    assert_eq!(player_id, 2);
    assert_eq!(seq, 9);

    let BulletSpawn {
        bullet_id,
        x,
        y,
        dir,
        owner_id,
        seq,
    } = bullet_spawns[0];
    assert_eq!(bullet_id, 4);
    assert_eq!(x, 1.5);
    assert_eq!(y, -2.5);
    assert_eq!(dir, -1.0);
    assert_eq!(owner_id, 2);
    assert_eq!(seq, 9);

    let PlayerHit {
        shooter_id,
        victim_id,
    } = player_hits[0];
    assert_eq!(shooter_id, 2);
    assert_eq!(victim_id, 1);

    let RoomChange {
        player_id,
        accepted,
        room,
        pos,
    } = room_changes[0];
    assert_eq!(player_id, 2);
    assert!(accepted);
    assert_eq!(room, (1, 0));
    assert_eq!(pos, (10.0, 320.0));

    assert_value::<SimulationOutput>();
    assert_copy::<InputAck>();
    assert_copy::<BulletSpawn>();
    assert_copy::<PlayerHit>();
    assert_copy::<RoomChange>();
}

#[test]
fn world_snapshot_shape_and_serde() {
    let snapshot = WorldSnapshot {
        tick: 99,
        players: vec![PlayerSnapshot {
            id: 1,
            pos: Vec2::new(10.5, -20.25),
            vel: Vec2::new(0.0, 3.5),
            w: 30.0,
            h: 38.0,
            dir: -1.0,
            grounded: true,
            room: (2, 1),
            last_input_seq: 1234,
            shoot_cooldown: 3,
            room_change_cooldown: 6,
        }],
        bullets: vec![BulletSnapshot {
            id: 7,
            pos: Vec2::new(1.0, 2.0),
            vel: Vec2::new(400.0, 0.0),
            owner_id: 1,
        }],
        next_bullet_id: 8,
    };

    // Full pattern, no `..`: `WorldSnapshot` carries no map/levels and
    // `BulletSnapshot` carries no room (B8 derives the level from the owner).
    let WorldSnapshot {
        tick,
        players,
        bullets,
        next_bullet_id,
    } = snapshot;

    assert_eq!(tick, 99);
    assert_eq!(next_bullet_id, 8);
    assert_eq!(players.len(), 1);
    assert_eq!(bullets.len(), 1);

    let PlayerSnapshot {
        id,
        pos,
        vel,
        w,
        h,
        dir,
        grounded,
        room,
        last_input_seq,
        shoot_cooldown,
        room_change_cooldown,
    } = &players[0];
    assert_eq!(*id, 1);
    assert_eq!(*pos, Vec2::new(10.5, -20.25));
    assert_eq!(*vel, Vec2::new(0.0, 3.5));
    assert_eq!(*w, 30.0);
    assert_eq!(*h, 38.0);
    assert_eq!(*dir, -1.0);
    assert!(*grounded);
    assert_eq!(*room, (2, 1));
    assert_eq!(*last_input_seq, 1234);
    assert_eq!(*shoot_cooldown, 3);
    assert_eq!(*room_change_cooldown, 6);

    let BulletSnapshot {
        id,
        pos,
        vel,
        owner_id,
    } = &bullets[0];
    assert_eq!(*id, 7);
    assert_eq!(*pos, Vec2::new(1.0, 2.0));
    assert_eq!(*vel, Vec2::new(400.0, 0.0));
    assert_eq!(*owner_id, 1);

    assert_value::<WorldSnapshot>();
    assert_serde::<WorldSnapshot>();
    assert_serde::<PlayerSnapshot>();
    assert_serde::<BulletSnapshot>();
    // `Vec2`'s serde impl comes from glam's `serde` feature (manifest pin).
    assert_serde::<Vec2>();
}

#[test]
fn types_are_reachable_at_module_and_root_paths() {
    // Box 2.2–2.4 declare the modules and re-export the types at the crate
    // root; both paths must name the same nominal type.
    let _: fn(simulation::input::InputFrame) -> InputFrame = std::convert::identity;
    let _: fn(simulation::input::InputIntent) -> InputIntent = std::convert::identity;
    let _: fn(simulation::output::SimulationOutput) -> SimulationOutput = std::convert::identity;
    let _: fn(simulation::output::InputAck) -> InputAck = std::convert::identity;
    let _: fn(simulation::output::BulletSpawn) -> BulletSpawn = std::convert::identity;
    let _: fn(simulation::output::PlayerHit) -> PlayerHit = std::convert::identity;
    let _: fn(simulation::output::RoomChange) -> RoomChange = std::convert::identity;
    let _: fn(simulation::snapshot::WorldSnapshot) -> WorldSnapshot = std::convert::identity;
    let _: fn(simulation::snapshot::PlayerSnapshot) -> PlayerSnapshot = std::convert::identity;
    let _: fn(simulation::snapshot::BulletSnapshot) -> BulletSnapshot = std::convert::identity;
}
