//! Task 0 (Phase 0) — repository invariants for Boxes 0.1 and 0.2.
//!
//! The plan verifies these by hand (`cargo metadata --format-version 1`, a CI
//! run). The orchestrator asked for a RED gate, so they are pinned here in the
//! workspace-level test crate, next to the other quality-gate checks.
//!
//! Every test reads through an absolute path derived from `CARGO_MANIFEST_DIR`,
//! never the current working directory (the plan's "Fixture and artifact
//! paths" rule, B6).

use std::path::{Path, PathBuf};

/// The workspace root, one directory above this crate.
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("e2e lives directly below the workspace root")
        .to_path_buf()
}

/// Read a repository file, panicking with its absolute path when missing.
fn read_repo_file(relative: &str) -> String {
    let path = workspace_root().join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// The `[workspace] members = [...]` list of the root manifest.
fn workspace_members(workspace_manifest: &str) -> Vec<String> {
    let line = workspace_manifest
        .lines()
        .find(|line| line.trim_start().starts_with("members"))
        .expect("workspace Cargo.toml must declare `members`");
    let (_, after_open) = line
        .split_once('[')
        .expect("workspace `members` must be an array");
    let (list, _) = after_open
        .split_once(']')
        .expect("workspace `members` array must close");

    list.split(',')
        .map(|entry| entry.trim().trim_matches('"'))
        .filter(|entry| !entry.is_empty())
        .map(str::to_string)
        .collect()
}

/// Box 0.1 / D1 — the repository pins the Rust 1.85.0 toolchain and the two
/// components the quality gate runs.
#[test]
fn rust_toolchain_pins_1_85_0() {
    let toolchain = read_repo_file("rust-toolchain.toml");

    assert!(
        toolchain.contains("channel = \"1.85.0\""),
        "rust-toolchain.toml must pin channel = \"1.85.0\", got:\n{toolchain}"
    );
    assert!(
        toolchain.contains("rustfmt"),
        "rust-toolchain.toml must request the rustfmt component, got:\n{toolchain}"
    );
    assert!(
        toolchain.contains("clippy"),
        "rust-toolchain.toml must request the clippy component, got:\n{toolchain}"
    );
}

/// Box 0.1 / D1 — every workspace crate declares `rust-version = "1.85"`, so a
/// compiler older than the pinned toolchain is rejected at manifest level too.
#[test]
fn every_workspace_manifest_declares_rust_version_1_85() {
    let members = workspace_members(&read_repo_file("Cargo.toml"));
    assert!(
        !members.is_empty(),
        "workspace Cargo.toml listed no members"
    );

    for member in members {
        let manifest_path = format!("{member}/Cargo.toml");
        let manifest = read_repo_file(&manifest_path);
        let declares_1_85 = manifest.lines().any(|line| {
            let line = line.trim();
            line.starts_with("rust-version") && line.contains("\"1.85\"")
        });

        assert!(
            declares_1_85,
            "{manifest_path} must declare `rust-version = \"1.85\"`, got:\n{manifest}"
        );
    }
}

/// Box 0.2 / AC-39 / B5 — the `quality` CI job runs on the pinned toolchain
/// with rustfmt + clippy and tests the lockfile exactly (`--locked`).
#[test]
fn quality_job_pins_toolchain_and_locked_tests() {
    let ci = read_repo_file(".github/workflows/ci.yml");

    assert!(
        ci.lines().any(|line| line.trim() == "quality:"),
        "ci.yml must keep the `quality` job, got:\n{ci}"
    );
    assert!(
        ci.contains("dtolnay/rust-toolchain@1.85.0"),
        "the quality job must use dtolnay/rust-toolchain@1.85.0, got:\n{ci}"
    );
    assert!(
        !ci.contains("dtolnay/rust-toolchain@stable"),
        "the quality job must not fall back to @stable, got:\n{ci}"
    );
    assert!(
        ci.contains("components: rustfmt, clippy"),
        "the toolchain step must keep rustfmt and clippy, got:\n{ci}"
    );
    assert!(
        ci.contains("cargo test --workspace --locked"),
        "the quality job must run `cargo test --workspace --locked`, got:\n{ci}"
    );
}
