//! Box 1.1 / Box 1.2 — the `simulation` crate exists with the Task 1 surface.
//!
//! Two kinds of check live here:
//!
//! 1. **Compile-time API checks.** The imports and constructor calls below are
//!    the Task 1 Public API. Until Box 1.2 copies the modules from `game`, this
//!    test target fails to compile — the intended RED state (the same convention
//!    as `game/tests/state_machine.rs`).
//! 2. **Source-structure checks.** Manifest/workspace wiring and the module tree
//!    are pinned by reading files through `CARGO_MANIFEST_DIR` (never cwd, per
//!    the plan's "Fixture and artifact paths" rule).
//!
//! Task 1 deliberately had **no** `World`, `step`, `InputFrame` or `Config`.
//! Task 2 adds the pure value types and ports (`input`, `output`, `snapshot`,
//! `render`) but still no `World`/`step`/`prediction`, which arrive in Task 3.
//! The module-tree check below tracks that boundary, so it moved from "Task 1
//! only" to "Task 2 only" when the Task 2 RED tests landed.

use std::path::{Path, PathBuf};

use simulation::{
    config::{MAP_HEIGHT, MAP_WIDTH, TICK_HZ, TILE_SIZE},
    entities::{
        bullet::Bullet,
        nemesis::Nemesis,
        player::{Player, PlayerInput},
    },
    fixed_timestep::FixedTimestep,
    level::Level,
    maps::Map,
    rect::Rect,
    room_graph::{Direction, Door, RoomCoords, RoomGraph},
    state_machine::{AppEvent, AppState, transition},
    traits::{Colisionable, detect_collision},
    types::{EntityType, TileType},
};

/// The workspace root, one directory above this crate.
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("simulation lives directly below the workspace root")
        .to_path_buf()
}

/// Read a workspace-relative file, panicking with its absolute path when
/// missing so a cwd/path bug is obvious.
fn read(relative: &str) -> String {
    let path = workspace_root().join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// Drop `//` comment lines (including doc comments) before matching tokens, so
/// a comment that names a future module does not look like a declaration.
fn strip_comments(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

// ---------------------------------------------------------------------------
// Compile-time API (RED until Box 1.2 copies the modules).
// ---------------------------------------------------------------------------

/// `is_newer_seq` moves from `game/src/lib.rs` to the `simulation` crate root
/// unchanged (plan, "Prediction (pure)").
#[test]
fn is_newer_seq_lives_at_the_simulation_root() {
    assert!(simulation::is_newer_seq(10, 5));
    assert!(!simulation::is_newer_seq(5, 5));
    assert!(simulation::is_newer_seq(0, u16::MAX));
}

/// `simulation::room_graph::Direction` must be the *same* nominal type as
/// `protocol::Direction` (a re-export), not a copied enum.
#[test]
fn direction_is_a_reexport_of_the_protocol_type() {
    fn coerce(direction: Direction) -> protocol::Direction {
        direction
    }

    assert_eq!(coerce(Direction::East), protocol::Direction::East);
}

/// Every copied entity constructor is reachable through its module path.
#[test]
fn copied_entities_expose_their_constructors() {
    let player = Player::new(0);
    assert_eq!(player.id, 0);
    assert_eq!(player.pos, glam::Vec2::new(100.0, 100.0));

    let _input = PlayerInput::default();

    let bullet = Bullet::new(glam::Vec2::new(0.0, 0.0), 1.0, 0);
    assert_eq!(bullet.owner_id, 0);
    assert!(bullet.active);

    let nemesis = Nemesis::new(7, glam::Vec2::new(1.0, 2.0));
    assert_eq!(nemesis.id, 7);
}

/// The pure map/level/room-graph data is reachable and has its legacy shape.
#[test]
fn copied_map_and_level_surface_is_reachable() {
    let level = Level::new(
        vec![vec![TileType::Empty; 3]; 3],
        vec![vec![EntityType::Empty; 3]; 3],
    );
    assert_eq!(level.width, 3);
    assert_eq!(level.height, 3);

    let map = Map::new();
    assert_eq!(map.grids.len(), 2);
    assert_eq!(map.grids[0][0].len(), MAP_HEIGHT);
    assert_eq!(map.grids[0][0][0].len(), MAP_WIDTH);

    let graph = RoomGraph::new();
    assert_eq!(graph.doors().len(), 8);
    let _: RoomCoords = (0, 0);
    let _: Option<Door> = graph.door((0, 0), Direction::East);
}

/// The constants, fixed-timestep accumulator, transition table and collision
/// helpers are all reachable through their Task 1 module paths.
#[test]
fn copied_constants_timestep_and_collision_helpers_are_reachable() {
    assert_eq!(TILE_SIZE, 40.0);

    let mut timestep = FixedTimestep::new(TICK_HZ, 5);
    assert_eq!(timestep.advance(1.0), 5);

    assert_eq!(
        transition(AppState::MainMenu, AppEvent::Quit),
        AppState::Quitting
    );

    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(5.0, 5.0, 10.0, 10.0);
    assert!(a.overlaps(&b));

    fn rect_of<T: Colisionable>(thing: &T) -> Rect {
        thing.get_rect()
    }
    let player = Player::new(0);
    assert_eq!(rect_of(&player), Rect::new(100.0, 100.0, 30.0, 38.0));

    let bullet = Bullet::new(player.pos, 1.0, 0);
    assert!(detect_collision(&bullet, &player));
}

// ---------------------------------------------------------------------------
// Source structure (manifest + module tree).
// ---------------------------------------------------------------------------

#[test]
fn workspace_lists_simulation_as_a_member() {
    let manifest = read("Cargo.toml");
    let members = manifest
        .lines()
        .find(|line| line.trim_start().starts_with("members"))
        .unwrap_or_default();

    assert!(
        members.contains("\"simulation\""),
        "root Cargo.toml must list \"simulation\" in workspace members, got: {members}"
    );
}

#[test]
fn manifest_declares_the_simulation_library() {
    let manifest = read("simulation/Cargo.toml");
    let code = strip_comments(&manifest);

    assert!(
        code.contains("name = \"metroidvania-simulation\""),
        "the package must be named metroidvania-simulation, got:\n{manifest}"
    );
    assert!(
        code.contains("[lib]") && code.contains("name = \"simulation\""),
        "the library must be imported as simulation, got:\n{manifest}"
    );
}

#[test]
fn lib_forbids_unsafe_code() {
    let lib = read("simulation/src/lib.rs");
    let first = lib
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();

    assert_eq!(
        first, "#![forbid(unsafe_code)]",
        "simulation/src/lib.rs must start with #![forbid(unsafe_code)], got: {first}"
    );
}

#[test]
fn lib_declares_only_the_task2_module_tree() {
    let lib = read("simulation/src/lib.rs");
    let code = strip_comments(&lib);

    for module in [
        // Task 1 modules.
        "config",
        "types",
        "rect",
        "level",
        "maps",
        "room_graph",
        "fixed_timestep",
        "state_machine",
        "traits",
        "entities",
        // Task 2 modules (Boxes 2.2–2.6).
        "input",
        "output",
        "snapshot",
        "render",
    ] {
        assert!(
            code.contains(&format!("pub mod {module};")),
            "simulation/src/lib.rs must declare `pub mod {module};`, got:\n{code}"
        );
    }

    // Task 3 modules are still not declared (plan, Box 1.1 Acceptance, kept
    // honest through Task 2): an empty `mod world;` would be dead code.
    for future in ["world", "prediction"] {
        assert!(
            !code.contains(&format!("pub mod {future};")),
            "simulation/src/lib.rs must not declare the later `{future}` module yet"
        );
    }
}

#[test]
fn entities_module_declares_player_bullet_and_nemesis() {
    let code = strip_comments(&read("simulation/src/entities/mod.rs"));

    for module in ["player", "bullet", "nemesis"] {
        assert!(
            code.contains(&format!("pub mod {module};")),
            "simulation/src/entities/mod.rs must declare `pub mod {module};`, got:\n{code}"
        );
    }
}
