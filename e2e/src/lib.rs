// End-to-end testing framework for Rustvania.
//
// Re-export everything test files need from one place.
pub mod harness;
pub mod ports;
pub mod process;
pub mod transport;

pub use harness::{ClientHandle, SharedClock, TestClient, TestHarness, VirtualClock};
pub use ports::{ScriptedInput, advance_sticky};
pub use process::{ServerGuard, run_headless_client};
pub use transport::{SERVER_PEER, SharedLoopback};
