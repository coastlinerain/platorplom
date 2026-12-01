#![forbid(unsafe_code)]
//! Server-side adapter (Phase 4, Task 6).
//!
//! Scaffold only: the RED integration tests in `tests/` target the surface
//! pinned by `docs/plans/370-architecture-refactor.md` ("Public API"). The
//! boxes fill these modules:
//!
//! * `clock` — `StdTimeSource` (Box 6.1);
//! * `transport` — `LaminarTransport` (Box 6.2);
//! * `accumulator` — `InputAccumulator` (Box 6.3);
//! * `adapter` — `ServerAdapter` / `tick_once` (Box 6.4).
//!
//! The tests import all four at the crate root (`server_adapter::ServerAdapter`,
//! ...), so `lib.rs` must re-export them once the boxes land:
//!
//! ```text
//! pub use accumulator::InputAccumulator;
//! pub use adapter::ServerAdapter;
//! pub use clock::StdTimeSource;
//! pub use transport::LaminarTransport;
//! ```

pub mod accumulator;
pub mod adapter;
pub mod clock;
pub mod transport;
