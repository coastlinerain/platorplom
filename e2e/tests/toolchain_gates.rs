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

/// Parse workspace members using cargo metadata for robustness.
/// Returns (crate_name, manifest_dir) pairs for workspace members.
fn workspace_members() -> Vec<(String, String)> {
    let output = std::process::Command::new("cargo")
        .args(["metadata", "--format-version=1", "--no-deps"])
        .current_dir(workspace_root())
        .output()
        .expect("Failed to run cargo metadata");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let metadata: serde_json::Value =
        serde_json::from_str(&stdout).expect("cargo metadata output must be valid JSON");

    metadata["packages"]
        .as_array()
        .expect("metadata.packages must be an array")
        .iter()
        .filter_map(|pkg| {
            let name = pkg["name"].as_str()?;
            let manifest_path = pkg["manifest_path"].as_str()?;
            let manifest_path = Path::new(manifest_path);
            // Only include packages from the workspace root (exclude external deps)
            if manifest_path.starts_with(workspace_root()) {
                let dir = manifest_path.parent()?.to_string_lossy().to_string();
                Some((name.to_string(), dir))
            } else {
                None
            }
        })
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
        toolchain.contains("components = [\"rustfmt\", \"clippy\"]"),
        "rust-toolchain.toml must request components = [\"rustfmt\", \"clippy\"], got:\n{toolchain}"
    );
}

/// Box 0.1 / D1 — every workspace crate declares `rust-version = "1.85"`, so a
/// compiler older than the pinned toolchain is rejected at manifest level too.
#[test]
fn every_workspace_manifest_declares_rust_version_1_85() {
    let members = workspace_members();
    assert!(
        !members.is_empty(),
        "workspace Cargo.toml listed no members"
    );

    for (_name, dir) in members {
        let manifest_path = format!("{dir}/Cargo.toml");
        let manifest = read_repo_file(&manifest_path);
        let declares_1_85 = manifest.lines().any(|line| {
            let line = line.trim();
            line.starts_with("rust-version") && line.contains("\"1.85\"")
        });

        assert!(
            declares_1_85,
            "{dir}/Cargo.toml must declare `rust-version = \"1.85\"`, got:\n{manifest}"
        );
    }
}

/// Box 0.2 / AC-39 / B5 — the `quality` CI job runs on the pinned toolchain
/// with rustfmt + clippy and tests the lockfile exactly (`--locked`).
#[test]
fn quality_job_pins_toolchain_and_locked_tests() {
    let ci = read_repo_file(".github/workflows/ci.yml");

    // Find the quality job section
    let quality_section = ci
        .lines()
        .skip_while(|line| !line.trim().starts_with("quality:"))
        .take_while(|line| !line.trim().starts_with("  ") || line.starts_with("    "))
        .collect::<Vec<_>>()
        .join("\n");

    assert!(
        !quality_section.is_empty(),
        "ci.yml must keep the `quality` job, got:\n{ci}"
    );
    assert!(
        quality_section.contains("dtolnay/rust-toolchain@1.85.0"),
        "the quality job must use dtolnay/rust-toolchain@1.85.0, got:\n{quality_section}"
    );
    assert!(
        !quality_section.contains("dtolnay/rust-toolchain@stable"),
        "the quality job must not fall back to @stable, got:\n{quality_section}"
    );
    assert!(
        quality_section.contains("components: rustfmt, clippy"),
        "the toolchain step must keep components: rustfmt, clippy, got:\n{quality_section}"
    );
    assert!(
        quality_section.contains("cargo test --workspace --locked"),
        "the quality job must run `cargo test --workspace --locked`, got:\n{quality_section}"
    );
    assert!(
        quality_section.contains("cargo clippy"),
        "the quality job must run clippy, got:\n{quality_section}"
    );
}
