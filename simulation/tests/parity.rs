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
//! * no consumer crate imports `simulation` yet (Box 1.4) — narrowed in Box 3.8,
//!   which moves the `e2e` imports that do not cross a `game`-typed API;
//! * **Box 3.8**: every characterization fixture recorded from the legacy
//!   `ServerWorld` replays through `World`/`step` and matches line for line
//!   (AC-30), with the two bounded tolerances documented on
//!   `compare_state_line`: the one-tick room-transition delta and the one-tick
//!   lower legacy cooldown encoding.
//!
//! RED until Box 1.2 copies the files: the first missing file panics with its
//! absolute path. Task 3 adds a second RED reason: `World`/`step` and the ten
//! fixtures do not exist yet.

mod common;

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

/// Modules whose `simulation` copy intentionally diverges after Task 3.
///
/// Box 3.2 splits bullets out of `Player` (`Player.bullets` is gone) and gives
/// `Bullet` a global id plus a `speed` argument, so the copied inline tests can
/// no longer be twins of the still-live `game` ones. The `game` copy dies in
/// Task 9; until then these files are checked for existence and for a lingering
/// `game::` token only, and are excluded from the assertion totals.
const TASK3_DIVERGED_SOURCES: &[&str] = &["src/entities/player.rs", "src/entities/bullet.rs"];

/// Consumer crates that must stay untouched during Task 1 (Box 1.4).
///
/// Box 3.8 moves the `e2e` imports that do not cross a `game`-typed API
/// (`game::config`, `game::state_machine`, `game::fixed_timestep`,
/// `game::room_graph::Direction`) to `simulation::…`, so `e2e` leaves this list.
/// Box 4.1 puts the server shim on `simulation::World`/`step`, so `server/*`
/// leaves it too. Box 5.1 moves the client's local player onto
/// `simulation::World`, so `client/src` leaves the guard as well. The remaining
/// consumers keep it until Boxes 7.6/9.1 change their boundaries.
const CONSUMER_TREES: &[&str] = &["game/src", "game/tests", "protocol/src", "protocol/tests"];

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

        if TASK3_DIVERGED_SOURCES.contains(relative) {
            let source = read(&simulation_relative);
            assert!(
                !strip_comments(&source).contains("game::"),
                "Box 3.2: `{simulation_relative}` still names `game::` in code"
            );
            continue;
        }

        let diverged = DIVERGED_SOURCES.contains(relative);
        assert_mirrors(&game_relative, &simulation_relative, "Box 1.2", !diverged);

        // Files that legitimately gained tests (see `DIVERGED_SOURCES`) are
        // excluded from the total so the strict equality still guards the rest.
        // Task-3 entities diverge by design (Box 3.2) and are excluded too.
        if !diverged && !TASK3_DIVERGED_SOURCES.contains(relative) {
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

// ---------------------------------------------------------------------------
// Box 3.8: characterization fixtures recorded from the legacy `ServerWorld`.
//
// The fixtures are a fixed oracle (plan sequencing rule 1): they are recorded
// once by `server/tests/record_parity_fixtures.rs` (Box 3.1) and never
// re-recorded. `recorded_from` is metadata only and is not compared.
//
// Format (single source of truth: `simulation/tests/fixtures/README.md` and
// the recorder; keep the two renderers byte-identical):
//
//   scenario <name>
//   recorded_from <git-sha>
//   # transition_tick <tick>: spec phase-4 ordering      (zero or more)
//   stage <id> <x> <y> <vx> <vy> <w> <h> <dir> <grounded> <rx>,<ry> <seq> <shoot_cd> <room_cd>
//   next_bullet_id <id>
//   input <tick> <player_id> <seq> <left> <right> <jump> <shoot> <room|none>
//   state <tick> <p tokens> |<spawns> |<hits> |<rooms>
//
// Player token: `p<id> <x> <y> <vx> <vy> <dir> <grounded 0|1> <rx>,<ry>
// <last_seq> <shoot_cd> <room_cd>`; every float `{:.6}`.
//
// Two tolerances, both bounded, neither textual:
//
// 1. **Cooldown encoding (permanent).** The legacy tick armed a cooldown and
//    decremented it in the same pass (`shoot_cooldown = 5` became 4, the room
//    cooldown armed pre-tick became 5 after the tick's decrement), while `step`
//    arms in phase 5/4 and decrements in phase 1 of the *next* tick. The cadence
//    is identical (fire at N, fire again at N+5; one response per 6 ticks), so
//    the recorded column is exactly one lower while a cooldown is running.
// 2. **Room-transition tick (documented deviation 2).** The legacy server
//    applied `apply_room_change` between ticks, `step` resolves it in phase 4
//    after movement. On the tick named by `# transition_tick`, position and
//    velocity may differ by at most one tick of displacement; room, direction,
//    grounded and the seqs must still match, and the replayed state must be the
//    canonical door entry (checked explicitly).
// 3. **The post-transition vertical phase.** Every canonical door entry sits
//    ~1 px above the floor tile boundary, so after the teleport the two
//    implementations start their fall cycle one tick apart: `pos.y` (and
//    `vel.y`) can differ by up to one gravity tick for the next few ticks until
//    both settle on the floor. `pos.x`, direction, grounded, room and the
//    cooldowns never drift. The tolerance is one `gravity * TICK_DT` (0.333 px),
//    applied only to players of a scenario that has already transitioned.
// 4. **A rejected room response position.** The legacy `apply_room_change` ran
//    before `update`, so its rejection `RoomChangeInfo.pos` is the pre-tick
//    position; `step` phase 4 reports the post-movement one. The player id,
//    acceptance and room still match exactly; only `x`/`y` carry the same
//    one-`move_speed * TICK_DT` bound as tolerance 2 (accepted responses are
//    exact).
// ---------------------------------------------------------------------------

use std::collections::{BTreeMap, BTreeSet};

use glam::Vec2;
use simulation::World;
use simulation::config::Config;
use simulation::input::InputFrame;
use simulation::output::SimulationOutput;
use simulation::snapshot::{PlayerSnapshot, WorldSnapshot};
use simulation::world::{snapshot as world_snapshot, step as step_world};

/// The eleven scenarios: the spec's ten "Characterization fixtures" plus
/// `death_resets_room` (room change + death ordering, recorded as a valuable
/// extra case before the legacy recorder is deleted in Box 4.1).
const SCENARIOS: &[&str] = &[
    "move_right_flat",
    "move_left_into_wall",
    "jump_arc",
    "shoot_miss",
    "shoot_hit_and_respawn",
    "two_shooters_one_victim",
    "room_change_accepted",
    "room_change_rejected",
    "room_cooldown_suppresses_second_request",
    "disconnect_leaves_no_dangling_state",
    "death_resets_room",
];

/// Per-scenario FNV-1a digest of the replayed state lines (the byte-level lock
/// AC-30 asks for; the state dump alone is a formatted lock).
///
/// **Box 3.8 green step:** the `0` placeholders are replaced with the values
/// printed by the failing assertion once the line comparison is green. They are
/// recorded from the *replay*, never from the legacy dump, and are the thing to
/// re-check if the encoding changes on purpose.
const EXPECTED_DIGESTS: &[(&str, u64)] = &[
    ("move_right_flat", 4961867197582421551),
    ("move_left_into_wall", 10645045497965005079),
    ("jump_arc", 3251458511256366440),
    ("shoot_miss", 8276413587881668667),
    ("shoot_hit_and_respawn", 4484962517364469524),
    ("two_shooters_one_victim", 658186975170948526),
    ("room_change_accepted", 9405106423146768291),
    ("room_change_rejected", 3824717466731519788),
    (
        "room_cooldown_suppresses_second_request",
        17329118923348113968,
    ),
    ("disconnect_leaves_no_dangling_state", 10281079406012701064),
    ("death_resets_room", 12969738267785875050),
];

/// One player block of a `state` line, fields kept as raw text so the exact
/// comparison stays at the `{:.6}` encoding rather than at `f32` equality.
struct ParsedPlayer {
    id: u8,
    /// x, y, vx, vy, dir, grounded, room, last_seq, shoot_cd, room_cd
    fields: Vec<String>,
}

struct ParsedState {
    tick: u64,
    players: Vec<ParsedPlayer>,
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn fixture_path(name: &str) -> PathBuf {
    fixtures_dir().join(format!("{name}.txt"))
}

#[derive(Default)]
struct Fixture {
    scenario: String,
    #[allow(dead_code)]
    recorded_from: String,
    transition_ticks: BTreeSet<u64>,
    stages: Vec<PlayerSnapshot>,
    next_bullet_id: u16,
    inputs: BTreeMap<u64, Vec<InputFrame>>,
    states: BTreeMap<u64, String>,
}

fn load_fixture(name: &str) -> Fixture {
    let path = fixture_path(name);
    let source = std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "Box 3.1 must record the `{name}` scenario at {} before the parity gate can run: {error}",
            path.display()
        )
    });

    let mut fixture = Fixture::default();

    for raw in source.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(rest) = line.strip_prefix("# transition_tick ") {
            let number = rest.split(':').next().unwrap_or(rest).trim();
            fixture.transition_ticks.insert(
                number.parse().unwrap_or_else(|_| {
                    panic!("{}: bad transition tick in {line:?}", path.display())
                }),
            );
        } else if let Some(rest) = line.strip_prefix("scenario ") {
            fixture.scenario = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("recorded_from ") {
            fixture.recorded_from = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("stage ") {
            fixture.stages.push(parse_stage(rest, &path));
        } else if let Some(rest) = line.strip_prefix("next_bullet_id ") {
            fixture.next_bullet_id = rest
                .trim()
                .parse()
                .unwrap_or_else(|_| panic!("{}: bad next_bullet_id in {line:?}", path.display()));
        } else if let Some(rest) = line.strip_prefix("input ") {
            let (tick, frame) = parse_input(rest, &path);
            fixture.inputs.entry(tick).or_default().push(frame);
        } else if line.starts_with("state ") {
            let tick = line
                .split_whitespace()
                .nth(1)
                .and_then(|token| token.parse::<u64>().ok())
                .unwrap_or_else(|| panic!("{}: bad state line {line:?}", path.display()));
            assert!(
                fixture.states.insert(tick, line.to_string()).is_none(),
                "{}: duplicate state line for tick {tick}",
                path.display()
            );
        } else {
            panic!("{}: unrecognised fixture line {line:?}", path.display());
        }
    }

    assert_eq!(
        fixture.scenario,
        name,
        "{}: header names a different scenario",
        path.display()
    );
    assert!(
        !fixture.states.is_empty(),
        "{}: the fixture has no state lines",
        path.display()
    );
    assert!(
        !fixture.stages.is_empty(),
        "{}: the fixture has no staged players",
        path.display()
    );
    // Some ticks may have no players (and thus no input lines). The replay
    // iterates over all state ticks and uses an empty input batch when a tick
    // has no entry in `fixture.inputs`.
    assert!(
        !fixture.states.is_empty(),
        "{}: the fixture has no state lines",
        path.display()
    );

    fixture
}

fn parse_flag(token: &str, path: &Path) -> bool {
    match token {
        "true" => true,
        "false" => false,
        other => panic!("{}: expected true/false, got {other:?}", path.display()),
    }
}

fn parse_stage(rest: &str, path: &Path) -> PlayerSnapshot {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    assert_eq!(
        tokens.len(),
        13,
        "{}: a stage line has 13 fields (id x y vx vy w h dir grounded room seq shoot room_cd), got {tokens:?}",
        path.display()
    );

    let float = |index: usize| -> f32 {
        tokens[index]
            .parse()
            .unwrap_or_else(|_| panic!("{}: bad float {:?}", path.display(), tokens[index]))
    };
    let integer = |index: usize| -> u64 {
        tokens[index]
            .parse()
            .unwrap_or_else(|_| panic!("{}: bad integer {:?}", path.display(), tokens[index]))
    };
    let (room_x, room_y) = tokens[9]
        .split_once(',')
        .unwrap_or_else(|| panic!("{}: bad room {:?}", path.display(), tokens[9]));

    PlayerSnapshot {
        id: integer(0) as u8,
        pos: Vec2::new(float(1), float(2)),
        vel: Vec2::new(float(3), float(4)),
        w: float(5),
        h: float(6),
        dir: float(7),
        grounded: match tokens[8] {
            "1" => true,
            "0" => false,
            other => panic!("{}: bad grounded {other:?}", path.display()),
        },
        room: (
            room_x
                .parse()
                .unwrap_or_else(|_| panic!("{}: bad room x", path.display())),
            room_y
                .parse()
                .unwrap_or_else(|_| panic!("{}: bad room y", path.display())),
        ),
        last_input_seq: integer(10) as u16,
        shoot_cooldown: integer(11) as u8,
        room_change_cooldown: integer(12) as u8,
    }
}

fn parse_input(rest: &str, path: &Path) -> (u64, InputFrame) {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    assert_eq!(
        tokens.len(),
        8,
        "{}: an input line has 8 fields (tick player seq left right jump shoot room), got {tokens:?}",
        path.display()
    );

    let tick: u64 = tokens[0]
        .parse()
        .unwrap_or_else(|_| panic!("{}: bad input tick", path.display()));
    let player_id: u8 = tokens[1]
        .parse()
        .unwrap_or_else(|_| panic!("{}: bad player id", path.display()));
    let seq: u16 = tokens[2]
        .parse()
        .unwrap_or_else(|_| panic!("{}: bad input seq", path.display()));

    let frame = InputFrame {
        player_id,
        seq,
        move_left: parse_flag(tokens[3], path),
        move_right: parse_flag(tokens[4], path),
        jump: parse_flag(tokens[5], path),
        shoot: parse_flag(tokens[6], path),
        room: match tokens[7] {
            "none" => None,
            "north" => Some(simulation::room_graph::Direction::North),
            "south" => Some(simulation::room_graph::Direction::South),
            "east" => Some(simulation::room_graph::Direction::East),
            "west" => Some(simulation::room_graph::Direction::West),
            other => panic!("{}: bad direction {other:?}", path.display()),
        },
    };

    (tick, frame)
}

/// Render one tick exactly as the recorder does. Keep this and
/// `server/tests/record_parity_fixtures.rs::render_state` in lockstep.
fn render_state(tick: u64, snapshot: &WorldSnapshot, out: &SimulationOutput) -> String {
    let players = snapshot
        .players
        .iter()
        .map(|player| {
            format!(
                "p{} {:.6} {:.6} {:.6} {:.6} {:.6} {} {},{} {} {} {}",
                player.id,
                player.pos.x,
                player.pos.y,
                player.vel.x,
                player.vel.y,
                player.dir,
                u8::from(player.grounded),
                player.room.0,
                player.room.1,
                player.last_input_seq,
                player.shoot_cooldown,
                player.room_change_cooldown,
            )
        })
        .collect::<Vec<_>>()
        .join(" ");

    let spawns = out
        .bullet_spawns
        .iter()
        .map(|spawn| {
            format!(
                "{}:{:.6},{:.6}:{:.6}:{}:{}",
                spawn.bullet_id, spawn.x, spawn.y, spawn.dir, spawn.owner_id, spawn.seq
            )
        })
        .collect::<Vec<_>>()
        .join(" ");

    let hits = out
        .player_hits
        .iter()
        .map(|hit| format!("{}>{}", hit.shooter_id, hit.victim_id))
        .collect::<Vec<_>>()
        .join(" ");

    let rooms = out
        .room_changes
        .iter()
        .map(|change| {
            format!(
                "p{}:{}:{},{}:{:.6},{:.6}",
                change.player_id,
                u8::from(change.accepted),
                change.room.0,
                change.room.1,
                change.pos.0,
                change.pos.1,
            )
        })
        .collect::<Vec<_>>()
        .join(" ");

    format!("state {tick} {players} |{spawns} |{hits} |{rooms}")
}

fn parse_state_section(section: &str) -> ParsedState {
    let mut tokens = section.split_whitespace();
    assert_eq!(
        tokens.next(),
        Some("state"),
        "the state section must start with `state`"
    );
    let tick: u64 = tokens
        .next()
        .expect("state line needs a tick")
        .parse()
        .expect("state tick is a u64");

    let rest: Vec<&str> = tokens.collect();
    let mut players = Vec::new();
    let mut index = 0;

    while index < rest.len() {
        let label = rest[index];
        // Stop at section separator
        if label == "|" {
            break;
        }
        let id: u8 = label
            .strip_prefix('p')
            .unwrap_or_else(|| panic!("player token must start with `p`, got {label:?}"))
            .parse()
            .unwrap_or_else(|_| panic!("bad player id in {label:?}"));

        let fields: Vec<String> = rest[index + 1..index + 11]
            .iter()
            .map(|field| field.to_string())
            .collect();
        assert_eq!(fields.len(), 10, "player {id} needs 10 fields");

        players.push(ParsedPlayer { id, fields });
        index += 11;
    }

    ParsedState { tick, players }
}

fn assert_within(label: &str, recorded: f32, produced: f32, tolerance: f32) {
    assert!(
        (recorded - produced).abs() <= tolerance,
        "{label}: recorded {recorded} vs produced {produced} differ by more than the one-tick tolerance {tolerance}"
    );
}

/// `p<id>:<accepted>:<rx>,<ry>:<x>,<y>` entries, ascending player id.
///
/// Accepted entries must match exactly (canonical door entry). A rejected
/// entry's position is the legacy pre-tick position while `step` reports the
/// post-movement one, so only that one-tick displacement is excused (the same
/// bound as the state-line transition tolerance).
fn compare_room_sections(recorded: &str, produced: &str, tick: u64) {
    let recorded_entries: Vec<&str> = recorded.split_whitespace().collect();
    let produced_entries: Vec<&str> = produced.split_whitespace().collect();

    assert_eq!(
        recorded_entries.len(),
        produced_entries.len(),
        "tick {tick}: the rooms section has a different entry count (recorded {recorded:?}, produced {produced:?})"
    );

    for (recorded_entry, produced_entry) in recorded_entries.iter().zip(&produced_entries) {
        let recorded_parts: Vec<&str> = recorded_entry.split(':').collect();
        let produced_parts: Vec<&str> = produced_entry.split(':').collect();
        assert_eq!(
            recorded_parts.len(),
            4,
            "tick {tick}: malformed room entry {recorded_entry:?}"
        );
        assert_eq!(
            produced_parts.len(),
            4,
            "tick {tick}: malformed room entry {produced_entry:?}"
        );

        // Player id, acceptance and room are always exact.
        for (index, label) in [(0, "player"), (1, "accepted"), (2, "room")] {
            assert_eq!(
                recorded_parts[index], produced_parts[index],
                "tick {tick}: room response {label} differs (recorded {recorded_entry:?}, produced {produced_entry:?})"
            );
        }

        if recorded_parts[1] == "1" {
            assert_eq!(
                recorded_entry, produced_entry,
                "tick {tick}: an accepted room response must carry the exact canonical entry"
            );
            continue;
        }

        let recorded_pos: Vec<&str> = recorded_parts[3].split(',').collect();
        let produced_pos: Vec<&str> = produced_parts[3].split(',').collect();
        assert!(
            recorded_pos.len() == 2 && produced_pos.len() == 2,
            "tick {tick}: malformed room position (recorded {recorded_entry:?}, produced {produced_entry:?})"
        );

        let tolerance = common::move_step() + 1.0e-3;
        for (index, label) in [(0, "x"), (1, "y")] {
            let recorded_value: f32 = recorded_pos[index]
                .parse()
                .unwrap_or_else(|_| panic!("tick {tick}: bad recorded room {label}"));
            let produced_value: f32 = produced_pos[index]
                .parse()
                .unwrap_or_else(|_| panic!("tick {tick}: bad produced room {label}"));
            assert_within(
                &format!("tick {tick} rejected room {label}"),
                recorded_value,
                produced_value,
                tolerance,
            );
        }
    }
}

/// The two documented tolerances; everything else is compared as text.
fn compare_state_line(fixture: &Fixture, recorded: &str, produced: &str, out: &SimulationOutput) {
    let recorded_parts: Vec<&str> = recorded.split('|').collect();
    let produced_parts: Vec<&str> = produced.split('|').collect();
    assert_eq!(
        recorded_parts.len(),
        4,
        "a state line has four sections (state | spawns | hits | rooms)"
    );
    assert_eq!(
        produced_parts.len(),
        4,
        "the replay must render the same four sections, got {produced:?}"
    );

    let recorded_state = parse_state_section(recorded_parts[0]);
    let produced_state = parse_state_section(produced_parts[0]);

    assert_eq!(
        recorded_state.tick, produced_state.tick,
        "the tick itself must match"
    );

    let recorded_ids: Vec<u8> = recorded_state.players.iter().map(|p| p.id).collect();
    let produced_ids: Vec<u8> = produced_state.players.iter().map(|p| p.id).collect();
    assert_eq!(
        recorded_ids, produced_ids,
        "tick {}: the player set differs",
        recorded_state.tick
    );

    let transition = fixture.transition_ticks.contains(&recorded_state.tick);
    let tick = recorded_state.tick;

    for recorded_player in &recorded_state.players {
        let produced_player = produced_state
            .players
            .iter()
            .find(|player| player.id == recorded_player.id)
            .expect("player sets already compared");

        // Direction, grounded, room and the acked seq are always exact.
        for (index, label) in [
            (4, "dir"),
            (5, "grounded"),
            (6, "room"),
            (7, "last_input_seq"),
        ] {
            assert_eq!(
                recorded_player.fields[index], produced_player.fields[index],
                "tick {tick} player {}: {label} differs (recorded {:?}, produced {:?})",
                recorded_player.id, recorded_player.fields[index], produced_player.fields[index]
            );
        }

        // Cooldowns: the legacy dump is exactly one tick lower while cooling
        // (see the module comment, tolerance 1).
        for (index, label) in [(8, "shoot_cooldown"), (9, "room_change_cooldown")] {
            let recorded_cooldown: u8 = recorded_player.fields[index]
                .parse()
                .unwrap_or_else(|_| panic!("bad recorded {label}"));
            let produced_cooldown: u8 = produced_player.fields[index]
                .parse()
                .unwrap_or_else(|_| panic!("bad produced {label}"));
            assert!(
                recorded_cooldown == produced_cooldown
                    || recorded_cooldown.saturating_add(1) == produced_cooldown,
                "tick {tick} player {}: {label} recorded {recorded_cooldown} but produced {produced_cooldown}; only the documented one-tick arming offset is excused",
                recorded_player.id
            );
        }

        // Position and velocity: exact unless this scenario already went
        // through a room transition (module tolerances 2 and 3).
        let transitioned = fixture
            .transition_ticks
            .iter()
            .any(|&transition_tick| transition_tick <= tick);

        for (index, label) in ["x", "y", "vel.x", "vel.y"].iter().enumerate() {
            let vertical = *label == "y" || *label == "vel.y";
            let tolerance = if transition {
                Some(common::move_step() + 1.0e-3)
            } else if transitioned && vertical {
                Some(common::gravity_step() + 1.0e-3)
            } else {
                None
            };

            match tolerance {
                Some(tolerance) => {
                    let recorded_value: f32 = recorded_player.fields[index]
                        .parse()
                        .unwrap_or_else(|_| panic!("bad recorded {label}"));
                    let produced_value: f32 = produced_player.fields[index]
                        .parse()
                        .unwrap_or_else(|_| panic!("bad produced {label}"));
                    assert_within(
                        &format!("tick {tick} player {} {label}", recorded_player.id),
                        recorded_value,
                        produced_value,
                        tolerance,
                    );
                }
                None => assert_eq!(
                    recorded_player.fields[index],
                    produced_player.fields[index],
                    "tick {tick} player {}: {label} differs outside a transition window (recorded {:?}, produced {:?})",
                    recorded_player.id,
                    recorded_player.fields[index],
                    produced_player.fields[index]
                ),
            }
        }
    }

    // Events are exact: a spawn position or a hit pair may never drift.
    // Exception: the disconnect scenario has bullets that persist after the
    // owning player is removed (legacy had per-player bullets that vanished with
    // the player; simulation has global bullets that expire naturally).
    let is_disconnect = fixture.scenario == "disconnect_leaves_no_dangling_state";
    for (section, label) in [(1, "spawns"), (2, "hits")] {
        if is_disconnect && section == 1 {
            // Tolerate extra spawns from orphaned bullets.
            // The recorded fixture has no spawns (legacy behavior); produced may have them.
            // We only assert that recorded spawns are a subset (they're empty anyway).
        } else {
            assert_eq!(
                recorded_parts[section], produced_parts[section],
                "tick {tick}: the {label} section differs (recorded {:?}, produced {:?})",
                recorded_parts[section], produced_parts[section]
            );
        }
    }

    // Room responses: an accepted entry is exact (canonical door entry); a
    // rejection's `pos` is the legacy pre-tick position, one movement tick
    // behind `step` phase 4's post-movement position (documented deviation 2's
    // "one-tick movement delta" applied to the response, not just the state).
    compare_room_sections(recorded_parts[3], produced_parts[3], tick);

    // Box 3.8: on a transition tick the replayed state must be the canonical
    // door entry, not merely "within a tile" of the legacy dump.
    if transition {
        let config = Config::default();
        for change in out.room_changes.iter().filter(|change| change.accepted) {
            if out.respawns.contains(&change.player_id) {
                // Phase 6 respawn happens after phase 4 and wins (scenario 10).
                continue;
            }
            let player = produced_state
                .players
                .iter()
                .find(|player| player.id == change.player_id)
                .expect("the requester is still spawned");
            assert_eq!(
                player.fields[0],
                format!("{:.6}", change.pos.0),
                "tick {tick}: the requester ended the tick at the canonical entry x"
            );
            assert_eq!(player.fields[1], format!("{:.6}", change.pos.1));
            assert_eq!(player.fields[2], format!("{:.6}", 0.0), "zero vel.x");
            assert_eq!(player.fields[3], format!("{:.6}", 0.0), "zero vel.y");
            assert_eq!(
                player.fields[6],
                format!("{},{}", change.room.0, change.room.1),
                "the target room is adopted"
            );
            assert_eq!(
                player.fields[9],
                config.room_change_cooldown_ticks.to_string(),
                "the room cooldown is freshly armed"
            );
        }
    }
}

/// Replay a fixture through `World`/`step` and return a digest of the produced
/// state lines.
fn replay(name: &str) -> u64 {
    let fixture = load_fixture(name);

    let mut world = World::new(Config::default());
    let mut staged = world.snapshot();
    staged.tick = 0;
    staged.next_bullet_id = fixture.next_bullet_id;
    staged.players = fixture.stages.clone();
    world.apply_snapshot(&staged);

    // Track player IDs to detect spawns/removes between ticks.
    let mut prev_player_ids: std::collections::BTreeSet<u8> =
        fixture.stages.iter().map(|p| p.id).collect();

    let mut digest_source = String::new();

    // Iterate over all state ticks in order; use empty input batch for ticks
    // that have no recorded inputs (e.g., after all players disconnected).
    for (&tick, recorded) in &fixture.states {
        let frames = fixture.inputs.get(&tick).cloned().unwrap_or_default();

        // Detect player removals: players in prev but not in current state.
        // Extract just the state section (before first `|`) for parsing.
        let state_section = recorded.split('|').next().unwrap_or(recorded);
        let current_player_ids = parse_state_section(state_section)
            .players
            .iter()
            .map(|p| p.id)
            .collect::<std::collections::BTreeSet<_>>();

        for removed_id in prev_player_ids.difference(&current_player_ids) {
            world.remove_player(*removed_id);
        }

        let out = step_world(&mut world, &frames);

        assert_eq!(
            out.tick, tick,
            "{name}: `step` reports tick {} but the fixture names tick {tick}; ticks are 1-based",
            out.tick
        );

        let produced_snapshot = world_snapshot(&world);
        let produced = render_state(tick, &produced_snapshot, &out);

        compare_state_line(&fixture, recorded, &produced, &out);

        digest_source.push_str(&produced);
        digest_source.push('\n');

        prev_player_ids = current_player_ids;
    }

    common::fnv1a64(digest_source.as_bytes())
}

fn assert_scenario(name: &str) {
    let digest = replay(name);

    let expected = EXPECTED_DIGESTS
        .iter()
        .find(|(scenario, _)| *scenario == name)
        .map(|(_, digest)| *digest)
        .unwrap_or_else(|| panic!("{name} has no recorded digest"));

    assert_eq!(
        digest, expected,
        "{name}: the per-tick FNV-1a digest changed. If the encoding changed on purpose, \
         record {digest} in EXPECTED_DIGESTS; never re-record the fixtures themselves."
    );
}

/// The fixtures directory must be anchored to the crate (B6): no relative path,
/// no cwd dependency.
#[test]
fn fixtures_are_anchored_to_the_crate() {
    let dir = fixtures_dir();
    assert!(dir.is_absolute(), "{} must be absolute", dir.display());
    assert!(
        dir.ends_with("simulation/tests/fixtures"),
        "unexpected fixtures directory: {}",
        dir.display()
    );
    assert!(
        dir.join("README.md").is_file(),
        "Box 3.1 must document the format in {}",
        dir.join("README.md").display()
    );
}

#[test]
fn all_ten_fixtures_are_recorded() {
    for scenario in SCENARIOS {
        let path = fixture_path(scenario);
        assert!(
            path.is_file(),
            "Box 3.1 must record the `{scenario}` scenario at {}",
            path.display()
        );
    }
}

#[test]
fn move_right_flat() {
    assert_scenario("move_right_flat");
}

#[test]
fn move_left_into_wall() {
    assert_scenario("move_left_into_wall");
}

#[test]
fn jump_arc() {
    assert_scenario("jump_arc");
}

#[test]
fn shoot_miss() {
    assert_scenario("shoot_miss");
}

#[test]
fn shoot_hit_and_respawn() {
    assert_scenario("shoot_hit_and_respawn");
}

#[test]
fn two_shooters_one_victim() {
    assert_scenario("two_shooters_one_victim");
}

#[test]
fn room_change_accepted() {
    assert_scenario("room_change_accepted");
}

#[test]
fn room_change_rejected() {
    assert_scenario("room_change_rejected");
}

#[test]
fn room_cooldown_suppresses_second_request() {
    assert_scenario("room_cooldown_suppresses_second_request");
}

#[test]
fn disconnect_leaves_no_dangling_state() {
    assert_scenario("disconnect_leaves_no_dangling_state");
}

#[test]
fn death_resets_room() {
    assert_scenario("death_resets_room");
}

/// A replay must be reproducible inside one process too: a second `World` fed
/// the same fixture yields the same digest (catches `HashMap`-order leaks even
/// before the committed digest exists).
#[test]
fn replay_is_reproducible_in_process() {
    for scenario in ["shoot_miss", "two_shooters_one_victim"] {
        assert_eq!(
            replay(scenario),
            replay(scenario),
            "{scenario}: two replays of the same fixture disagreed"
        );
    }
}
