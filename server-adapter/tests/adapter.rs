//! Box 6.4 — `ServerAdapter::tick_once` and the packet mapping (AC-34, AC-37).
//!
//! RED signal: `server_adapter::ServerAdapter` and its staging hooks
//! (`world`/`world_mut`/`last_output`/`disconnect`) do not exist yet, so this
//! target does not compile. That is the repository convention for a missing
//! public API (`simulation/tests/ports.rs` says the same).
//!
//! Pinned surface, straight from the plan ("Public API" → `Adapters`):
//!
//! ```text
//! ServerAdapter::new(config: Config, transport: Box<dyn NetworkTransport>,
//!                    clock: Box<dyn TimeSource>) -> Self
//! ServerAdapter::tick_once(&mut self) -> Result<(), TransportError>
//! ServerAdapter::world(&self) -> &World
//! ServerAdapter::world_mut(&mut self) -> &mut World
//! ServerAdapter::last_output(&self) -> &SimulationOutput
//! ServerAdapter::disconnect(&mut self, peer: PeerId)
//! ```
//!
//! Emission order (M7/R4-m11) is load-bearing and is asserted literally:
//! `PlayerDied` (broadcast) → `RoomChangeResponse` (requester only, one `send`
//! each) → `PlayerPos` (broadcast, one per player, ascending id) →
//! `BulletSpawn` (broadcast).
//!
//! `Leave` is bidirectional (F-M4): both an inbound `Leave` and a peer that
//! disappears from `peers()` remove the player and send exactly one
//! `Leave { id }` to the *remaining* peers (per-peer `send`, never a
//! broadcast); the two paths together still send once.

mod common;

use common::{
    FixedClock, Op, clear_ops, close_transport, join_peers, new_adapter, ops, player, push_inbound,
    set_peers, stage,
};
use glam::Vec2;
use protocol::{Direction, GamePacket};
use simulation::{PeerId, PlayerHit, TransportError};

/// The `PlayerPos` fields this test suite inspects, grouped so the assertions
/// read like the packet rather than a nine-tuple.
struct PosPacket {
    id: u8,
    x: f32,
    y: f32,
    dir: f32,
    room: (u8, u8),
    last_seq: u16,
    server_tick: u64,
    server_time_ms: u64,
}

/// Decode every `PlayerPos` out of a recorded batch.
fn positions(batch: &[Op]) -> Vec<PosPacket> {
    let mut found = Vec::new();
    for op in batch {
        if let GamePacket::PlayerPos {
            id,
            x,
            y,
            dir,
            level_x,
            level_y,
            last_seq,
            server_tick,
            server_time_ms,
        } = op.decode()
        {
            found.push(PosPacket {
                id,
                x,
                y,
                dir,
                room: (level_x, level_y),
                last_seq,
                server_tick,
                server_time_ms,
            });
        }
    }
    found
}

/// The `(peer, packet)` pairs of every `Leave` in a recorded batch.
fn leaves(batch: &[Op]) -> Vec<(Option<PeerId>, u8)> {
    batch
        .iter()
        .filter_map(|op| match op.decode() {
            GamePacket::Leave { id } => Some((op.peer(), id)),
            _ => None,
        })
        .collect()
}

#[test]
fn tick_once_join_spawn_leave_remove() {
    let (mut adapter, mock) = new_adapter(Box::new(FixedClock(0)));
    set_peers(&mock, &[10, 20]);

    // --- Join: the first request spawns a player and answers that peer only.
    push_inbound(&mock, 10, GamePacket::JoinRequest);
    adapter.tick_once().expect("join tick");

    let mut first_ids = Vec::new();
    for op in ops(&mock) {
        if let GamePacket::JoinResponse { assigned_id } = op.decode() {
            assert_eq!(
                op.peer(),
                Some(10),
                "JoinResponse must be addressed to the requesting peer"
            );
            first_ids.push(assigned_id);
        }
    }
    assert_eq!(first_ids.len(), 1, "one JoinRequest, one JoinResponse");
    let first = first_ids[0];
    let snapshot = adapter.world().snapshot();
    assert_eq!(
        snapshot.players.len(),
        1,
        "the join spawns exactly one player"
    );
    assert_eq!(snapshot.players[0].id, first);

    // --- Second join: distinct id, two players in the authoritative world.
    push_inbound(&mock, 20, GamePacket::JoinRequest);
    adapter.tick_once().expect("second join tick");

    let mut ids = vec![first];
    for op in ops(&mock) {
        if let GamePacket::JoinResponse { assigned_id } = op.decode() {
            assert_eq!(op.peer(), Some(20), "the second response goes to peer 20");
            ids.push(assigned_id);
        }
    }
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1], "two peers must get two distinct ids");
    assert_eq!(adapter.world().snapshot().players.len(), 2);

    // --- Leave: the player is removed and the remaining peer is told once.
    push_inbound(&mock, 10, GamePacket::Leave { id: ids[0] });
    adapter.tick_once().expect("leave tick");

    let recorded = ops(&mock);
    assert_eq!(
        leaves(&recorded),
        vec![(Some(20), ids[0])],
        "an inbound Leave removes the player and sends Leave to the remaining peer only"
    );

    let snapshot = adapter.world().snapshot();
    assert_eq!(snapshot.players.len(), 1);
    assert_eq!(snapshot.players[0].id, ids[1]);

    // --- A Leave that disagrees with the peer's recorded id is ignored: the
    // same defense `PlayerInput` already applies to the packet id.
    push_inbound(&mock, 20, GamePacket::Leave { id: ids[0] });
    adapter.tick_once().expect("mismatched leave tick");
    assert!(
        leaves(&ops(&mock)).is_empty(),
        "a Leave naming another player's id must be ignored"
    );
    assert_eq!(
        adapter.world().snapshot().players.len(),
        1,
        "a mismatched Leave must not remove a player"
    );
}

#[test]
fn tick_once_broadcasts_player_pos_from_snapshot() {
    let (mut adapter, mock) = new_adapter(Box::new(FixedClock(7_000)));
    let ids = join_peers(&mut adapter, &mock, &[10, 20]);
    stage(&mut adapter, ids[0], (0, 0), (120.0, 200.0), -1.0, true);
    stage(&mut adapter, ids[1], (1, 0), (300.0, 150.0), 1.0, false);

    // Latch a seq so the broadcast's `last_seq` is observable (Box 6.3).
    push_inbound(
        &mock,
        10,
        GamePacket::PlayerInput {
            id: ids[0],
            move_left: false,
            move_right: false,
            jump: false,
            shoot: false,
            seq: 7,
        },
    );

    adapter.tick_once().expect("tick");

    let tick = adapter.world().tick();
    let snapshot = adapter.world().snapshot();
    let recorded = ops(&mock);
    let broadcasted = positions(&recorded);

    assert_eq!(
        broadcasted.len(),
        snapshot.players.len(),
        "one PlayerPos per spawned player (positions are not in SimulationOutput)"
    );

    for (index, expected) in snapshot.players.iter().enumerate() {
        let got = &broadcasted[index];
        assert_eq!(
            got.id, expected.id,
            "PlayerPos is emitted in ascending id order"
        );
        assert_eq!(got.x, expected.pos.x);
        assert_eq!(got.y, expected.pos.y);
        assert_eq!(got.dir, expected.dir);
        assert_eq!(got.room, expected.room);
        assert_eq!(got.last_seq, expected.last_input_seq);
        assert_eq!(got.server_tick, tick, "server_tick is World::tick()");
        assert_eq!(
            got.server_time_ms, 7_000,
            "server_time_ms comes from the injected clock"
        );
    }

    for op in &recorded {
        if matches!(op.decode(), GamePacket::PlayerPos { .. }) {
            assert!(
                matches!(op, Op::Broadcast(_)),
                "PlayerPos is a broadcast, never a per-peer send"
            );
        }
    }

    assert_eq!(
        player(&adapter, ids[0]).last_input_seq,
        7,
        "the latched max seq reaches the snapshot"
    );
}

#[test]
fn tick_once_maps_bullet_spawn_and_player_died() {
    let (mut adapter, mock) = new_adapter(Box::new(FixedClock(0)));
    let ids = join_peers(&mut adapter, &mock, &[10, 20]);
    let (shooter, victim) = (ids[0], ids[1]);
    stage(&mut adapter, shooter, (0, 0), (100.0, 200.0), 1.0, true);
    stage(&mut adapter, victim, (0, 0), (400.0, 200.0), 1.0, true);

    push_inbound(
        &mock,
        10,
        GamePacket::PlayerInput {
            id: shooter,
            move_left: false,
            move_right: false,
            jump: false,
            shoot: true,
            seq: 3,
        },
    );
    adapter.tick_once().expect("shoot tick");

    assert_eq!(
        adapter.last_output().player_hits,
        vec![PlayerHit {
            shooter_id: shooter,
            victim_id: victim,
        }],
        "the hit is observed through last_output, not re-derived from the wire"
    );
    let spawn = adapter.last_output().bullet_spawns[0];

    let mut deaths = 0;
    let mut bullet_spawns = 0;
    for op in ops(&mock) {
        match op.decode() {
            GamePacket::PlayerDied { id } => {
                assert!(
                    matches!(op, Op::Broadcast(_)),
                    "PlayerDied is broadcast to every peer"
                );
                assert_eq!(id, victim);
                deaths += 1;
            }
            GamePacket::BulletSpawn {
                bullet_id,
                x,
                y,
                dir,
                owner_id,
                seq,
            } => {
                assert!(
                    matches!(op, Op::Broadcast(_)),
                    "BulletSpawn is broadcast to every peer (including the shooter)"
                );
                assert_eq!(bullet_id, spawn.bullet_id);
                assert_eq!(owner_id, shooter);
                assert_eq!(seq, 3, "the shot carries the firing input's seq");
                assert_eq!(dir, 1.0);
                assert!(
                    (x - 400.0).abs() < 0.01,
                    "a hit spawns the bullet at the victim's edge, got {x}"
                );
                assert!(
                    (y - 219.0).abs() < 1.0,
                    "the bullet spawns at the shooter's centre, got {y}"
                );
                bullet_spawns += 1;
            }
            _ => {}
        }
    }
    assert_eq!(deaths, 1, "exactly one PlayerDied for one kill");
    assert_eq!(bullet_spawns, 1, "exactly one BulletSpawn for one shot");

    // `step` respawns the victim before the packets are built (phase 6).
    let victim_state = player(&adapter, victim);
    assert_eq!(victim_state.pos, Vec2::new(100.0, 100.0));
    assert_eq!(victim_state.vel, Vec2::ZERO);
    assert_eq!(victim_state.room, (0, 0));
}

#[test]
fn tick_once_room_change_response_only_to_requester() {
    let (mut adapter, mock) = new_adapter(Box::new(FixedClock(0)));
    let ids = join_peers(&mut adapter, &mock, &[10, 20]);
    stage(&mut adapter, ids[0], (0, 0), (766.0, 320.0), 1.0, true);
    stage(&mut adapter, ids[1], (0, 0), (100.0, 100.0), 1.0, false);

    push_inbound(
        &mock,
        10,
        GamePacket::RequestRoomChange {
            id: ids[0],
            direction: Direction::East,
        },
    );
    adapter.tick_once().expect("room change tick");

    let responses: Vec<(Option<PeerId>, bool, u8, u8, f32, f32)> = ops(&mock)
        .iter()
        .filter_map(|op| match op.decode() {
            GamePacket::RoomChangeResponse {
                accepted,
                level_x,
                level_y,
                x,
                y,
            } => Some((op.peer(), accepted, level_x, level_y, x, y)),
            _ => None,
        })
        .collect();

    assert_eq!(
        responses,
        vec![(Some(10), true, 1, 0, 10.0, 321.0)],
        "one response, to the requesting peer only, resolved by step phase 4"
    );

    let moved = player(&adapter, ids[0]);
    assert_eq!(moved.room, (1, 0));
    assert_eq!(moved.pos, Vec2::new(10.0, 321.0));

    // No request this tick, no response (and never a broadcast).
    adapter.tick_once().expect("quiet tick");
    assert!(
        ops(&mock)
            .iter()
            .all(|op| !matches!(op.decode(), GamePacket::RoomChangeResponse { .. })),
        "a tick without a request emits no RoomChangeResponse"
    );

    // A rejection is answered to the requester too, with the unchanged state.
    stage(&mut adapter, ids[1], (0, 0), (100.0, 200.0), 1.0, true);
    push_inbound(
        &mock,
        20,
        GamePacket::RequestRoomChange {
            id: ids[1],
            direction: Direction::North,
        },
    );
    adapter.tick_once().expect("rejected room change tick");

    let rejected: Vec<(Option<PeerId>, bool, u8, u8, f32, f32)> = ops(&mock)
        .iter()
        .filter_map(|op| match op.decode() {
            GamePacket::RoomChangeResponse {
                accepted,
                level_x,
                level_y,
                x,
                y,
            } => Some((op.peer(), accepted, level_x, level_y, x, y)),
            _ => None,
        })
        .collect();

    assert_eq!(rejected.len(), 1, "one response for one request");
    let (peer, accepted, level_x, level_y, x, y) = rejected[0];
    assert_eq!(peer, Some(20));
    assert!(!accepted, "no door North of (0,0)");
    assert_eq!((level_x, level_y), (0, 0));
    assert!((x - 100.0).abs() < 0.01);
    assert!(
        (y - 200.0).abs() < 1.0,
        "the rejection reports the post-movement position, got {y}"
    );
    assert_eq!(player(&adapter, ids[1]).room, (0, 0));
}

#[test]
fn tick_once_broadcasts_leave_on_disconnect() {
    // --- Path 1: the client sends Leave.
    let (mut adapter, mock) = new_adapter(Box::new(FixedClock(0)));
    let ids = join_peers(&mut adapter, &mock, &[10, 20]);
    push_inbound(&mock, 10, GamePacket::Leave { id: ids[0] });
    adapter.tick_once().expect("leave tick");

    let recorded = ops(&mock);
    assert_eq!(
        leaves(&recorded),
        vec![(Some(20), ids[0])],
        "an inbound Leave sends exactly one Leave, to the remaining peer"
    );
    assert_eq!(adapter.world().snapshot().players.len(), 1);
    assert_eq!(adapter.world().snapshot().players[0].id, ids[1]);

    // --- Path 2: the peer disappears from peers() without a Leave packet.
    let (mut adapter, mock) = new_adapter(Box::new(FixedClock(0)));
    let ids = join_peers(&mut adapter, &mock, &[10, 20]);
    set_peers(&mock, &[20]);
    adapter.tick_once().expect("disappearance tick");

    assert_eq!(
        leaves(&ops(&mock)),
        vec![(Some(20), ids[0])],
        "a vanished peer is dropped through the same path and announced once"
    );
    assert_eq!(adapter.world().snapshot().players.len(), 1);
    assert_eq!(adapter.world().snapshot().players[0].id, ids[1]);

    // The next tick sees no further difference: no second Leave.
    adapter.tick_once().expect("after disappearance tick");
    assert!(
        leaves(&ops(&mock)).is_empty(),
        "the disappearance path must not repeat the Leave on later ticks"
    );
}

#[test]
fn tick_once_disconnect_is_idempotent() {
    let (mut adapter, mock) = new_adapter(Box::new(FixedClock(0)));
    let ids = join_peers(&mut adapter, &mock, &[10, 20]);

    // The peer sends Leave *and* is already gone from `peers()` in the same
    // tick. Both branches must collapse into one announcement.
    set_peers(&mock, &[20]);
    push_inbound(&mock, 10, GamePacket::Leave { id: ids[0] });
    adapter.tick_once().expect("leave-and-vanish tick");
    assert_eq!(
        leaves(&ops(&mock)),
        vec![(Some(20), ids[0])],
        "Leave plus disappearance in one tick broadcasts once, not twice"
    );
    assert_eq!(adapter.world().snapshot().players.len(), 1);

    // The public single-peer drop path is idempotent too: the peer is already
    // dropped, so nothing is announced again.
    adapter.disconnect(10);
    adapter.disconnect(10);
    assert!(
        leaves(&ops(&mock)).is_empty(),
        "disconnect on an already-dropped peer is a no-op"
    );

    // An unknown peer is a no-op as well (never panics).
    adapter.disconnect(9_999);
    assert!(leaves(&ops(&mock)).is_empty());
}

#[test]
fn packet_emission_order() {
    let (mut adapter, mock) = new_adapter(Box::new(FixedClock(0)));
    let ids = join_peers(&mut adapter, &mock, &[10, 20, 30]);
    let (shooter, victim, requester) = (ids[0], ids[1], ids[2]);
    stage(&mut adapter, shooter, (0, 0), (100.0, 200.0), 1.0, true);
    stage(&mut adapter, victim, (0, 0), (400.0, 200.0), 1.0, true);
    stage(&mut adapter, requester, (0, 0), (766.0, 320.0), 1.0, true);

    push_inbound(
        &mock,
        10,
        GamePacket::PlayerInput {
            id: shooter,
            move_left: false,
            move_right: false,
            jump: false,
            shoot: true,
            seq: 3,
        },
    );
    push_inbound(
        &mock,
        30,
        GamePacket::RequestRoomChange {
            id: requester,
            direction: Direction::East,
        },
    );
    adapter.tick_once().expect("ordered tick");

    let recorded = ops(&mock);
    assert_eq!(
        recorded.len(),
        6,
        "1 PlayerDied + 1 RoomChangeResponse + 3 PlayerPos + 1 BulletSpawn"
    );

    assert!(
        matches!(
            recorded[0].decode(),
            GamePacket::PlayerDied { id } if id == victim
        ),
        "death is the first post-tick event"
    );
    assert!(
        matches!(&recorded[0], Op::Broadcast(_)),
        "PlayerDied is broadcast"
    );

    assert_eq!(
        recorded[1].peer(),
        Some(30),
        "the room answer is per-requester"
    );
    assert!(
        matches!(
            recorded[1].decode(),
            GamePacket::RoomChangeResponse {
                accepted: true,
                level_x: 1,
                level_y: 0,
                ..
            }
        ),
        "RoomChangeResponse follows PlayerDied and precedes PlayerPos"
    );

    // `PlayerPos` is emitted per player in ascending id order, which is the
    // snapshot order; the join order need not be the id order.
    let mut ordered = [shooter, victim, requester];
    ordered.sort_unstable();
    for (offset, expected_id) in ordered.iter().enumerate() {
        let index = 2 + offset;
        assert!(
            matches!(
                recorded[index].decode(),
                GamePacket::PlayerPos { id, .. } if id == *expected_id
            ),
            "PlayerPos #{} must be player {expected_id} (ascending id)",
            offset
        );
        assert!(matches!(&recorded[index], Op::Broadcast(_)));
    }

    assert!(
        matches!(
            recorded[5].decode(),
            GamePacket::BulletSpawn { owner_id, .. } if owner_id == shooter
        ),
        "BulletSpawn is last, after the victim cleared its bullets on PlayerDied"
    );
    assert!(matches!(&recorded[5], Op::Broadcast(_)));
}

#[test]
fn tick_once_never_sleeps() {
    let (mut adapter, mock) = new_adapter(Box::new(FixedClock(1_234)));
    assert_eq!(adapter.world().tick(), 0);

    adapter.tick_once().expect("first tick");
    adapter.tick_once().expect("second tick");

    assert_eq!(
        adapter.world().tick(),
        2,
        "two tick_once calls advance the world by exactly two ticks"
    );
    assert!(
        ops(&mock).is_empty(),
        "no players, so no packets: the adapter is not pacing itself"
    );

    // 600 more ticks. If `tick_once` slept one 60 Hz frame per call, this would
    // take ~10 s; the bound is generous for a loaded CI box.
    let started = std::time::Instant::now();
    for _ in 0..600 {
        adapter.tick_once().expect("free-running tick");
    }
    let elapsed = started.elapsed();

    assert_eq!(adapter.world().tick(), 602);
    assert!(
        elapsed < std::time::Duration::from_secs(4),
        "tick_once must never sleep (600 ticks took {elapsed:?})"
    );
}

#[test]
fn tick_once_propagates_transport_closed() {
    let (mut adapter, mock) = new_adapter(Box::new(FixedClock(0)));
    set_peers(&mock, &[10]);
    push_inbound(&mock, 10, GamePacket::JoinRequest);
    close_transport(&mock);

    let error = adapter
        .tick_once()
        .expect_err("a closed transport is an error");
    assert!(
        matches!(error, TransportError::Closed),
        "the adapter returns the transport error verbatim, got {error:?}"
    );
}

#[test]
fn tick_once_ignores_server_only_packets() {
    let (mut adapter, mock) = new_adapter(Box::new(FixedClock(0)));
    let ids = join_peers(&mut adapter, &mock, &[10]);
    clear_ops(&mock);

    // Server→client packets must never mutate state or be echoed back.
    push_inbound(
        &mock,
        10,
        GamePacket::PlayerPos {
            id: ids[0],
            x: 9_999.0,
            y: 9_999.0,
            dir: -1.0,
            level_x: 9,
            level_y: 9,
            last_seq: 999,
            server_tick: 999,
            server_time_ms: 999,
        },
    );
    push_inbound(&mock, 10, GamePacket::PlayerDied { id: ids[0] });
    push_inbound(
        &mock,
        10,
        GamePacket::RoomChangeResponse {
            accepted: true,
            level_x: 9,
            level_y: 9,
            x: 9_999.0,
            y: 9_999.0,
        },
    );
    adapter.tick_once().expect("ignored packets tick");

    let staged = player(&adapter, ids[0]);
    assert!(
        staged.pos.x < 9_000.0,
        "an inbound PlayerPos must not move the authoritative player"
    );
    assert_eq!(
        staged.room,
        (0, 0),
        "an inbound RoomChangeResponse is ignored"
    );
    assert_eq!(
        staged.last_input_seq, 0,
        "an inbound PlayerPos ack is ignored"
    );

    let recorded = ops(&mock);
    for op in &recorded {
        let packet = op.decode();
        assert!(
            !matches!(
                packet,
                GamePacket::PlayerDied { .. }
                    | GamePacket::Leave { .. }
                    | GamePacket::RoomChangeResponse { .. }
                    | GamePacket::BulletSpawn { .. }
            ),
            "server-only inbound packets must not be echoed"
        );
    }
}
