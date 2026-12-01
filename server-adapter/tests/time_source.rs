//! Box 6.1 — `StdTimeSource` and AC-27 ("`TimeSource` is never read by
//! `step`; `tick_dt()` production returns `TICK_DT`").
//!
//! RED signal: `server_adapter::StdTimeSource` does not exist yet, so this
//! target does not compile.
//!
//! The plan also pins the anti-requirement: the same scripted game driven by a
//! fake clock and by the real clock must produce byte-for-byte the same
//! `WorldSnapshot`. The clock may only reach `PlayerPos::server_time_ms`; if it
//! ever leaks into `step`, the two snapshots diverge.

mod common;

use server_adapter::StdTimeSource;
use simulation::TimeSource;
use simulation::config::TICK_DT;

#[test]
fn fake_and_real_clock_identical_snapshot() {
    let (mut fake, fake_transport) = common::new_adapter(Box::new(common::FixedClock(0)));
    let (mut real, real_transport) = common::new_adapter(Box::new(StdTimeSource));

    common::drive_clock_parity_script(&mut fake, &fake_transport);
    common::drive_clock_parity_script(&mut real, &real_transport);

    assert!(
        fake.world().tick() > 0,
        "the script must actually have advanced the world"
    );
    assert_eq!(
        fake.world().snapshot(),
        real.world().snapshot(),
        "the clock must never reach simulation state (AC-27)"
    );
    assert_eq!(fake.last_output(), real.last_output());
}

#[test]
fn std_time_source_contract() {
    // `TimeSource` is `Send + Sync` so a boxed clock can cross into the tick
    // loop; the adapter only ever sees the trait object.
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<StdTimeSource>();
    assert_send_sync::<Box<dyn TimeSource>>();

    let clock: Box<dyn TimeSource> = Box::new(StdTimeSource);

    // `now_ms` is UNIX epoch milliseconds.
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock is after the epoch")
        .as_millis() as u64;
    let now = clock.now_ms();
    let after = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock is after the epoch")
        .as_millis() as u64;

    assert!(
        (before..=after).contains(&now),
        "now_ms ({now}) must be UNIX epoch millis between {before} and {after}"
    );

    // Production `tick_dt` is exactly `TICK_DT` (bits 0x3C88_8889).
    assert_eq!(clock.tick_dt(), TICK_DT);
    assert_eq!(clock.tick_dt().to_bits(), 0x3C88_8889);
}
