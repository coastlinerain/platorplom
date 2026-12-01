//! Task 5 (Boxes 5.1–5.3) — the local player lives in a `simulation::World`.
//!
//! These are the RED tests from the plan's *Task 5 RED* table, plus the Box 5.2
//! behaviours that the client wiring must preserve (solid guard, replay, bullet
//! unification, respawn) and the Box 5.3 deletion gate.
//!
//! RED is compile-RED for Boxes 5.1/5.2 (`World::new` gains the player id,
//! `snapshot`/`advance_local_input`/`remote_*` do not exist yet). Box 5.3's
//! `prediction_module_is_deleted` is a run-time RED: it fails while the file is
//! still present.
//!
//! Public seams under test (from the plan's `client` transitional shim):
//! `World::{new, player_id, snapshot, snapshot_room, stage_local,
//! stage_local_room, advance_local_input, take_pending_room,
//! set_last_acked_seq, last_acked_seq, remote_players,
//! remote_interp_snapshot_count, remote_room}` plus `handle_packet`.

use std::path::{Path, PathBuf};

use glam::Vec2;
use metroidvania_rust::network::packet_io::PacketIO;
use metroidvania_rust::network::world::handle_packet;
use metroidvania_rust::world::game::World;
use protocol::Direction;
use protocol::GamePacket;
use simulation::config::{Config, TICK_DT};
use simulation::input::InputIntent;
use simulation::maps::Map;

/// Minimal `PacketIO` for tests that never need the network.
struct DummyPacketIO;

impl PacketIO for DummyPacketIO {
    fn try_recv(&mut self) -> Option<GamePacket> {
        None
    }

    fn send(&mut self, _packet: GamePacket) {}
}

fn world(player_id: u8) -> World {
    World::new(Map::new(), Box::new(DummyPacketIO), player_id)
}

fn player_pos(world: &World) -> Vec2 {
    world
        .snapshot()
        .players
        .first()
        .expect("the local world always holds the local player")
        .pos
}

fn own_player_pos(seq: u16, room: (u8, u8), pos: Vec2, dir: f32) -> GamePacket {
    GamePacket::PlayerPos {
        id: 1,
        x: pos.x,
        y: pos.y,
        dir,
        level_x: room.0,
        level_y: room.1,
        last_seq: seq,
        server_tick: 5,
        server_time_ms: 1_000,
    }
}

fn remote_player_pos(id: u8, seq: u16, room: (u8, u8), pos: Vec2) -> GamePacket {
    GamePacket::PlayerPos {
        id,
        x: pos.x,
        y: pos.y,
        dir: -1.0,
        level_x: room.0,
        level_y: room.1,
        last_seq: seq,
        server_tick: 5,
        server_time_ms: 1_000,
    }
}

// ---------------------------------------------------------------------------
// Box 5.1 — the local player is the only simulated body
// ---------------------------------------------------------------------------

#[test]
fn local_world_holds_only_local_player() {
    let world = world(7);

    assert_eq!(
        world.player_id(),
        7,
        "the constructor takes the plain u8 id"
    );
    assert_eq!(world.snapshot_room(), (0, 0));

    let snapshot = world.snapshot();
    assert_eq!(
        snapshot.players.len(),
        1,
        "the local World simulates exactly one player"
    );
    assert_eq!(snapshot.players[0].id, 7);
    assert_eq!(snapshot.players[0].pos, Vec2::new(100.0, 100.0));
    assert_eq!(snapshot.players[0].room, (0, 0));
    assert_eq!(snapshot.tick, 0);

    assert!(
        world.remote_players().is_empty(),
        "remote players are interpolation state, never simulated"
    );
    assert_eq!(world.remote_interp_snapshot_count(7), 0);
    assert_eq!(world.remote_room(7), None);
}

#[test]
fn one_prediction_tick_advances_the_local_world() {
    let mut world = world(3);

    let (frame, output) = world.advance_local_input(InputIntent {
        move_right: true,
        ..InputIntent::default()
    });

    assert_eq!(frame.player_id, 3);
    assert!(
        frame.move_right,
        "the server-bound frame carries the intent"
    );
    assert_eq!(output.tick, 1);

    let snapshot = world.snapshot();
    assert_eq!(snapshot.tick, 1, "one call == one `step`");
    assert_eq!(snapshot.players.len(), 1);
    assert!(
        snapshot.players[0].pos.x > 100.0,
        "the predicted body moved right"
    );
}

#[test]
fn pending_room_attached_to_next_frame() {
    let mut world = world(1);
    // The raw (0,0) East door band, exactly as the legacy room-change tests
    // staged it.
    world.stage_local(Vec2::new(766.0, 320.0));

    // This tick predicts and detects the door, recording the pending request.
    let _ = world.advance_local_input(InputIntent::default());

    // The request is attached to the *next* prediction frame.
    let (frame, _) = world.advance_local_input(InputIntent::default());
    assert_eq!(
        frame.room,
        Some(Direction::East),
        "the pending door request is attached to the next frame"
    );

    assert_eq!(
        world.take_pending_room(),
        Some(Direction::East),
        "the harness sends this as the separate RequestRoomChange packet"
    );
    assert_eq!(
        world.take_pending_room(),
        None,
        "taking the request clears it"
    );
}

#[test]
fn bullet_spawn_unifies_own_and_remote_in_the_local_world() {
    let mut world = world(1);

    handle_packet(
        &mut world,
        GamePacket::BulletSpawn {
            bullet_id: 1,
            x: 150.0,
            y: 200.0,
            dir: 1.0,
            owner_id: 1,
            seq: 4,
        },
    );
    handle_packet(
        &mut world,
        GamePacket::BulletSpawn {
            bullet_id: 2,
            x: 300.0,
            y: 220.0,
            dir: -1.0,
            owner_id: 2,
            seq: 5,
        },
    );

    let snapshot = world.snapshot();
    assert_eq!(
        snapshot.bullets.len(),
        2,
        "own and remote bullets share the local World; owner_id is the only split"
    );
    let own = snapshot
        .bullets
        .iter()
        .find(|bullet| bullet.id == 1)
        .expect("own bullet");
    assert_eq!(own.owner_id, 1);
    assert_eq!(own.pos, Vec2::new(150.0, 200.0));
    let remote = snapshot
        .bullets
        .iter()
        .find(|bullet| bullet.id == 2)
        .expect("remote bullet");
    assert_eq!(remote.owner_id, 2);
    assert_eq!(remote.pos, Vec2::new(300.0, 220.0));

    // Re-applying a spawn is a no-op keyed by bullet id.
    handle_packet(
        &mut world,
        GamePacket::BulletSpawn {
            bullet_id: 1,
            x: 999.0,
            y: 999.0,
            dir: 1.0,
            owner_id: 1,
            seq: 4,
        },
    );
    let snapshot = world.snapshot();
    assert_eq!(snapshot.bullets.len(), 2, "duplicate bullet id ignored");
    assert_eq!(snapshot.bullets[0].pos, Vec2::new(150.0, 200.0));
}

#[test]
fn remote_players_view_and_interp_count() {
    let mut world = world(1);

    handle_packet(
        &mut world,
        remote_player_pos(2, 10, (0, 0), Vec2::new(400.0, 200.0)),
    );

    let remote = world.remote_players();
    assert_eq!(remote.len(), 1);
    assert_eq!(remote[0].id, 2);
    assert_eq!(remote[0].pos, Vec2::new(400.0, 200.0));
    assert_eq!(remote[0].coords, (0, 0));
    assert!(
        world.remote_interp_snapshot_count(2) > 0,
        "a remote PlayerPos pushes an interpolation snapshot"
    );
    assert_eq!(
        world.remote_interp_snapshot_count(99),
        0,
        "unknown ids report zero"
    );
    assert_eq!(world.remote_room(2), Some((0, 0)));
    assert_eq!(world.remote_room(99), None);

    // The remote's room is tracked across rooms, even when the same-room view
    // would omit it.
    handle_packet(
        &mut world,
        remote_player_pos(2, 11, (1, 0), Vec2::new(50.0, 60.0)),
    );
    assert_eq!(world.remote_room(2), Some((1, 0)));
    assert_eq!(
        world
            .remote_players()
            .iter()
            .find(|view| view.id == 2)
            .expect("remote view")
            .coords,
        (1, 0)
    );

    // The remote body never enters the local simulation.
    assert_eq!(world.snapshot().players.len(), 1);

    handle_packet(&mut world, GamePacket::Leave { id: 2 });
    assert!(world.remote_players().is_empty());
    assert_eq!(world.remote_interp_snapshot_count(2), 0);
    assert_eq!(world.remote_room(2), None);
}

// ---------------------------------------------------------------------------
// Box 5.2 — correction, stale guard, replay, respawn
// ---------------------------------------------------------------------------

#[test]
fn own_player_pos_skips_stale_seq() {
    let mut world = world(1);
    world.stage_local(Vec2::new(100.0, 100.0));
    world.set_last_acked_seq(100);

    // Older than the last ack: ignored entirely.
    handle_packet(
        &mut world,
        own_player_pos(50, (0, 0), Vec2::new(900.0, 900.0), -1.0),
    );
    assert_eq!(player_pos(&world), Vec2::new(100.0, 100.0));
    assert_eq!(world.last_acked_seq(), 100);

    // Newer: adopted.
    handle_packet(
        &mut world,
        own_player_pos(101, (0, 0), Vec2::new(120.0, 100.0), -1.0),
    );
    assert_eq!(player_pos(&world), Vec2::new(120.0, 100.0));
    assert_eq!(world.last_acked_seq(), 101);
}

#[test]
fn own_player_pos_adopts_a_new_room() {
    let mut world = world(1);
    world.stage_local(Vec2::new(766.0, 320.0));

    handle_packet(
        &mut world,
        own_player_pos(11, (1, 0), Vec2::new(10.0, 321.0), -1.0),
    );

    assert_eq!(world.snapshot_room(), (1, 0));
    assert_eq!(player_pos(&world), Vec2::new(10.0, 321.0));
    assert_eq!(world.last_acked_seq(), 11);
}

#[test]
fn solid_correction_advances_the_ack_without_moving_the_body() {
    let mut world = world(1);
    world.stage_local(Vec2::new(100.0, 100.0));
    world.set_last_acked_seq(0);

    // (0,0) is inside the wall ring of room (0,0): the solid guard lives inside
    // `simulation::prediction::reconcile`, so the *ack* still advances while the
    // application is skipped (the legacy client pre-check skipped the whole
    // call and left `last_acked_seq` behind).
    handle_packet(
        &mut world,
        own_player_pos(7, (0, 0), Vec2::new(0.0, 0.0), -1.0),
    );

    let snapshot = world.snapshot();
    assert_eq!(snapshot.players[0].pos, Vec2::new(100.0, 100.0));
    assert_eq!(snapshot.players[0].dir, 1.0);
    assert_eq!(
        world.last_acked_seq(),
        7,
        "the correction is still acknowledged"
    );
}

#[test]
fn own_player_pos_replays_unacknowledged_inputs() {
    let mut world = world(1);
    world.stage_local(Vec2::new(100.0, 100.0));

    // Three predicted move-right ticks; the first frame's seq is the ack we
    // will later receive.
    let mut first_seq = None;
    for _ in 0..3 {
        let (frame, _) = world.advance_local_input(InputIntent {
            move_right: true,
            ..InputIntent::default()
        });
        first_seq.get_or_insert(frame.seq);
    }
    assert!(player_pos(&world).x > 100.0);

    // Ack only the first entry: the other two survive and replay from the
    // corrected position.
    let ack = first_seq.expect("three predicted frames");
    handle_packet(
        &mut world,
        own_player_pos(ack, (0, 0), Vec2::new(100.0, 100.0), 1.0),
    );

    let expected = 100.0 + 2.0 * Config::default().move_speed * TICK_DT;
    let actual = player_pos(&world).x;
    assert!(
        (actual - expected).abs() < 0.5,
        "reconcile replays the two unacked entries through `step`; expected {expected}, got {actual}"
    );
    assert_eq!(world.last_acked_seq(), ack);
}

#[test]
fn prediction_never_spawns_a_bullet() {
    let mut world = world(1);

    let (frame, _) = world.advance_local_input(InputIntent {
        shoot: true,
        ..InputIntent::default()
    });

    assert!(frame.shoot, "the server-bound frame keeps the shoot intent");
    assert!(
        world.snapshot().bullets.is_empty(),
        "the prediction frame clears shoot; bullets stay server-authoritative"
    );
}

#[test]
fn own_player_died_respawns_clears_bullets_and_the_input_ring() {
    let mut world = world(1);
    world.stage_local(Vec2::new(100.0, 100.0));

    // Eight predicted move-right ticks: seq 0..7 in the unacked ring.
    for _ in 0..8 {
        let _ = world.advance_local_input(InputIntent {
            move_right: true,
            ..InputIntent::default()
        });
    }
    handle_packet(
        &mut world,
        GamePacket::BulletSpawn {
            bullet_id: 42,
            x: 150.0,
            y: 200.0,
            dir: 1.0,
            owner_id: 1,
            seq: 8,
        },
    );
    assert_eq!(world.snapshot().bullets.len(), 1);

    handle_packet(&mut world, GamePacket::PlayerDied { id: 1 });

    let snapshot = world.snapshot();
    assert_eq!(snapshot.players.len(), 1);
    assert_eq!(snapshot.players[0].id, 1);
    assert_eq!(snapshot.players[0].pos, Vec2::new(100.0, 100.0));
    assert_eq!(snapshot.players[0].room, (0, 0));
    assert!(
        snapshot.bullets.is_empty(),
        "a local respawn clears the authoritative bullets"
    );

    // If the ring were not cleared, seq 6 and 7 (newer than the ack of 5) would
    // replay move-right from the respawn position.
    handle_packet(
        &mut world,
        own_player_pos(5, (0, 0), Vec2::new(100.0, 100.0), 1.0),
    );
    let x = player_pos(&world).x;
    assert!(
        (x - 100.0).abs() < 0.001,
        "a local respawn clears the unacked input ring; got x={x}"
    );
}

// ---------------------------------------------------------------------------
// Box 5.3 — the legacy client prediction module is gone
// ---------------------------------------------------------------------------

fn client_manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn workspace_root() -> PathBuf {
    client_manifest_dir()
        .parent()
        .expect("client lives directly below the workspace root")
        .to_path_buf()
}

fn rust_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

/// Drop whole-line `//` comments so historical notes do not trip the guard.
fn code_lines(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn prediction_module_is_deleted() {
    let client = client_manifest_dir();
    let prediction = client.join("src/network/prediction.rs");
    assert!(
        !prediction.exists(),
        "Box 5.3 deletes the legacy client prediction module: {}",
        prediction.display()
    );

    let mod_rs = std::fs::read_to_string(client.join("src/network/mod.rs"))
        .expect("client/src/network/mod.rs must exist");
    assert!(
        !mod_rs.contains("pub mod prediction"),
        "client/src/network/mod.rs must no longer declare the deleted module"
    );
}

#[test]
fn no_source_tree_references_the_deleted_predictor() {
    let root = workspace_root();
    let mut files = Vec::new();
    for tree in [
        "client/src",
        "client/tests",
        "e2e/src",
        "e2e/tests",
        "simulation/tests",
    ] {
        rust_files(&root.join(tree), &mut files);
    }

    let mut offenders = Vec::new();
    for path in files {
        // The gate is about the legacy predictor path, not this test file's own
        // assertion strings, and not the `simulation::prediction` replacement.
        if path.file_name().and_then(|name| name.to_str()) == Some("local_world.rs") {
            continue;
        }
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        let code = code_lines(&source);
        let legacy_pred = ["network", "::", "prediction"].concat();
        if code.contains(&legacy_pred) {
            offenders.push(path.display().to_string());
        }
    }

    assert!(
        offenders.is_empty(),
        "every prediction import must go through `simulation::prediction`; offenders: {offenders:?}"
    );
}
