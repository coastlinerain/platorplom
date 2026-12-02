// Phase 2e — Regression Test (AC 27)
// Verifies the Phase 2d fix for duplicate JoinRequest still works.
//
// Box 6.5 (R5-A/R6-m4): `connect_client` now performs a **real** join against
// the adapter, so this regression keeps its original subject: exactly one C→S
// `JoinRequest` is observed for one `connect_client`, even though `spawn_player`
// is idempotent and a duplicate handshake would answer with the same id.

use e2e::harness::TestHarness;

/// AC 27 — No duplicate JoinRequest (the Phase 2d fix remains).
#[test]
fn test_no_duplicate_join_request() {
    let mut harness = TestHarness::new();

    let handle = harness.connect_client();

    // Advance a few ticks.
    harness.tick_n(5);

    // Box 6.5 (R6-M2): the adapter owns the world, so the count reads through
    // `world()` + `snapshot()`. One client, one player.
    assert_eq!(
        harness.server.world().snapshot().players.len(),
        1,
        "server should have exactly one player after one connect_client"
    );

    // R6-m4: prove exactly one C→S `JoinRequest` was observed. A duplicate
    // handshake would still pass the player count (spawn is idempotent), so the
    // counter is what keeps this test honest.
    assert_eq!(
        harness.join_requests(),
        1,
        "connect_client must send exactly one JoinRequest"
    );

    // Also verify the client only has one assigned id.
    assert!(
        harness.client_joined(handle),
        "client should have an assigned id"
    );
    let assigned = harness.client_player_id(handle);
    assert_eq!(
        harness.client(handle).world.snapshot().players[0].id,
        assigned
    );

    // R5-A: the id is the **server-assigned** one, not a harness-made value.
    // The only way the harness can know it is by reading the adapter's
    // `JoinResponse`, so the server snapshot must contain exactly this player.
    assert!(
        harness
            .server
            .world()
            .snapshot()
            .players
            .iter()
            .any(|player| player.id == assigned),
        "assigned id {assigned} must be a player the server actually spawned"
    );
}
