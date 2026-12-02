// Box 15 (AC7): Server catch-up under load.
//
// The adapter's `tick_once` advances `World::tick()` exactly once per call and
// drains a burst of queued inputs across a catch-up without dropping any.
//
// Box 6.5 (R5-A): the join is a real authoritative tick now, so the baseline is
// captured right after `connect_client`; every assertion is relative to it.

use e2e::harness::TestHarness;

#[test]
fn server_tick_counter_advances_once_per_update() {
    let mut h = TestHarness::new();
    let _p = h.connect_client();

    let base = h.server.world().tick();
    h.tick_n(10);

    // Each `tick()` runs exactly one `tick_once`, advancing the world tick by 1.
    assert_eq!(h.server.world().tick(), base + 10);
}

#[test]
fn server_catchup_processes_all_queued_inputs() {
    let mut h = TestHarness::new();
    let p = h.connect_client();

    let base = h.server.world().tick();

    // Queue 30 frames of "hold right" input, then run 30 ticks back-to-back to
    // simulate the server draining a backlog (catch-up). Every tick must consume
    // one frame of input; none may be dropped.
    h.hold_right(p, 30);
    h.tick_n(30);

    assert_eq!(h.server.world().tick(), base + 30);

    // The player advanced: the queued inputs were applied, not lost.
    let (x, _) = h.server_player_pos(p);
    assert!(
        x > 100.0,
        "server player should have advanced after catch-up, x={}",
        x
    );
}

#[test]
fn server_current_tick_is_monotonic_under_rapid_ticks() {
    let mut h = TestHarness::new();
    let _p = h.connect_client();

    let mut last = h.server.world().tick();
    for _ in 0..100 {
        h.tick();
        let now = h.server.world().tick();
        assert_eq!(
            now,
            last + 1,
            "the world tick must advance by exactly 1 per tick_once"
        );
        last = now;
    }
}
