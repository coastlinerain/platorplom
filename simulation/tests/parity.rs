//! Box 1.2 / Box 1.4 — `simulation` mirrors `game` module-for-module.
//!
//! The plan's acceptance is "copied verbatim … same assertion count as
//! `cargo test -p game`". Rather than invoking cargo from inside a cargo test
//! (which can contend on the build lock), this target parses the two source
//! trees and compares them directly:
//!
//! * every `#[test]` function in `game/` has a same-named twin in `simulation/`;
//! * the `assert*!` macro count is identical per file (and in total);
//! * no copied module still names `game::` in code (only comments may);
//! * no consumer crate imports `simulation` yet (Box 1.4).
//!
//! RED until Box 1.2 copies the files: the first missing file panics with its
//! absolute path.

use std::path::{Path, PathBuf};

/// The modules Box 1.2 copies, as paths relative to their crate root.
const MIRRORED_SOURCES: &[&str] = &[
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
];

/// The one integration test that moves from `game/tests` to `simulation/tests`.
const MIRRORED_INTEGRATION_TEST: &str = "tests/state_machine.rs";

/// Modules whose `simulation` copy intentionally gains tests after Task 1.
///
/// Task 2 / Box 2.1 adds the `TICK_DT`-bits and `Config::default` inline tests,
/// so `simulation/src/config.rs` has more assertions than the still-untouched
/// `game` copy. The Rule is "the copied tests are a superset", not "exactly the
/// same count", for these files: names are still checked and the file is left
/// out of the total-count equality. Any other divergence is a real regression.
const DIVERGED_SOURCES: &[&str] = &["src/config.rs"];

/// Consumer crates that must stay untouched during Task 1 (Box 1.4).
const CONSUMER_TREES: &[&str] = &[
    "game/src",
    "game/tests",
    "server/src",
    "server/tests",
    "client/src",
    "protocol/src",
    "protocol/tests",
    "e2e/src",
    "e2e/tests",
];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("simulation lives directly below the workspace root")
        .to_path_buf()
}

/// Read a workspace-relative file, panicking with its absolute path.
fn read(relative: &str) -> String {
    let path = workspace_root().join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// Drop whole-line `//` comments before matching code tokens.
fn strip_comments(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Every function directly preceded by `#[test]`, in source order.
fn test_function_names(source: &str) -> Vec<String> {
    let lines: Vec<&str> = source.lines().collect();
    let mut names = Vec::new();

    for (index, line) in lines.iter().enumerate() {
        if line.trim() != "#[test]" {
            continue;
        }

        for candidate in &lines[index + 1..] {
            let candidate = candidate.trim();

            // Attributes between `#[test]` and `fn` are legal; skip them.
            if candidate.starts_with("#[") || candidate.is_empty() {
                continue;
            }

            let signature = candidate
                .strip_prefix("pub fn ")
                .or_else(|| candidate.strip_prefix("fn "));

            if let Some(signature) = signature {
                let name = signature
                    .split(['(', '<'])
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                names.push(name);
            }
            break;
        }
    }

    names
}

/// Number of `assert*!` macro invocations in non-comment code.
fn assertion_count(source: &str) -> usize {
    let code = strip_comments(source);
    [
        "assert!",
        "assert_eq!",
        "assert_ne!",
        "debug_assert!",
        "debug_assert_eq!",
        "debug_assert_ne!",
    ]
    .iter()
    .map(|macro_name| code.matches(macro_name).count())
    .sum()
}

fn assert_mirrors(game_relative: &str, simulation_relative: &str, label: &str, strict_count: bool) {
    let game_source = read(game_relative);
    let simulation_source = read(simulation_relative);

    let game_tests = test_function_names(&game_source);
    let simulation_tests = test_function_names(&simulation_source);

    for name in &game_tests {
        assert!(
            simulation_tests.contains(name),
            "{label}: `{simulation_relative}` is missing the copied test `fn {name}()`"
        );
    }

    let copied_code = strip_comments(&simulation_source);
    assert!(
        !copied_code.contains("game::"),
        "{label}: `{simulation_relative}` still names `game::` in code; use `crate::` (src) or `simulation::` (tests)"
    );

    if !strict_count {
        assert!(
            assertion_count(&simulation_source) > assertion_count(&game_source),
            "{label}: `{simulation_relative}` is listed as diverged but has no extra tests"
        );
        return;
    }

    let game_assertions = assertion_count(&game_source);
    let simulation_assertions = assertion_count(&simulation_source);
    assert_eq!(
        simulation_assertions, game_assertions,
        "{label}: assertion count differs between {game_relative} and {simulation_relative} (AC-29)"
    );
}

// ---------------------------------------------------------------------------
// Box 1.2: the copied modules and their inline tests.
// ---------------------------------------------------------------------------

#[test]
fn simulation_src_mirrors_game_src() {
    let mut game_total = 0;
    let mut simulation_total = 0;

    for relative in MIRRORED_SOURCES {
        let game_relative = format!("game/{relative}");
        let simulation_relative = format!("simulation/{relative}");

        let diverged = DIVERGED_SOURCES.contains(relative);
        assert_mirrors(&game_relative, &simulation_relative, "Box 1.2", !diverged);

        // Files that legitimately gained tests (see `DIVERGED_SOURCES`) are
        // excluded from the total so the strict equality still guards the rest.
        if !diverged {
            game_total += assertion_count(&read(&game_relative));
            simulation_total += assertion_count(&read(&simulation_relative));
        }
    }

    assert_eq!(
        simulation_total, game_total,
        "the copied `src/` tests must have the same total assertion count as `game` (AC-29)"
    );
    assert!(game_total > 0, "the game sources must contain assertions");
}

#[test]
fn copied_state_machine_integration_test_matches_game() {
    let game_relative = format!("game/{MIRRORED_INTEGRATION_TEST}");
    let simulation_relative = format!("simulation/{MIRRORED_INTEGRATION_TEST}");

    assert_mirrors(&game_relative, &simulation_relative, "Box 1.2", true);

    // The moved integration test imports the simulation crate, not `game`.
    let simulation_source = read(&simulation_relative);
    assert!(
        strip_comments(&simulation_source).contains("use simulation::"),
        "{simulation_relative} must import `simulation::`"
    );
}

/// `is_newer_seq` moves from `game/src/lib.rs` to `simulation/src/lib.rs`
/// together with its five unit tests; the per-file mirror loop already checks
/// the names, this test names the move explicitly for the failure message.
#[test]
fn is_newer_seq_tests_moved_with_the_function() {
    let game_source = read("game/src/lib.rs");
    let simulation_source = read("simulation/src/lib.rs");

    let game_tests = test_function_names(&game_source);
    assert!(!game_tests.is_empty(), "game/src/lib.rs should own tests");

    for name in &game_tests {
        assert!(
            simulation_source.contains(&format!("fn {name}(")),
            "simulation/src/lib.rs is missing the moved `is_newer_seq` test `fn {name}()`"
        );
    }
}

/// Box 1.2: `room_graph` re-exports the protocol direction instead of defining
/// its own enum.
#[test]
fn room_graph_reexports_the_protocol_direction() {
    let source = strip_comments(&read("simulation/src/room_graph.rs"));

    assert!(
        source.contains("pub use protocol::Direction;"),
        "simulation/src/room_graph.rs must re-export protocol::Direction"
    );
}

// ---------------------------------------------------------------------------
// Box 1.4: Task 1 changes no consumer.
// ---------------------------------------------------------------------------

#[test]
fn consumers_do_not_import_simulation_yet() {
    for tree in CONSUMER_TREES {
        for path in rust_files_in(&workspace_root().join(tree)) {
            let source = read_absolute(&path);
            assert!(
                !strip_comments(&source).contains("simulation::"),
                "{} must not import `simulation::` during Task 1 (no consumer change)",
                path.display()
            );
        }
    }
}

/// Every `.rs` file under `directory`, recursively (no external walker needed).
fn rust_files_in(directory: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();

    // A consumer tree may legitimately not exist yet (e.g. `server/tests` is
    // created in Task 4); an absent tree simply has no Rust files to scan.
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

fn read_absolute(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}
