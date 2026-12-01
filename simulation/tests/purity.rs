//! Box 1.3 — purity and zero-runtime-dependency gate for `simulation`.
//!
//! The CI `purity` job runs this target (`cargo test -p metroidvania-simulation
//! --test purity --locked`) and the plan's local `rg` checks are transcribed
//! here as Rust assertions so a developer sees the same failure without CI.
//!
//! Every path is derived from `CARGO_MANIFEST_DIR` (B6): Cargo runs tests with
//! the crate directory as cwd, but this test must not depend on that.
//!
//! RED until the module for the current task exists: `simulation_sources_exist`
//! fails first on the first missing file, and the denylist tests fail for every
//! missing file they cannot read. Task 2 appends `input`/`output`/`snapshot`/
//! `render` to the audited tree (Boxes 2.2–2.6) and Task 3 appends `world`/
//! `prediction` (Boxes 3.3/3.6/3.7), so the `BTreeMap`-only rule (AC-7) covers
//! the deterministic core too.

use std::path::PathBuf;
use std::process::Command;

/// The `simulation` source tree audited by the purity job. Task 1 lists the
/// copied modules; Task 2 adds the value-type/port modules; Task 3 adds the
/// deterministic core (`world`) and the pure prediction module.
const SIMULATION_SOURCES: &[&str] = &[
    "src/lib.rs",
    "src/config.rs",
    "src/types.rs",
    "src/rect.rs",
    "src/level.rs",
    "src/maps.rs",
    "src/room_graph.rs",
    "src/fixed_timestep.rs",
    "src/state_machine.rs",
    "src/traits.rs",
    "src/entities/mod.rs",
    "src/entities/player.rs",
    "src/entities/bullet.rs",
    "src/entities/nemesis.rs",
    // Task 2 (Boxes 2.2–2.6).
    "src/input.rs",
    "src/output.rs",
    "src/snapshot.rs",
    "src/render.rs",
    // Task 3 (Boxes 3.3, 3.6, 3.7).
    "src/world.rs",
    "src/prediction.rs",
];

/// Crates the `purity` job must reject in the *normal* dependency tree
/// (Box 1.3 (a)). ADR-0005 keeps `postcard` out of `simulation` entirely; the
/// `-e normal` edge filter (M6) is retained so a future dev-only test crate
/// cannot smuggle a runtime dependency past the audit.
const DENIED_CRATES: &[&str] = &[
    "macroquad",
    "laminar",
    "postcard",
    "rand",
    "tokio",
    "crossbeam",
    "serde_json",
    "log",
    "tracing",
];

/// APIs Box 1.3 (b)–(e) forbid in `simulation/src`. Comment lines are stripped
/// before matching, so a comment may still name an adapter's `std::time`.
const DENIED_APIS: &[&str] = &[
    // (b) interior iteration order is not deterministic across builds.
    "HashMap",
    "HashSet",
    // (c) clocks, threads, sockets, files, environment.
    "std::time",
    "SystemTime",
    "Instant",
    "std::thread",
    "std::net",
    "std::fs",
    "std::env",
    // (d) transcendentals and glam vector ops whose implementations/order are
    // not part of the determinism contract.
    "sin(",
    "cos(",
    "tan(",
    "asin(",
    "acos(",
    "atan(",
    "atan2(",
    "exp(",
    "ln(",
    "log(",
    "powf",
    "powi",
    "mul_add",
    "hypot",
    "to_radians",
    "to_degrees",
    "sqrt(",
    ".normalize",
    ".length",
    ".distance",
    ".dot",
    ".angle_between",
    ".rotate",
    // (e) I/O and logging; `format!` is checked separately (test-only is fine).
    "println!",
    "eprintln!",
    "dbg!",
    "log::",
    "tracing",
];

fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn workspace_root() -> PathBuf {
    crate_root()
        .parent()
        .expect("simulation lives directly below the workspace root")
        .to_path_buf()
}

/// Read a crate-relative file, panicking with the absolute path found.
fn read_crate_file(relative: &str) -> String {
    let path = crate_root().join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// Drop whole-line `//` comments (including `///` and `//!`) before matching.
fn strip_comments(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The key names of a simple TOML table (`[table]` … next `[`), ignoring
/// comments and blank lines. The manifest in "Public API" has plain keys only.
fn table_keys(manifest: &str, table: &str) -> Vec<String> {
    let header = format!("[{table}]");
    let mut keys = Vec::new();
    let mut inside = false;

    for line in manifest.lines() {
        let trimmed = line.trim();
        if trimmed == header {
            inside = true;
            continue;
        }
        if inside {
            if trimmed.starts_with('[') {
                break;
            }
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some((key, _)) = trimmed.split_once('=') {
                keys.push(key.trim().trim_matches('"').to_string());
            }
        }
    }

    keys
}

// ---------------------------------------------------------------------------
// Box 1.2 prerequisite: the modules exist.
// ---------------------------------------------------------------------------

#[test]
fn simulation_sources_exist() {
    for relative in SIMULATION_SOURCES {
        let path = crate_root().join(relative);
        assert!(
            path.is_file(),
            "the task must create {} (looked at {})",
            relative,
            path.display()
        );
    }
}

// ---------------------------------------------------------------------------
// Box 1.3 (a): allowed dependencies, no denied crate in the normal tree.
// ---------------------------------------------------------------------------

#[test]
fn manifest_normal_dependencies_are_exactly_the_allowlist() {
    let manifest = read_crate_file("Cargo.toml");

    let mut dependencies = table_keys(&manifest, "dependencies");
    dependencies.sort();

    assert_eq!(
        dependencies,
        vec!["glam", "protocol", "serde", "thiserror"],
        "simulation may depend only on protocol, glam, serde and thiserror"
    );

    let dev_dependencies = table_keys(&manifest, "dev-dependencies");
    assert!(
        dev_dependencies.is_empty(),
        "simulation must have no dev-dependencies (serialization is an adapter concern; postcard tests live in headless/protocol)"
    );
}

#[test]
fn cargo_tree_normal_edges_have_no_denied_crate() {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .current_dir(workspace_root())
        .args([
            "tree",
            "-p",
            "metroidvania-simulation",
            "--locked",
            "-e",
            "normal",
            "--prefix",
            "none",
        ])
        .output()
        .expect("cargo tree must run");

    assert!(
        output.status.success(),
        "cargo tree failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let tree = String::from_utf8_lossy(&output.stdout);
    for line in tree.lines() {
        let name = line.split_whitespace().next().unwrap_or_default();
        assert!(
            !DENIED_CRATES.contains(&name),
            "denied crate `{name}` appears in the simulation normal dependency tree (M6: keep `-e normal`):\n{tree}"
        );
    }
}

// ---------------------------------------------------------------------------
// Box 1.3 (b)–(d): denied APIs in `simulation/src`.
// ---------------------------------------------------------------------------

#[test]
fn sources_have_no_denied_apis() {
    for relative in SIMULATION_SOURCES {
        let source = strip_comments(&read_crate_file(relative));

        for needle in DENIED_APIS {
            assert!(
                !source.contains(needle),
                "{relative} contains the denied API `{needle}` (Box 1.3)"
            );
        }
    }
}

/// Box 1.3 (e): `format!` is allowed only inside `#[cfg(test)]` modules. The
/// copied files keep their tests at the end, so everything before the first
/// `#[cfg(test)]` is production code.
#[test]
fn format_is_test_only() {
    for relative in SIMULATION_SOURCES {
        let source = read_crate_file(relative);
        let production = source
            .split("#[cfg(test)]")
            .next()
            .unwrap_or(source.as_str());
        let production = strip_comments(production);

        assert!(
            !production.contains("format!"),
            "{relative} uses `format!` outside #[cfg(test)] (Box 1.3)"
        );
    }
}
