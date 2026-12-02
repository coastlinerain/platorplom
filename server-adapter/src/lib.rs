#![forbid(unsafe_code)]
//! Server-side adapter (Phase 4, Task 6).
//!
//! The adapter owns the authoritative [`simulation::World`] and drives it
//! through the four ports defined in `simulation`:
//!
//! * [`clock`] — [`StdTimeSource`] (Box 6.1);
//! * [`transport`] — [`LaminarTransport`] (Box 6.2);
//! * [`accumulator`] — [`InputAccumulator`] (Box 6.3);
//! * [`adapter`] — [`ServerAdapter`] / `tick_once` (Box 6.4).
//!
//! The public surface is re-exported at the crate root so callers use
//! `server_adapter::ServerAdapter` and friends.

pub mod accumulator;
pub mod adapter;
pub mod clock;
pub mod packet_log;
pub mod transport;

pub use accumulator::InputAccumulator;
pub use adapter::ServerAdapter;
pub use clock::StdTimeSource;
pub use packet_log::log_packet;
pub use transport::LaminarTransport;
