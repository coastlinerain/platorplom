//! Box 6.6 — deletion + thin-binary gates (Phase 4, Task 6).
//!
//! The plan's Box 6.6 acceptance is mostly negative space: the legacy shim, its
//! re-exports and its snapshot test target must be gone, the binary must be a
//! thin `ServerAdapter` shell, and the packet-log helper must have moved into
//! the adapter. These are repository invariants, so they are pinned here next to
//! the other workspace-level gates — the same style as `toolchain_gates.rs`.
//!
//! Every path is absolute, derived from `CARGO_MANIFEST_DIR` (plan "Fixture and
//! artifact paths", B6).
//!
//! These are the RED gates for the implementer: they fail until Box 6.6 lands.

use std::path::{Path, PathBuf};

/// The workspace root, one directory above this crate.
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("e2e lives directly below the workspace root")
        .to_path_buf()
}

fn repo_path(relative: &str) -> PathBuf {
    workspace_root().join(relative)
}

/// Read a repository file, panicking with its absolute path when missing.
fn read_repo_file(relative: &str) -> String {
    let path = repo_path(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// Every `.rs` file under `directory`, recursively.
fn rust_files_in(directory: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if !directory.is_dir() {
        return files;
    }
    let entries = std::fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", directory.display()));
    for entry in entries {
        let path = entry.expect("readable directory entry").path();
        if path.is_dir() {
            files.extend(rust_files_in(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
    files
}

/// All `server` sources joined, for token scans (comments included: the plan's
/// gate is `rg`, which sees comments too).
fn server_sources() -> Vec<(PathBuf, String)> {
    rust_files_in(&repo_path("server"))
        .into_iter()
        .map(|path| {
            let source = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
            (path, source)
        })
        .collect()
}

/// R5-E / R7-MB: the `ServerWorld` shim, its re-export module and the snapshot
/// test target are deleted by the same commit.
#[test]
fn server_shim_files_are_deleted() {
    for relative in [
        "server/src/world.rs",
        "server/src/lib.rs",
        "server/tests/world_snapshot.rs",
    ] {
        assert!(
            !repo_path(relative).exists(),
            "{relative} must be deleted in Box 6.6"
        );
    }
}

/// Box 6.6 permanent gate: no legacy shim token survives anywhere under
/// `server/` (the plan's `rg 'raycast|solid_between|GRAVEDAD|VELOCIDAD|
/// ServerWorld|PlayerHitInfo|world_snapshot' server` must be empty).
#[test]
fn server_sources_have_no_legacy_shim_tokens() {
    const FORBIDDEN: &[&str] = &[
        "raycast",
        "solid_between",
        "GRAVEDAD",
        "VELOCIDAD",
        "ServerWorld",
        "PlayerHitInfo",
        "world_snapshot",
    ];

    let mut violations = Vec::new();
    for (path, source) in server_sources() {
        for token in FORBIDDEN {
            if source.contains(token) {
                violations.push(format!("{}: {token}", path.display()));
            }
        }
    }

    assert!(
        violations.is_empty(),
        "legacy shim tokens must not survive under `server/`: {violations:#?}"
    );
}

/// Box 6.6: `main` is a thin shell that builds a `ServerAdapter` from the real
/// laminar transport + `StdTimeSource` and returns an `ExitCode` so a bind
/// failure exits non-zero instead of panicking.
#[test]
fn server_main_is_a_thin_adapter_binary() {
    let main = read_repo_file("server/src/main.rs");

    for required in [
        "ServerAdapter",
        "LaminarTransport",
        "StdTimeSource",
        "ExitCode",
    ] {
        assert!(
            main.contains(required),
            "server/src/main.rs must construct/return `{required}`, got:\n{main}"
        );
    }

    // The signature, not just any mention: `main` must report a process code.
    let signature = main
        .lines()
        .find(|line| line.contains("fn main"))
        .unwrap_or_default();
    assert!(
        signature.contains("ExitCode"),
        "server/src/main.rs must declare `fn main() -> ExitCode`, got: {signature}"
    );
    for forbidden in ["ServerWorld", "fn log_packet"] {
        assert!(
            !main.contains(forbidden),
            "server/src/main.rs must not keep `{forbidden}` (Box 6.6 moves/deletes it)"
        );
    }
}

/// Box 6.6: the packet-log helper (`RUSTVANIA_PACKET_LOG`, same JSONL fields)
/// moved into the adapter crate.
#[test]
fn packet_log_helper_moved_into_the_adapter() {
    let adapter_sources = rust_files_in(&repo_path("server-adapter/src"));
    assert!(!adapter_sources.is_empty(), "server-adapter/src must exist");

    let has_packet_log = adapter_sources.iter().any(|path| {
        std::fs::read_to_string(path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
            .contains("RUSTVANIA_PACKET_LOG")
    });

    assert!(
        has_packet_log,
        "the RUSTVANIA_PACKET_LOG helper must move into server-adapter/src"
    );
}

/// Box 6.6: the server crate is binary-only, so it declares no `[lib]` target
/// (its `src/lib.rs` is gone) and depends on the adapter for the loop.
#[test]
fn server_manifest_is_binary_only_and_uses_the_adapter() {
    let manifest = read_repo_file("server/Cargo.toml");

    assert!(
        !manifest.contains("[lib]"),
        "server/Cargo.toml must not declare a `[lib]` target after Box 6.6, got:\n{manifest}"
    );
    assert!(
        manifest.contains("metroidvania-server-adapter"),
        "server/Cargo.toml must depend on `metroidvania-server-adapter`, got:\n{manifest}"
    );
}

/// Box 6.6 / B4: `e2e` drops the `metroidvania-server` dependency in this
/// commit (the crate has no library target any more).
#[test]
fn e2e_no_longer_depends_on_the_server_crate() {
    let manifest = read_repo_file("e2e/Cargo.toml");

    assert!(
        !manifest.contains("metroidvania-server ="),
        "e2e/Cargo.toml must drop the `metroidvania-server` dependency, got:\n{manifest}"
    );
    assert!(
        manifest.contains("metroidvania-server-adapter"),
        "e2e must keep the `metroidvania-server-adapter` dependency (Box 6.5)"
    );
}
