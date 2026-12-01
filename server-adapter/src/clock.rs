//! `StdTimeSource` — the production wall clock (Box 6.1).

use simulation::TimeSource;
use simulation::config::TICK_DT;

/// System wall clock for the server adapter.
///
/// Deliberately duplicated in `client-adapter`: neither adapter crate may
/// depend on the other, and a third crate for ~15 lines is worse than the
/// duplication. Keep the two copies byte-identical in behaviour.
///
/// `step` never reads this clock; its only consumer is
/// `PlayerPos::server_time_ms` (and `run`'s pacing, which lives outside the
/// deterministic core).
pub struct StdTimeSource;

impl TimeSource for StdTimeSource {
    /// Milliseconds since the UNIX epoch, clamped to `0` if the system clock is
    /// set before the epoch. A clock error must never panic the tick loop.
    fn now_ms(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as u64)
            .unwrap_or(0)
    }

    /// Production always advances by exactly one fixed simulation step.
    fn tick_dt(&self) -> f32 {
        TICK_DT
    }
}
