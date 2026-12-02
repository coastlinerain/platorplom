//! Rustvania server binary (Box 6.6).
//!
//! A thin shell around the adapter ports: [`ServerAdapter`] owns the
//! authoritative tick loop, [`LaminarTransport`] owns UDP and [`StdTimeSource`]
//! owns the wall clock. `main` returns an [`ExitCode`] so a bind failure exits
//! non-zero instead of panicking.

use std::process::ExitCode;

use server_adapter::{LaminarTransport, ServerAdapter, StdTimeSource};
use simulation::config::{Config, TICK_HZ};

/// The hardcoded listen address shared by the e2e harness and the headless
/// client's `--server` default.
const SERVER_ADDR: &str = "127.0.0.1:12345";

fn main() -> ExitCode {
    let transport = match LaminarTransport::bind(SERVER_ADDR) {
        Ok(transport) => transport,
        Err(error) => {
            eprintln!("failed to bind {SERVER_ADDR}: {error}");
            return ExitCode::FAILURE;
        }
    };

    println!("Rustvania server running on {SERVER_ADDR} ({TICK_HZ} Hz)");

    ServerAdapter::new(
        Config::default(),
        Box::new(transport),
        Box::new(StdTimeSource),
    )
    .run()
}
