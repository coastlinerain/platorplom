//! Box 3.1 — record the ten characterization fixtures from **today's**
//! `ServerWorld` (AC-30).
//!
//! This recorder is temporary and write-once. It is `#[ignore]`d because it
//! writes files, and it is **deleted in Box 4.1** instead of being re-run: once
//! `ServerWorld` delegates to `World`/`step`, a re-record would only transcribe
//! the new implementation, and the documented room-transition ordering makes a
//! byte-identical re-record impossible by construction (plan R5-C).
//!
//! Run it once, from any directory, with:
//!
//! ```console
//! cargo test -p metroidvania-server --test record_parity_fixtures -- --ignored
//! ```
//!
//! It writes `simulation/tests/fixtures/<scenario>.txt` for the ten scenarios
//! of the spec's "Characterization fixtures" section. The format is documented
//! in `simulation/tests/fixtures/README.md`; the replay side lives in
//! `simulation/tests/parity.rs`. Keep `render_state` here and there in lockstep.
//!
//! RED until Box 3.1 adds the two read-only cooldown accessors to
//! `ServerWorld` (`shoot_cooldown(id)`, `room_change_cooldown(id)`, R7-MB): the
//! integration test can only see the shim's public surface, and the state line
//! needs both columns.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use game::entities::player::PlayerInput;
use game::room_graph::Direction;
use metroidvania_server::{BulletSpawnInfo, PlayerHitInfo, RoomChangeInfo, ServerWorld};

/// One staged player, before tick 1.
struct Stage {
    id: u8,
    room: (u8, u8),
    pos: (f32, f32),
    dir: f32,
    grounded: bool,
}

/// One per-tick command for one player.
#[derive(Default, Clone, Copy)]
struct Cmd {
    id: u8,
    /// New held movement flags; `None` keeps the previous ones.
    hold: Option<(bool, bool)>,
    jump: bool,
    shoot: bool,
    room: Option<Direction>,
}

struct Recorder {
    world: ServerWorld,
    held: BTreeMap<u8, (bool, bool)>,
    seqs: BTreeMap<u8, u16>,
    stage_lines: Vec<(u8, String)>,
    tick: u64,
    transitions: Vec<u64>,
    lines: Vec<String>,
}

impl Recorder {
    fn new() -> Self {
        Self {
            world: ServerWorld::new(),
            held: BTreeMap::new(),
            seqs: BTreeMap::new(),
            stage_lines: Vec::new(),
            tick: 0,
            transitions: Vec::new(),
            lines: Vec::new(),
        }
    }

    /// Spawn and stage one player exactly at `stage` (position, room, dir,
    /// grounded) so the recorded `stage` line is the pre-tick truth the replay
    /// applies through `apply_snapshot`.
    fn place(&mut self, stage: Stage) {
        self.world.spawn(stage.id);
        self.world.force_teleport(stage.id, stage.room, stage.pos);
        if let Some(player) = self.world.players_mut().get_mut(&stage.id) {
            player.dir = stage.dir;
            player.grounded = stage.grounded;
        }
        self.held.insert(stage.id, (false, false));
        self.seqs.insert(stage.id, 0);

        // Capture the initial state now: by `render_fixture` time the world has
        // advanced, and the fixture's `stage` line is the pre-tick truth.
        let player = &self.world.players()[&stage.id];
        let room = self.world.coords()[&stage.id];
        let seq = self.world.max_seq().get(&stage.id).copied().unwrap_or(0);
        self.stage_lines.push((
            stage.id,
            format!(
                "stage {} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {} {},{} {} {} {}",
                stage.id,
                player.pos.x,
                player.pos.y,
                player.vel.x,
                player.vel.y,
                player.w,
                player.h,
                player.dir,
                u8::from(player.grounded),
                room.0,
                room.1,
                seq,
                self.world.shoot_cooldown(stage.id),
                self.world.room_change_cooldown(stage.id),
            ),
        ));
    }

    fn player_ids(&self) -> Vec<u8> {
        let mut ids: Vec<u8> = self.world.players().keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// One authoritative tick: latch the inputs, apply the room request
    /// out of band (legacy ordering, Deviation 2), run `update`, and emit the
    /// `input` + `state` lines.
    fn tick(&mut self, commands: &[Cmd]) {
        self.tick += 1;

        // The adapter calls `apply_room_change` between ticks; the direction is
        // emitted on this tick's `input` line and the response in this tick's
        // `rooms` section. `RoomChangeInfo` carries no id, so the requester is
        // carried alongside (the replay's `RoomChange` does have one).
        let mut room_responses: Vec<(u8, RoomChangeInfo)> = Vec::new();
        let mut inputs: Vec<String> = Vec::new();

        for id in self.player_ids() {
            let command = commands.iter().find(|command| command.id == id).copied();
            let command = command.unwrap_or(Cmd {
                id,
                ..Cmd::default()
            });

            if let Some(hold) = command.hold {
                self.held.insert(id, hold);
            }
            let held = self.held.get(&id).copied().unwrap_or((false, false));

            let seq = {
                let seq = self.seqs.entry(id).or_insert(0);
                *seq = seq.wrapping_add(1);
                *seq
            };

            self.world.apply_input(
                id,
                PlayerInput {
                    move_left: held.0,
                    move_right: held.1,
                    jump: command.jump,
                    shoot: command.shoot,
                },
                seq,
            );

            if let Some(direction) = command.room {
                if let Some(response) = self.world.apply_room_change(id, direction) {
                    if response.accepted {
                        self.transitions.push(self.tick);
                    }
                    room_responses.push((id, response));
                }
            }

            let room_token = match command.room {
                Some(Direction::North) => "north",
                Some(Direction::South) => "south",
                Some(Direction::East) => "east",
                Some(Direction::West) => "west",
                None => "none",
            };

            inputs.push(format!(
                "input {} {} {} {} {} {} {} {}",
                self.tick, id, seq, held.0, held.1, command.jump, command.shoot, room_token
            ));
        }

        self.lines.extend(inputs);

        // The legacy fixed step: `1.0 / TICK_HZ` at the time of recording.
        let (spawns, hits) = self.world.update(1.0 / 60.0);

        let state_line = self.render_state(&spawns, &hits, &room_responses);
        self.lines.push(state_line);
    }

    /// Render one tick exactly as `simulation/tests/parity.rs::render_state`
    /// does. Keep the two in lockstep.
    fn render_state(
        &self,
        spawns: &[BulletSpawnInfo],
        hits: &[PlayerHitInfo],
        rooms: &[(u8, RoomChangeInfo)],
    ) -> String {
        let players = self
            .player_ids()
            .into_iter()
            .map(|id| {
                let player = &self.world.players()[&id];
                let room = self.world.coords()[&id];
                let seq = self.world.max_seq().get(&id).copied().unwrap_or(0);
                format!(
                    "p{} {:.6} {:.6} {:.6} {:.6} {:.6} {} {},{} {} {} {}",
                    id,
                    player.pos.x,
                    player.pos.y,
                    player.vel.x,
                    player.vel.y,
                    player.dir,
                    u8::from(player.grounded),
                    room.0,
                    room.1,
                    seq,
                    self.world.shoot_cooldown(id),
                    self.world.room_change_cooldown(id),
                )
            })
            .collect::<Vec<_>>()
            .join(" ");

        // `BulletSpawnInfo` is not `Clone`, so sort the rendered entries by id.
        let mut spawn_entries: Vec<(u16, String)> = spawns
            .iter()
            .map(|spawn| {
                (
                    spawn.bullet_id,
                    format!(
                        "{}:{:.6},{:.6}:{:.6}:{}:{}",
                        spawn.bullet_id, spawn.x, spawn.y, spawn.dir, spawn.owner_id, spawn.seq
                    ),
                )
            })
            .collect();
        spawn_entries.sort_by_key(|(bullet_id, _)| *bullet_id);
        let spawns = spawn_entries
            .into_iter()
            .map(|(_, entry)| entry)
            .collect::<Vec<_>>()
            .join(" ");

        let mut hits = hits.to_vec();
        hits.sort_by_key(|hit| hit.victim_id);
        let hits = hits
            .iter()
            .map(|hit| format!("{}>{}", hit.shooter_id, hit.victim_id))
            .collect::<Vec<_>>()
            .join(" ");

        let mut rooms = rooms.to_vec();
        rooms.sort_by_key(|(player_id, _)| *player_id);
        let rooms = rooms
            .iter()
            .map(|(player_id, room)| {
                format!(
                    "p{}:{}:{},{}:{:.6},{:.6}",
                    player_id,
                    u8::from(room.accepted),
                    room.room.0,
                    room.room.1,
                    room.pos.0,
                    room.pos.1,
                )
            })
            .collect::<Vec<_>>()
            .join(" ");

        format!("state {} {players} |{spawns} |{hits} |{rooms}", self.tick)
    }

    /// The complete fixture text: header, staged state, then the body.
    fn render_fixture(&self, scenario: &str) -> String {
        let mut out = format!("scenario {scenario}\nrecorded_from {}\n", recorded_from());

        for tick in &self.transitions {
            out.push_str(&format!(
                "# transition_tick {tick}: spec phase-4 ordering\n"
            ));
        }

        let mut stage_lines = self.stage_lines.iter().collect::<Vec<_>>();
        stage_lines.sort_by_key(|(id, _)| *id);
        for (_, line) in stage_lines {
            out.push_str(line);
            out.push('\n');
        }

        // A fresh `ServerWorld` starts its allocator at 0 and no scenario
        // pre-spawns a bullet, so the recorded value is the initial one.
        out.push_str("next_bullet_id 0\n");

        for line in &self.lines {
            out.push_str(line);
            out.push('\n');
        }

        out
    }
}

/// `recorded_from` is metadata only (never compared by a gate).
fn recorded_from() -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
        .filter(|sha| !sha.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

/// The fixtures directory, anchored to the crate (B6): no relative path, no cwd
/// dependency, and the canonicalized path must stay inside the workspace.
fn fixtures_dir() -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../simulation/tests/fixtures");
    std::fs::create_dir_all(&dir)
        .unwrap_or_else(|error| panic!("cannot create {}: {error}", dir.display()));
    assert!(
        dir.is_absolute(),
        "the fixtures directory must be absolute, got {}",
        dir.display()
    );

    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the server crate lives directly below the workspace root")
        .to_path_buf();
    let canonical_dir = dir
        .canonicalize()
        .unwrap_or_else(|error| panic!("cannot canonicalize {}: {error}", dir.display()));
    let canonical_root = workspace_root
        .canonicalize()
        .unwrap_or_else(|error| panic!("cannot canonicalize the workspace root: {error}"));

    assert!(
        canonical_dir.starts_with(&canonical_root),
        "refusing to write fixtures outside the workspace: {} is not under {}",
        canonical_dir.display(),
        canonical_root.display()
    );

    canonical_dir
}

fn write_fixture(dir: &Path, scenario: &str, contents: &str) {
    let path = dir.join(format!("{scenario}.txt"));
    std::fs::write(&path, contents)
        .unwrap_or_else(|error| panic!("cannot write {}: {error}", path.display()));
    println!("wrote {}", path.display());
}

fn hold(id: u8, left: bool, right: bool) -> Cmd {
    Cmd {
        id,
        hold: Some((left, right)),
        ..Cmd::default()
    }
}

fn shoot(id: u8) -> Cmd {
    Cmd {
        id,
        shoot: true,
        ..Cmd::default()
    }
}

fn jump(id: u8) -> Cmd {
    Cmd {
        id,
        jump: true,
        ..Cmd::default()
    }
}

fn request_room(id: u8, direction: Direction) -> Cmd {
    Cmd {
        id,
        room: Some(direction),
        ..Cmd::default()
    }
}

// ---------------------------------------------------------------------------
// The ten scenarios of the spec's "Characterization fixtures" section.
// ---------------------------------------------------------------------------

fn move_right_flat() -> Recorder {
    let mut recorder = Recorder::new();
    recorder.place(Stage {
        id: 0,
        room: (0, 0),
        pos: (100.0, 100.0),
        dir: 1.0,
        grounded: false,
    });
    for _ in 0..60 {
        recorder.tick(&[hold(0, false, true)]);
    }
    recorder
}

fn move_left_into_wall() -> Recorder {
    let mut recorder = Recorder::new();
    recorder.place(Stage {
        id: 0,
        room: (0, 0),
        pos: (100.0, 100.0),
        dir: 1.0,
        grounded: true,
    });
    for _ in 0..60 {
        recorder.tick(&[hold(0, true, false)]);
    }
    recorder
}

fn jump_arc() -> Recorder {
    let mut recorder = Recorder::new();
    recorder.place(Stage {
        id: 0,
        room: (0, 0),
        pos: (100.0, 100.0),
        dir: 1.0,
        // `force_teleport` recomputes grounded as false at the spawn; the jump
        // edge must therefore be staged as grounded to be accepted.
        grounded: true,
    });
    recorder.tick(&[jump(0)]);
    for _ in 1..120 {
        recorder.tick(&[]);
    }
    recorder
}

fn shoot_miss() -> Recorder {
    let mut recorder = Recorder::new();
    recorder.place(Stage {
        id: 0,
        room: (0, 0),
        pos: (100.0, 200.0),
        dir: 1.0,
        grounded: true,
    });
    for tick in 1..=20 {
        if tick == 1 || tick == 10 {
            recorder.tick(&[shoot(0)]);
        } else {
            recorder.tick(&[]);
        }
    }
    recorder
}

fn shoot_hit_and_respawn() -> Recorder {
    let mut recorder = Recorder::new();
    recorder.place(Stage {
        id: 1,
        room: (0, 0),
        pos: (100.0, 200.0),
        dir: 1.0,
        grounded: true,
    });
    recorder.place(Stage {
        id: 2,
        room: (0, 0),
        pos: (400.0, 200.0),
        dir: 1.0,
        grounded: true,
    });
    recorder.tick(&[shoot(1)]);
    for _ in 1..10 {
        recorder.tick(&[]);
    }
    recorder
}

fn two_shooters_one_victim() -> Recorder {
    let mut recorder = Recorder::new();
    recorder.place(Stage {
        id: 1,
        room: (0, 0),
        pos: (100.0, 200.0),
        dir: 1.0,
        grounded: true,
    });
    recorder.place(Stage {
        id: 3,
        room: (0, 0),
        pos: (700.0, 200.0),
        dir: -1.0,
        grounded: true,
    });
    recorder.place(Stage {
        id: 2,
        room: (0, 0),
        pos: (400.0, 200.0),
        dir: 1.0,
        grounded: true,
    });
    recorder.tick(&[shoot(1), shoot(3)]);
    for _ in 1..10 {
        recorder.tick(&[]);
    }
    recorder
}

fn room_change_accepted() -> Recorder {
    let mut recorder = Recorder::new();
    recorder.place(Stage {
        id: 1,
        room: (0, 0),
        pos: (766.0, 320.0),
        dir: 1.0,
        grounded: true,
    });
    recorder.tick(&[request_room(1, Direction::East)]);
    for _ in 1..10 {
        recorder.tick(&[]);
    }
    recorder
}

fn room_change_rejected() -> Recorder {
    let mut recorder = Recorder::new();
    recorder.place(Stage {
        id: 1,
        room: (0, 0),
        pos: (100.0, 200.0),
        dir: 1.0,
        grounded: true,
    });
    recorder.tick(&[request_room(1, Direction::East)]);
    for _ in 1..10 {
        recorder.tick(&[]);
    }
    recorder
}

fn room_cooldown_suppresses_second_request() -> Recorder {
    let mut recorder = Recorder::new();
    recorder.place(Stage {
        id: 1,
        room: (0, 0),
        pos: (766.0, 320.0),
        dir: 1.0,
        grounded: true,
    });
    recorder.tick(&[request_room(1, Direction::East)]);
    // Tick 2 is inside the cooldown: dropped with no event.
    recorder.tick(&[request_room(1, Direction::West)]);
    for _ in 2..6 {
        recorder.tick(&[]);
    }
    // Tick 7: the cooldown has expired, the reverse request is accepted.
    recorder.tick(&[request_room(1, Direction::West)]);
    for _ in 7..12 {
        recorder.tick(&[]);
    }
    recorder
}

#[allow(dead_code)]
fn death_resets_room() -> Recorder {
    let mut recorder = Recorder::new();
    recorder.place(Stage {
        id: 1,
        room: (0, 0),
        pos: (766.0, 320.0),
        dir: 1.0,
        grounded: true,
    });
    recorder.place(Stage {
        id: 2,
        room: (1, 0),
        pos: (100.0, 320.0),
        dir: -1.0,
        grounded: true,
    });
    recorder.tick(&[request_room(1, Direction::East), shoot(2)]);
    for _ in 1..10 {
        recorder.tick(&[]);
    }
    recorder
}

/// Spec scenario 10: Disconnect leaves no dangling state.
/// Spawn a player, have them shoot (arming shoot_cooldown), then remove them.
/// The fixture verifies the player is removed from state; the unit test
/// `world::remove_player_leaves_bullets` verifies shoot_cooldown is cleaned up.
fn disconnect_leaves_no_dangling_state() -> Recorder {
    let mut recorder = Recorder::new();
    recorder.place(Stage {
        id: 1,
        room: (0, 0),
        pos: (100.0, 320.0),
        dir: 1.0,
        grounded: true,
    });
    // Tick 1: player shoots, arming shoot_cooldown to 5
    recorder.tick(&[shoot(1)]);
    // Tick 2: remove the player (disconnect)
    recorder.world.remove(1);
    // Ticks 3-5: verify world continues without the player
    for _ in 3..6 {
        recorder.tick(&[]);
    }
    recorder
}

/// A named scenario builder.
type Scenario = (&'static str, fn() -> Recorder);

#[test]
#[ignore = "writes simulation/tests/fixtures; run once in Box 3.1 (deleted in Box 4.1)"]
fn record_all_parity_fixtures() {
    let dir = fixtures_dir();

    let scenarios: [Scenario; 10] = [
        ("move_right_flat", move_right_flat),
        ("move_left_into_wall", move_left_into_wall),
        ("jump_arc", jump_arc),
        ("shoot_miss", shoot_miss),
        ("shoot_hit_and_respawn", shoot_hit_and_respawn),
        ("two_shooters_one_victim", two_shooters_one_victim),
        ("room_change_accepted", room_change_accepted),
        ("room_change_rejected", room_change_rejected),
        (
            "room_cooldown_suppresses_second_request",
            room_cooldown_suppresses_second_request,
        ),
        (
            "disconnect_leaves_no_dangling_state",
            disconnect_leaves_no_dangling_state,
        ),
    ];

    for (scenario, build) in scenarios {
        let recorder = build();
        let contents = recorder.render_fixture(scenario);
        write_fixture(&dir, scenario, &contents);
    }
}
