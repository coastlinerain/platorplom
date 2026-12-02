//! Box 6.5 — harness/hub integration tests (M3, R5-A, R6-m4, F-M4).
//!
//! The scenario files keep their behavioral assertions; these tests pin the new
//! seam the harness itself adds: a real join through the boxed ports, the hub's
//! counters, and the two disconnect paths that must broadcast exactly one
//! `Leave { id }`.
//!
//! Box 6.5's production surface is already implemented (Boxes 6.1–6.4), so these
//! are green once the harness migration lands; the RED half of Task 6 lives in
//! `box6_6_gates.rs`.

use e2e::harness::TestHarness;
use protocol::GamePacket;

/// R5-A: `connect_client` performs a real handshake, so the client's id is the
/// one the adapter allocated and spawned, and exactly one `JoinRequest` crosses
/// the wire (R6-m4).
#[test]
fn connect_client_joins_through_the_adapter() {
    let mut h = TestHarness::new();
    let handle = h.connect_client();

    assert!(h.client_joined(handle));
    assert_eq!(h.join_requests(), 1, "one handshake per connect_client");

    let assigned = h.client_player_id(handle);
    let server_ids: Vec<u8> = h
        .server
        .world()
        .snapshot()
        .players
        .iter()
        .map(|player| player.id)
        .collect();
    assert_eq!(
        server_ids,
        vec![assigned],
        "the client id must be the server-spawned player id"
    );
    assert_eq!(
        h.client(handle).world.snapshot().players[0].id,
        assigned,
        "the local World adopts the assigned id"
    );

    // The join tick is a real authoritative tick: the world advanced.
    assert!(
        h.server.world().tick() >= 1,
        "the join handshake must run at least one tick_once"
    );
}

/// R5-A/F-M4: `disconnect_client` routes through `ServerAdapter::disconnect`, so
/// the authority (not the harness) broadcasts exactly one `Leave { id }` to the
/// remaining peer, and a later tick does not announce it again.
#[test]
fn disconnect_client_broadcasts_one_authoritative_leave() {
    let mut h = TestHarness::new();
    let p0 = h.connect_client();
    let p1 = h.connect_client();
    h.tick_n(1);

    let p1_peer = h.client_peer(p1);
    let p0_id = h.client_player_id(p0);

    // Drop any log from the setup ticks.
    let _ = h.hub.take_server_log();

    h.disconnect_client(p0);

    let log = h.hub.take_server_log();
    let leaves: Vec<&(u64, GamePacket)> = log
        .iter()
        .filter(|(peer, packet)| {
            *peer == p1_peer && matches!(packet, GamePacket::Leave { id } if *id == p0_id)
        })
        .collect();
    assert_eq!(
        leaves.len(),
        1,
        "exactly one Leave for the remaining peer, got {log:?}"
    );
    assert!(
        log.iter().all(|(peer, _)| *peer == p1_peer),
        "no delivery may be addressed to the dropped peer, got {log:?}"
    );

    assert_eq!(
        h.server.world().snapshot().players.len(),
        1,
        "the dropped player is removed from the authority"
    );

    // A later tick must not re-announce the same departure.
    h.tick_n(1);
    let later = h.hub.take_server_log();
    assert!(
        !later
            .iter()
            .any(|(_, packet)| matches!(packet, GamePacket::Leave { .. })),
        "the drop path is idempotent: no second Leave, got {later:?}"
    );
    assert!(
        !h.client(p1)
            .world
            .remote_players()
            .iter()
            .any(|view| view.id == p0_id),
        "the remaining client must drop the remote view on Leave"
    );
}

/// F-M4: a peer that vanishes from the hub without `adapter.disconnect` is
/// detected by the next `tick_once` (`peers()` diff) and takes the same drop
/// path: player removed, exactly one `Leave` broadcast, and only once.
#[test]
fn vanished_peer_is_dropped_by_the_next_tick() {
    let mut h = TestHarness::new();
    let p0 = h.connect_client();
    let p1 = h.connect_client();
    h.tick_n(1);

    let p0_peer = h.client_peer(p0);
    let p1_peer = h.client_peer(p1);
    let p0_id = h.client_player_id(p0);

    let _ = h.hub.take_server_log();

    // Simulate a socket timeout: the hub forgets the peer, nobody calls
    // `adapter.disconnect`.
    h.hub.disconnect(p0_peer);

    h.server.tick_once().expect("server tick");

    let log = h.hub.take_server_log();
    let leaves = log
        .iter()
        .filter(|(peer, packet)| {
            *peer == p1_peer && matches!(packet, GamePacket::Leave { id } if *id == p0_id)
        })
        .count();
    assert_eq!(leaves, 1, "one Leave for the vanished peer, got {log:?}");
    assert_eq!(
        h.server.world().snapshot().players.len(),
        1,
        "the vanished player is removed from the authority"
    );

    h.server.tick_once().expect("second server tick");
    assert!(
        !h.hub
            .take_server_log()
            .iter()
            .any(|(_, packet)| matches!(packet, GamePacket::Leave { .. })),
        "the disappearance diff must not re-announce the same peer"
    );
}

/// R5-A: the five counters live on the hub, so they survive the adapter owning
/// the drain. `room_change_requests`/`room_change_responses` are exercised by
/// `authoritative_room_membership.rs`; this pins the join and death counters the
/// wire can no longer be inspected for.
#[test]
fn hub_counters_track_both_directions() {
    let mut h = TestHarness::new();
    let _p0 = h.connect_client();
    let _p1 = h.connect_client();

    assert_eq!(h.join_requests(), 2, "two joins, two C→S JoinRequest");
    assert_eq!(
        h.client_death_reports, 0,
        "no client may report a death (server-authoritative)"
    );

    h.tick_n(3);
    assert_eq!(h.join_requests(), 2, "ticks never re-send JoinRequest");
    assert_eq!(h.client_death_reports, 0);
}
