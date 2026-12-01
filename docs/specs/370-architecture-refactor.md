# 370 — Architecture Refactor: Deterministic Simulation Core + Adapter Ports

- Status: draft
- Date: 2026-12-01
- Branch: `refactor/370-architecture-refactor`
- Plan: `docs/plans/370-architecture-refactor.md`
- ADRs to record: ADR-0005 (simulation core has no serialization backend), ADR-0006 (f32 determinism contract), ADR-0007 (simulation layering and adapter ports)

## Summary

Rustvania currently has three copies of "how the game advances":

1. `game/` — shared entity physics, collision, maps and room graph.
2. `server/src/world.rs` — the authoritative tick: input latching, movement, hitscan, respawns, room changes, bullet-spawn events.
3. `client/src/world/game.rs` + `client/src/network/*` — prediction, reconciliation, interpolation, rendering and input.

The layers drift, only one of them is authoritative, and the authoritative and predictive orchestration can only be tested end-to-end through a socket or a window. This spec extracts `game/` into a new **`simulation`** crate that owns every deterministic state transition behind one function:

```rust
step(world: &mut World, inputs: &[InputFrame]) -> SimulationOutput
```

`simulation` is pure: no sockets, no clock, no RNG, no renderer, no filesystem. The server, client and headless test runner become **adapters** that implement four ports (`NetworkTransport`, `Renderer`, `InputSource`, `TimeSource`) and call the same `step`.

This is an **architecture refactor with no gameplay and no wire-format change**: the game must play exactly as it does today, and every migration phase must keep `cargo test --workspace` green.

### Decisions captured here (the short version)

1. `protocol` becomes the lowest crate. `Direction` moves from `game::room_graph` to `protocol::Direction` (identical encoding). This removes the current `protocol → game` dependency and avoids creating a `simulation → protocol → simulation` cycle, allowing `simulation → protocol`.
2. `World` owns all simulation state in a `BTreeMap` keyed by ID; no `HashMap` iteration exists in `simulation`.
3. `InputFrame` carries booleans plus an optional room request and a sequence number; it never carries a timestamp. `step` always advances exactly one `TICK_DT`, so it takes no `dt` argument.
4. `WorldSnapshot` is the canonical, serializable simulation state (used for determinism, replay and server packet construction). `RenderFrame` is the renderer-facing projection and is built by the client adapter.
5. Bullets are deterministic simulation entities but **do not deal damage**; damage remains hitscan at fire time. The server still broadcasts only `BulletSpawn`, never bullet positions. Client prediction sets `shoot = false` and applies authoritative spawns, preserving today's behavior.
6. Tick rate stays fixed at 60 Hz. `Config` carries tunables (gravity, speeds, cooldowns), not the tick rate.
7. Cross-architecture determinism is a CI gate: x86_64 and aarch64 must produce byte-identical canonical snapshots for the same input script.

## Intent and motivation

**Why now.** The project has reached 247+ tests and a working authoritative multiplayer loop, but the simulation is split across crates. Adding a feature means editing two or three copies of the same update order, and a divergence is only caught by an e2e test or by playing. Before the next netcode feature, the core needs a boundary that makes divergence impossible by construction.

**Why a pure core.** Prediction correctness depends on the client and server running *the same arithmetic in the same order*. A pure crate with no I/O gives three properties cheaply:

- **Testability** — a headless runner can execute thousands of ticks in CI with no display, socket or sleeping.
- **Determinism** — the only inputs are the previous `World` and the `InputFrame` slice; there is no clock or RNG to leak in.
- **Replaceability** — a renderer swap (macroquad → wgpu) or transport swap (laminar → WebTransport) changes an adapter, not the game.

**Why ports.** The server and client genuinely differ in authority and I/O. The port traits name those differences instead of hiding them behind `cfg` flags: the server's `NetworkTransport` is laminar + peer routing; the client's is laminar + a single server peer; the headless one is an in-memory queue.

**Why "no behavior change" is a constraint, not a goal.** The refactor is large enough to introduce bugs. Locking current behavior with characterization tests before moving logic lets the team separate "did we move it correctly?" from "do we want to change it?". Gameplay changes get their own specs.

## Goals / non-goals

### Goals

- **G1.** Create workspace crate `metroidvania-simulation` (library name `simulation`) containing the former `game` modules plus `World`, `step`, `snapshot`, the port traits, `InputFrame`, `SimulationOutput`, `WorldSnapshot` and the pure prediction/reconciliation helpers.
- **G2.** `simulation` has **zero external dependencies other than** `protocol`, `glam` (with the `serde` feature), `serde` and `thiserror`; it uses only `std` in addition. It must not depend on `macroquad`, `laminar`, `postcard`, `rand`, `tokio`, `crossbeam`, `serde_json`, `log` or `tracing`.
- **G3.** One deterministic `step(world, inputs)` is the only way simulation state advances. The server, client prediction and headless runner all call it.
- **G4.** Define the four ports in `simulation` with object-safe signatures and compile-tested mocks: `NetworkTransport`, `Renderer`, `InputSource`, `TimeSource`.
- **G5.** Make the determinism contract explicit and enforceable: pinned toolchain, restricted f32 operations, sorted iteration, no clock/RNG in the core, canonical snapshot bytes, cross-architecture CI.
- **G6.** Build `metroidvania-server-adapter` (laminar transport, authority loop, input latching, packet mapping) and `metroidvania-client-adapter` (prediction, reconciliation, interpolation, macroquad renderer/input, laminar transport).
- **G7.** Build `metroidvania-headless` with an in-memory transport, a deterministic runner, property/regression tests and the cross-arch digest fixtures.
- **G8.** Migrate non-breaking: every phase ends with `cargo test --workspace` green, and the old binaries keep working until their adapter replaces them.
- **G9.** Update `docs/progress.md`, `docs/lessons.md`, `README.md` and record ADR-0005/ADR-0006 before merge.

### Non-goals (explicitly out of scope)

- **No gameplay, balance, map or entity change.** Speeds, gravity, cooldowns, spawn points, hit rules, room graph and death behavior stay identical.
- **No wire-format change.** `GamePacket` variants, field order and enum variant indices are unchanged. Moving `Direction` between crates must be byte-identical.
- **No tick-rate change.** `TICK_HZ` stays 60; no dynamic tick rate.
- **No new netcode feature.** No rollback for remote players, no full-state network snapshots, no delta compression, no lag compensation, no server-side rewind.
- **No renderer or transport implementation beyond today's**: macroquad and laminar only. The ports exist so a future spec can swap them.
- **No ECS rewrite.** Entities remain plain structs.
- **No dependency upgrades.** Keep `glam 0.27`, `laminar 0.5.0`, `macroquad 0.4.14`; a version bump is a separate change.
- **No removal of the `colision` misspelling** or other historical names.
- **No performance SLO change.** The refactor must not regress the server tick materially; a smoke test guards catastrophic regressions only.

## Determinism guarantees

These are contract terms. "Identical" means **byte-identical canonical `postcard` encoding** of `WorldSnapshot`, not `PartialEq` (which treats `0.0` and `-0.0` as equal and `NaN` as unequal).

| ID | Guarantee | Enforcement |
|----|-----------|-------------|
| **D1** | The simulation is built with Rust **1.85.0**, edition 2024. | `rust-toolchain.toml` pins `1.85.0`; every crate declares `rust-version = "1.85"`; CI uses `1.85.0`. |
| **D2** | A step is exactly one tick of `TICK_DT = 1/60 s`. `step` takes no `dt` and cannot be called with a variable timestep. | Signature; `TICK_DT.to_bits() == 0x3C88_8889` unit test; no `std::time` imports in `simulation`. |
| **D3** | Simulation never reads wall time, a monotonic clock, the filesystem, environment variables, a socket, or a global RNG. | `rg` purity check in CI; review. `TimeSource` is adapter-only and never passed to `step`. |
| **D4** | f32 arithmetic in `simulation` uses only: `+ - * /`, negation, comparisons, `abs`, `min`, `max`, `floor`, `ceil`, `round`, `trunc`, `copysign`, `to_bits`/`from_bits`, `is_finite`/`is_nan`. | CI `rg` bans `sin cos tan asin acos atan atan2 exp ln log powf powi mul_add hypot to_radians to_degrees sqrt` and glam methods `normalize length distance dot angle_between rotate` in `simulation/src`. |
| **D5** | No FMA contraction, no fast-math, no CPU-specific codegen. Rust's default is no contraction; the build must not enable it. | Determinism CI job sets no `RUSTFLAGS`; forbids `target-cpu=native`, `target-feature=+fma`, and `-Z` flags. |
| **D6** | Every iteration that can affect state or output is ordered: ID-keyed state uses `BTreeMap`; vectors are stably sorted by a total key before use; output vectors are sorted by ID. | No `HashMap`/`HashSet` in `simulation/src`; stable `sort_by_key`/`sort_by`; tests permute inputs. |
| **D7** | `InputFrame` has no timestamp. `seq` is metadata for acknowledgement only and must not affect physical state. | Type has no float/time field; test varies only `seq` and compares physical projection. |
| **D8** | `WorldSnapshot` has a canonical encoding: fixed struct field order, sorted `players`/`bullets`, no maps, no platform-dependent values. | Serde derive; `Vec` sorted at construction; `postcard` + FNV-1a digest fixtures. |
| **D9** | Given the same lifecycle calls and the same ordered `InputFrame` stream, `step` produces bitwise-identical snapshots on x86_64 and aarch64. | `headless` digest fixture run on both CI runners; compare artifacts. |
| **D10** | Restoring a `WorldSnapshot` and continuing with the remaining inputs produces the same future as never restoring. | `World::from_snapshot` round-trip test. |

### What is deliberately allowed

- **`f64` in the accumulator and scheduling helpers.** `FixedTimestep` uses `f64` to decide *how many* fixed steps to run. It never feeds a value into `step`, which always uses `TICK_DT`. Scheduling jitter therefore cannot desynchronise simulation state.
- **f32 in the renderer.** Interpolation and drawing happen after `step` and do not feed back into simulation. Renderer math may use glam methods.
- **`Box<dyn Port>` in adapters.** Dynamic dispatch is allowed at the adapter boundary; `step` itself uses no trait objects.

### Zero-dep audit

`cargo tree -p metroidvania-simulation --locked` must show only `protocol`, `glam`, `serde`, `thiserror` and their transitive proc-macro/build dependencies. A denylist check in CI fails on any of:

```
macroquad laminar postcard rand tokio crossbeam serde_json log tracing
```

`simulation/src/lib.rs` starts with `#![forbid(unsafe_code)]`. No `unsafe` is needed for determinism, and forbidding it keeps the audit small.

## Behavior

### Player-visible behavior

None changes. Two players can join, move, jump, shoot, kill and respawn each other, cross doors, see bullets and remote players, and disconnect exactly as today. The GUI's feel (prediction, interpolation, 60 Hz simulation) is unchanged.

The observable differences are developer-facing:

- `game` no longer exists; `simulation` does.
- `protocol` no longer depends on the game crate.
- The server and client binaries are thin wrappers around adapters.
- A headless runner can execute the authoritative simulation in CI.

### Tick semantics

`World.tick` is the number of completed steps. It starts at `0`, increments by one at the end of every `step`, and wraps with `wrapping_add(1)` at `u64::MAX`. `step` simulates the interval ending at the new tick value; `SimulationOutput.tick` and `snapshot(&world).tick` both report the new (post-increment) value. The server's `server_tick` field is this value.

`step` is infallible for a valid `World` and a valid input slice. Adapters validate untrusted values (finite floats, known player IDs) before calling it.

### Exact step pipeline

The phases below are the **single source of truth for update order**. They reproduce the current server tick order; any reordering is a behavior change and requires a new spec.

| Phase | Operation | Ordering | Notes |
|-------|-----------|----------|-------|
| 1 | Tick cooldowns | players ascending ID | `shoot_cooldown = saturating_sub(1)`, `room_change_cooldown = saturating_sub(1)` |
| 2 | Normalize inputs | stable sort by `player_id`; duplicates last-wins; unknown/removed players dropped | No implicit spawn; a frame for an unspawned player is ignored |
| 3 | Player movement | players ascending ID | `Player::update(TICK_DT, level, PlayerInput, &Config)`; `Player::update` ignores `PlayerInput.shoot`; `step` separately queues a shot if cooldown is 0 and sets the cooldown |
| 4 | Room changes | players ascending ID | Only frames with `room: Some(dir)` and cooldown 0; validates the **post-movement** rect with `RoomGraph::can_enter(..., &Config)` (the door trigger reads `Config.door_lead_tolerance_px`); accept teleports and arms cooldown, reject arms cooldown and returns unchanged state; a request while cooldown > 0 is silently dropped (no event) |
| 5 | Shots | shoot requests ascending `player_id` | Hitscan from the post-movement bullet origin; victims ascending ID; wall occlusion; nearest distance wins, strict `<` keeps the lower victim ID on a tie; one death per victim per tick, credited to the lowest shooter ID; assigns `bullet_id` |
| 6 | Hits and respawns | victims ascending ID | `World::respawn_player(victim)` (room `(0,0)`, pos `(100,100)`, vel 0, dir 1, grounded false, victim bullets removed); cooldowns and `last_input_seq` are preserved; adapter must clear its latched input for the victim |
| 7 | Bullets | active bullets ascending `bullet_id` | Advance with `Bullet::update(TICK_DT, level)`; deactivate on wall/out-of-bounds; drop inactive bullets at the end of the tick |
| 8 | Tick increment | — | `tick = tick.wrapping_add(1)` |
| 9 | Output | all vectors sorted by ID | Build `SimulationOutput`; no logging, I/O or formatting |

A bullet-spawn event is emitted for **both** a hit and a miss. On a hit the bullet is not persisted (the event carries the impact X); on a miss it is persisted and advances in phase 7. This preserves today's server behavior, where hitscan damage happens at fire time and the bullet is visual only.

### Input contract

- One `InputFrame` per player per tick is the normal case. Duplicates are tolerated: the **last occurrence in the caller's slice** wins after the stable sort. Step never panics on duplicates.
- The server adapter MUST emit one frame for **every spawned player** every tick (held flags plus that tick's consumed edges). A missing frame freezes that player for the tick; `step` does not synthesize input. The client's local world has one player, so it emits one frame.
- `jump` and `shoot` are **edge** flags: true means "trigger this tick". The adapter is responsible for latching a key press until the next tick and clearing it after the frame is consumed. `step` retains no edge state.
- `move_left`/`move_right` are **held** flags. If both are true, the existing `Player::update` order applies (right sets `vel.x`, then left overwrites it with the opposite sign); this is preserved, not "fixed".
- `room: Some(dir)` is a one-shot request. The adapter clears it after sending; repeating it across ticks hits the cooldown and produces no response.
- `seq` is metadata. It updates `last_input_seq` (using `is_newer_seq`) and appears in `acked_inputs`/`BulletSpawn.seq`, but it MUST NOT affect position, velocity, direction, grounded, room, cooldowns, bullet IDs or hits.
- `player_id` outside the spawned set is ignored with no output.
- Adapters MUST reject non-finite positions and inputs before building a frame. `step` may `debug_assert!` finiteness but must not panic in release.

### Room changes

The server's current `RequestRoomChange`/`RoomChangeResponse` flow is preserved on the wire and moved into the tick:

1. The server adapter receives `RequestRoomChange { id, direction }` and attaches `room: Some(direction)` to that player's next `InputFrame`.
2. `step` resolves it after movement and before shots.
3. It emits `RoomChange { player_id, accepted, room, pos }` in `SimulationOutput.room_changes`.
4. The server adapter sends `RoomChangeResponse` only to that player; other clients learn the new room from the next `PlayerPos`.

Accepting preserves `dir`, cooldowns, `last_input_seq` and bullets; it sets the canonical door entry, zeroes velocity and recomputes `grounded` from the target level. Rejecting mutates nothing except arming the cooldown. A request during cooldown is dropped silently (no event), matching `apply_room_change` returning `None` today.

If a player is killed in the same tick as an accepted room change, the respawn (phase 6 of the pipeline) resets them to `(0,0)` / `(100,100)`, because respawn is the last state-mutating phase. This matches today's out-of-band request followed by `ServerWorld::update`.

### Death and respawn

A `PlayerHit` means "this player was killed and has already been respawned by the time `step` returns". `respawns` lists the same victims in ascending order. The server adapter sends `PlayerDied { id }` for each. If the victim is the local player, the client adapter calls `World::respawn_player`, clears its prediction buffer/latched input and clock-sync/interpolation state, and calls `World::clear_bullets`, matching today's `respawn_local`/`load_current_level` behavior. If the victim is a remote player, the client adapter drops that remote view and its interpolation entry until the next `PlayerPos` arrives.

There is no persistent "dead" state in `World`; death and respawn happen inside one tick, as today. Do not add a death timer in this refactor.

### Bullets

- Bullets are simulation-owned entities with `BulletId` (`u16`), owner, position, velocity and `active`.
- They are cosmetic: they never damage. Hits are resolved by hitscan in phase 5.
- The server broadcasts only `BulletSpawn`; it never sends bullet positions.
- The client applies each accepted `BulletSpawn` to its local `World` via `World::spawn_bullet` (deduplicated by `bullet_id`), then advances them with the same `step`.
- Client prediction frames MUST set `shoot = false` and `room = None`. The real shoot/room intent is sent to the server; local `step` must not invent bullets or room changes that the server did not confirm. This preserves the current server-authoritative bullet/room behavior.
- `next_bullet_id` is `u16` and wraps. On wrap, scan forward for the first ID not currently active; if all 65,536 IDs are active (practically impossible), drop the shot and emit no spawn event. The cooldown still applies.
- Removing a player does not remove their bullets; they expire naturally.

### Client prediction and reconciliation

The existing local-player-only model is preserved:

- The client's local `World` contains the local player only. Remote players are interpolation state in the adapter, never simulated from stale inputs.
- `Prediction::tick` samples an `InputIntent`, assigns the next `seq`, builds an `InputFrame` (with `shoot`/`room` cleared for prediction), calls `step`, stores the movement entry in the 64-slot ring buffer, and sends the real frame.
- On `PlayerPos` for the local player with a newer `last_seq`, the adapter builds a `PlayerCorrection` and calls `simulation::prediction::reconcile`. Reconcile: apply the authoritative room/position/direction, drain acked entries, replay the remaining entries FIFO as `step` calls with `shoot = false`, and return the new `last_acked_seq`.
- A correction is skipped when its player rect is inside a solid tile, matching today's `solid_in_rect` guard. A stale `last_seq` is ignored via `is_newer_seq`.
- Reconciliation is not a full-state rollback. Bullets and room changes remain server-authoritative events applied to the local world.

### Rendering

The client adapter builds a `RenderFrame` from:

- the local player's current snapshot, `alpha` from the accumulator, and the renderer's cached previous local position;
- remote players after tick-based interpolation with `INTERPOLATION_DELAY_TICKS`;
- active bullets from the local world;
- the room whose level must be drawn (`frame.room`): the renderer no longer owns the level matrix, so the frame names the room (spec amendment B1, also recorded in the `RenderFrame` code block).

`Renderer::draw(&RenderFrame)` sees no `World`, no cooldowns, no `seq` and no simulation internals. The renderer owns its own previous-frame state for local lerp. A `NullRenderer` is valid for headless mode. A `Leave { id }` with `id != local` removes the remote view and its interpolation entry, exactly like a remote `PlayerDied`.

### Migration behavior

The refactor is staged so that old and new paths can coexist:

- A phase may **add** a crate or duplicate logic.
- A phase may not **remove** the old path until the new path passes the full workspace suite and the e2e suite.
- Each commit leaves `cargo test --workspace` green. A commit that only creates an unused crate is green; a commit that switches consumers must update all imports and tests in the same commit.

## Data model

### Crate graph

```
protocol/                 (serde only; Direction + GamePacket)
   ▲
simulation/               (protocol, glam[serde], serde, thiserror; pure)
   ▲          ▲                    ▲
server-adapter/  client-adapter/   headless/
   ▲                  ▲                  (simulation + protocol + postcard,
server binary      client binaries       proptest in dev)
```

`headless` does **not** depend on either adapter, so CI never links macroquad or laminar for determinism tests.

### `protocol` (changed)

`protocol` remains the wire crate and becomes the lowest layer:

```rust
// protocol/src/direction.rs (new location; copied verbatim)
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Direction {
    North, // variant index 0
    South, // variant index 1
    East,  // variant index 2
    West,  // variant index 3
}

// protocol/src/lib.rs
pub use direction::Direction;
// GamePacket is unchanged except it now refers to protocol::Direction.
```

`protocol/Cargo.toml` drops `game = { path = "../game" }`. It keeps `serde` and the `postcard` dev-dependency.

During the transition, `game::room_graph` re-exports the type so existing imports do not change:

```rust
pub use protocol::Direction;
```

The variant order, serde derives and field order are load-bearing. A byte-level fixture test (serialize all four variants and a `RequestRoomChange` before/after) must prove the wire bytes are identical.

### `simulation` crate

```
simulation/
  Cargo.toml          # package metroidvania-simulation, lib simulation
  src/
    lib.rs            # #![forbid(unsafe_code)]; re-exports
    config.rs
    types.rs
    rect.rs
    level.rs
    maps.rs
    room_graph.rs
    fixed_timestep.rs
    state_machine.rs  # pure client app lifecycle; not part of step
    traits.rs         # Colisionable + ports
    world.rs          # World, step, snapshot
    input.rs          # InputFrame, InputIntent
    output.rs         # SimulationOutput, events
    snapshot.rs       # WorldSnapshot, PlayerSnapshot, BulletSnapshot
    render.rs         # RenderFrame, PlayerView, BulletView
    prediction.rs     # InputRingBuffer, InputEntry, PlayerCorrection, reconcile
    entities/
      mod.rs
      player.rs
      bullet.rs
      nemesis.rs
```

`simulation/Cargo.toml`:

```toml
[package]
name = "metroidvania-simulation"
version = "0.1.0"
edition = "2024"
rust-version = "1.85"

[lib]
name = "simulation"

[dependencies]
protocol = { path = "../protocol" }
glam = { version = "0.27", features = ["serde"] }
serde = { version = "1.0", features = ["derive"] }
thiserror = "1.0"

[lints]
workspace = true
```

`state_machine.rs` and `fixed_timestep.rs` are pure helpers retained for the client/e2e; they are not part of the deterministic tick contract. `state_machine` may be moved to `client-adapter` later without a behavior change; doing so is not required by this spec.

### IDs, constants and config

```rust
pub type PlayerId = u8;   // server assigns; same range as today
pub type BulletId = u16;  // wire-compatible
pub type RoomCoords = (u8, u8);

pub const TICK_HZ: u32 = 60;
pub const TICK_DT: f32 = 1.0 / 60.0; // bits 0x3C88_8889
pub const TILE_SIZE: f32 = 40.0;
pub const MAP_WIDTH: usize = 20;
pub const MAP_HEIGHT: usize = 12;
```

`PlayerId`/`BulletId` are **aliases**, not newtypes, in this phase. Newtypes would touch every protocol field and adapter map for no determinism benefit; ordering is defined by the underlying integers.

`Config` carries the tunables that `step` reads. Defaults must equal today's constants exactly:

```rust
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    pub gravity: f32,                   // GRAVEDAD = 20.0
    pub jump_force: f32,                // SALTO_FUERZA = -1000.0
    pub move_speed: f32,                // VELOCIDAD = 400.0
    pub bullet_speed: f32,              // BULLET_SPEED = 400.0
    pub shoot_cooldown_ticks: u8,       // 5
    pub room_change_cooldown_ticks: u8, // ROOM_CHANGE_COOLDOWN_TICKS = 6
    pub door_lead_tolerance_px: f32,    // DOOR_LEAD_TOLERANCE_PX = 8.0
}

impl Default for Config { /* values above */ }
```

`TICK_HZ` is **not** a `Config` field: the determinism contract fixes the tick rate. Client-only timing constants (`RENDER_HZ`, `MAX_ACCUMULATED_FRAMES`, `HEADLESS_BUSY_WAIT_MS`, `INTERPOLATION_DELAY_TICKS`, `STALENESS_THRESHOLD_TICKS`, `CONNECT_TIMEOUT_MS`, `DISCONNECT_TIMEOUT_MS`, `ROOM_CHANGE_RETRY_TICKS`) may stay in `simulation::config` during migration but must not be read by `step`; the cleanup phase moves them to the adapters.

### `InputIntent` and `InputFrame`

```rust
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputIntent {
    pub move_left: bool,
    pub move_right: bool,
    pub jump: bool,
    pub shoot: bool,
    pub room: Option<Direction>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq,
         serde::Serialize, serde::Deserialize)]
pub struct InputFrame {
    pub player_id: PlayerId,
    pub seq: u16,
    pub move_left: bool,
    pub move_right: bool,
    pub jump: bool,
    pub shoot: bool,
    pub room: Option<Direction>,
}

impl InputFrame {
    pub fn from_intent(player_id: PlayerId, seq: u16, intent: InputIntent) -> Self;
    pub fn to_player_input(&self) -> PlayerInput; // movement/jump/shoot only
}
```

No float, no timestamp. `InputIntent` is what an `InputSource` samples; the adapter owns identity and sequencing. `PlayerInput` remains the entity-physics input (`move_left`, `move_right`, `jump`, `shoot`).

### `SimulationOutput`

```rust
#[derive(Debug, Clone, PartialEq)]
pub struct SimulationOutput {
    pub tick: u64,
    pub acked_inputs: Vec<InputAck>,     // sorted by player_id
    pub bullet_spawns: Vec<BulletSpawn>, // sorted by bullet_id
    pub player_hits: Vec<PlayerHit>,     // sorted by victim_id
    pub respawns: Vec<PlayerId>,         // sorted
    pub room_changes: Vec<RoomChange>,   // sorted by player_id
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InputAck { pub player_id: PlayerId, pub seq: u16 }

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BulletSpawn {
    pub bullet_id: BulletId,
    pub x: f32,
    pub y: f32,
    pub dir: f32,
    pub owner_id: PlayerId,
    pub seq: u16,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerHit { pub shooter_id: PlayerId, pub victim_id: PlayerId }

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoomChange {
    pub player_id: PlayerId,
    pub accepted: bool,
    pub room: RoomCoords,
    pub pos: (f32, f32),
}
```

These are events for adapters, not snapshots. `SimulationOutput` does not carry full player positions; the server builds `PlayerPos` from `snapshot(&world)`.

### `WorldSnapshot`

The canonical state. It is complete enough to restore a `World` and continue deterministically.

```rust
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorldSnapshot {
    pub tick: u64,
    pub players: Vec<PlayerSnapshot>, // ascending id
    pub bullets: Vec<BulletSnapshot>, // ascending id
    pub next_bullet_id: BulletId,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlayerSnapshot {
    pub id: PlayerId,
    pub pos: Vec2,
    pub vel: Vec2,
    pub w: f32,
    pub h: f32,
    pub dir: f32,
    pub grounded: bool,
    pub room: RoomCoords,
    pub last_input_seq: u16,
    pub shoot_cooldown: u8,
    pub room_change_cooldown: u8,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BulletSnapshot {
    pub id: BulletId,
    pub pos: Vec2,
    pub vel: Vec2,
    pub owner_id: PlayerId,
}
```

`Vec2` is `glam::Vec2` with the `serde` feature. `WorldSnapshot` does not include the static map/levels; `World::from_snapshot(snapshot, config)` rebuilds them from `Map::new()`. For a custom map, use `World::with_map` plus `apply_snapshot`. Only active bullets are kept in the world, so every `BulletSnapshot` represents an active bullet; the transient `active` flag lives on `Bullet` during a tick, not in the snapshot.

`PartialEq` is for convenience/tests; the determinism contract compares canonical bytes. `0.0` and `-0.0` are equal under `PartialEq` but differ in bytes, and `NaN != NaN`.

### `World`

```rust
pub struct World {
    // Private. ID-keyed state is BTreeMap; no HashMap.
    players: BTreeMap<PlayerId, PlayerState>,
    bullets: BTreeMap<BulletId, Bullet>,
    levels: Vec<Vec<Level>>,
    room_graph: RoomGraph,
    config: Config,
    tick: u64,
    next_bullet_id: BulletId,
}

struct PlayerState {
    player: Player,
    room: RoomCoords,
    last_input_seq: u16,
    shoot_cooldown: u8,
    room_change_cooldown: u8,
}

impl World {
    pub fn new(config: Config) -> Self;
    pub fn with_map(map: Map, config: Config) -> Self;

    // Lifecycle (adapter-called, outside step):
    pub fn spawn_player(&mut self, id: PlayerId) -> bool;
    pub fn remove_player(&mut self, id: PlayerId) -> bool;
    pub fn respawn_player(&mut self, id: PlayerId) -> bool;
    pub fn spawn_bullet(&mut self, spawn: &BulletSpawn); // dedupe by id
    pub fn clear_bullets(&mut self);
    pub fn teleport_player(&mut self, id: PlayerId, room: RoomCoords, pos: Vec2);

    // State transfer:
    pub fn snapshot(&self) -> WorldSnapshot;
    pub fn apply_snapshot(&mut self, snapshot: &WorldSnapshot);
    pub fn from_snapshot(snapshot: &WorldSnapshot, config: Config) -> Self;

    // Accessors:
    pub fn tick(&self) -> u64;
    pub fn config(&self) -> &Config;
}
```

`PlayerState` is the existing `Player` plus the per-player cooldowns, room and `last_input_seq` that `ServerWorld` used to store in parallel maps. The separate `coords`/`max_seq`/`shoot_cooldown`/`room_change_cooldown` maps disappear into this struct. `Player` loses its `bullets: Vec<Bullet>` field; bullets are owned by `World` so IDs and iteration are global and ordered. `RoomGraph`'s `can_enter`/`Door::server_trigger` take `&Config` so the door lead tolerance is read from the same tuning bundle; their room-graph tables and canonical entries are unchanged.

`spawn_player` inserts a fresh `PlayerState` from `Player::new(id)`, room `(0,0)`, cooldowns `0`, `last_input_seq = 0`, and returns `false` if the ID already exists. `remove_player` removes the player's `PlayerState`, leaving bullets to expire; returns `false` if absent. `respawn_player` performs the server's current respawn: reset the player to `Player::new(id)`, room `(0,0)`, remove that player's bullets, and preserve cooldowns/`last_input_seq`; it is a no-op returning `false` for an unknown id. `teleport_player` is the force-teleport path used by join and accepted room responses; it is a no-op for an unspawned id, zeroes velocity, recomputes `grounded`, and preserves `dir`, cooldowns, seq and bullets. `clear_bullets` drops all bullets; the client adapter uses it on a local respawn/room load to match today's `load_current_level`. `spawn_bullet` is idempotent by `bullet_id`.

### Entities

```rust
// player.rs — movement only; no bullet spawning, no bullet list.
pub struct Player {
    pub id: u8,
    pub pos: Vec2,
    pub vel: Vec2,
    pub w: f32,
    pub h: f32,
    pub grounded: bool,
    pub dir: f32,
}

impl Player {
    pub fn new(id: u8) -> Self; // pos (100,100), w 30, h 38, dir 1
    /// Movement only. `input.shoot` is ignored here; `step` owns shooting.
    /// `PlayerInput` is `Copy`, so it is passed by value (matching the spec's
    /// phase table; Box 3.2 records the one-line code-block amendment).
    pub fn update(&mut self, dt: f32, level: &Level,
                  input: PlayerInput, config: &Config);
    pub fn reset(&mut self);
}

// bullet.rs — cosmetic projectile.
pub struct Bullet {
    pub id: BulletId,
    pub pos: Vec2,
    pub vel: Vec2,
    pub active: bool,
    pub owner_id: PlayerId,
}

impl Bullet {
    pub fn new(id: BulletId, pos: Vec2, dir: f32, owner_id: PlayerId,
               speed: f32) -> Self;
    pub fn update(&mut self, dt: f32, level: &Level);
    pub fn check_collision<T: Colisionable>(&self, target: &T) -> bool;
}
```

The exact `Player::update` operation order (zero `vel.x`, apply held move, edge jump, update `dir`, gravity, X move/collide, Y move/collide, recompute grounded) is preserved. The only change is that it no longer spawns/updates bullets; the `shoot` branch moves to `step` phase 5.

### Port traits

All traits are object-safe (`Box<dyn Trait>` compiles). Only `NetworkTransport` is `Send`; `Renderer`/`InputSource` stay on the main thread so macroquad types do not need `Send`.

```rust
pub type PeerId = u64; // opaque adapter-defined identity

pub struct InboundPacket {
    pub peer: PeerId,
    pub packet: GamePacket,
}

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("peer is not connected")]
    Disconnected,
    #[error("transport is closed")]
    Closed,
    #[error("transport I/O error: {0}")]
    Io(String),
}

pub trait NetworkTransport: Send {
    fn send(&mut self, peer: PeerId, packet: &GamePacket)
        -> Result<(), TransportError>;
    fn recv(&mut self) -> Option<InboundPacket>;
    fn peers(&self) -> &[PeerId];
    fn broadcast(&mut self, packet: &GamePacket) -> Result<(), TransportError>;
}

pub trait Renderer {
    fn draw(&mut self, frame: &RenderFrame);
}

pub trait InputSource {
    fn sample(&mut self) -> InputIntent;
}

pub trait TimeSource: Send + Sync {
    /// Wall-clock milliseconds since the UNIX epoch (used for server_time_ms
    /// and clock offset). Not read by `step`.
    fn now_ms(&self) -> u64;
    /// Production MUST return `TICK_DT`. Tests may return another value to
    /// drive the accumulator, but `step` never reads it.
    fn tick_dt(&self) -> f32;
}
```

`NetworkTransport` is peer-aware because the server must send `JoinResponse` and `RoomChangeResponse` to one peer and broadcast state to all. A transport that only exposes `send(packet)` cannot express that. `broadcast` is a required method (not a default) so the in-memory and laminar implementations can avoid a per-tick `Vec` allocation.

`RenderFrame` is the renderer boundary:

```rust
#[derive(Debug, Clone, PartialEq)]
pub struct RenderFrame {
    pub tick: u64,
    pub local_player: Option<PlayerView>, // current tick; renderer lerps with alpha
    pub remote_players: Vec<PlayerView>,  // already interpolated; ascending id
    pub bullets: Vec<BulletView>,         // active; ascending id
    pub alpha: f32,                       // [0, 1) for local interpolation
    /// SPEC AMENDMENT (B1): the room whose level the renderer must draw.
    /// Today `client::World::draw` indexes `levels_matrix[current_coords]`; the
    /// renderer no longer owns that state, so the frame must name the room.
    pub room: RoomCoords,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerView { pub id: PlayerId, pub pos: Vec2, pub w: f32, pub h: f32, pub dir: f32 }

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BulletView { pub id: BulletId, pub pos: Vec2, pub w: f32, pub h: f32, pub dir: f32 }
```

### Simulation API

```rust
pub fn step(world: &mut World, inputs: &[InputFrame]) -> SimulationOutput;
pub fn snapshot(world: &World) -> WorldSnapshot;
```

`step` is a free function (a method `World::step` may delegate). It is the only state-advancing entry point. `snapshot` is a read-only projection.

### Prediction module (pure)

```rust
pub struct InputEntry {
    pub seq: u16,
    pub move_left: bool,
    pub move_right: bool,
    pub jump: bool,
    // shoot is intentionally absent: bullets are never re-spawned on replay.
}

pub struct InputRingBuffer { /* [Option<InputEntry>; 64], head, len */ }

impl InputRingBuffer {
    pub fn new() -> Self;
    pub fn push(&mut self, entry: InputEntry);
    pub fn drain_acknowledged(&mut self, last_seq: u16);
    pub fn replay_order(&self) -> impl Iterator<Item = &InputEntry>;
    pub fn is_empty(&self) -> bool;
    pub fn len(&self) -> usize;
}

pub struct PlayerCorrection {
    pub player_id: PlayerId,
    pub room: RoomCoords,
    pub pos: Vec2,
    pub dir: f32,
    pub last_acked_seq: u16,
}

pub fn reconcile(
    world: &mut World,
    buffer: &mut InputRingBuffer,
    last_acked_seq: &mut u16,
    correction: &PlayerCorrection,
) -> u16;
```

`reconcile` preserves today's `client/src/network/prediction.rs::reconcile` semantics:

1. Return unchanged if `!is_newer_seq(correction.last_acked_seq, *last_acked_seq)`.
2. Update `*last_acked_seq`.
3. Apply the room/position/direction correction (skip if the corrected rect is solid in the target level).
4. `drain_acknowledged`.
5. For every remaining entry FIFO, call `step(world, &[frame])` with `shoot = false`, `room = None`; discard outputs.
6. Return `*last_acked_seq`.

`is_newer_seq` moves from `game::lib` to `simulation::lib` with its tests unchanged.

### Adapters (public API)

`metroidvania-server-adapter` (lib `server_adapter`):

```rust
pub struct ServerAdapter { /* world, transport, clock, per-player input latch */ }

impl ServerAdapter {
    pub fn new(config: Config, transport: Box<dyn NetworkTransport>,
               clock: Box<dyn TimeSource>) -> Self;
    pub fn run(self) -> !;
    pub fn tick_once(&mut self) -> Result<(), TransportError>; // testable
}

pub struct LaminarTransport { /* laminar::Socket + peer map */ }
impl NetworkTransport for LaminarTransport { /* ... */ }

pub struct InputAccumulator { /* latest-wins held, OR edges, max seq */ }
```

`InputAccumulator` owns what `ServerWorld::apply_input`/`pending` does today: held flags overwrite, `jump`/`shoot` OR-latch until consumed, `max_seq` via `is_newer_seq`, and reset on respawn/remove. `tick_once` drains packets, builds one `InputFrame` per player, calls `step`, maps `SimulationOutput` to packets, and emits them; `run` owns the accumulator loop and pacing (sleep/busy-wait).

`metroidvania-client-adapter` (lib `client_adapter`):

```rust
pub struct ClientAdapter { /* prediction, renderer, input, transport, clock,
                             remote interpolation */ }

impl ClientAdapter {
    pub fn new(
        transport: Box<dyn NetworkTransport>,
        renderer: Box<dyn Renderer>,
        input: Box<dyn InputSource>,
        clock: Box<dyn TimeSource>,
    ) -> Self;
    /// Called on JoinResponse: spawns the local player and starts the local World.
    pub fn set_player_id(&mut self, id: PlayerId, room: RoomCoords, pos: Vec2);
    pub fn run(self);
    pub fn tick_once(&mut self); // testable
}

pub struct Prediction { /* local World + InputRingBuffer + last_acked_seq */ }

impl Prediction {
    pub fn new(config: Config, player_id: PlayerId) -> Self;
    /// Samples an intent, assigns the next seq, predicts locally with
    /// shoot/room cleared, stores the movement entry, and returns the real
    /// frame (for the server) plus the prediction output.
    pub fn tick(&mut self, intent: InputIntent) -> (InputFrame, SimulationOutput);
    pub fn reconcile(&mut self, correction: &PlayerCorrection);
}
pub struct MacroquadRenderer { /* camera, assets, previous local view */ }
impl Renderer for MacroquadRenderer { /* ... */ }
pub struct MacroquadInput { /* key state; seq assigned by adapter */ }
impl InputSource for MacroquadInput { /* ... */ }
```

`metroidvania-headless` (lib `headless`):

```rust
pub struct InMemoryTransport { /* per-peer queues */ }
impl NetworkTransport for InMemoryTransport { /* ... */ }

pub struct DeterministicRunner { /* World + InMemoryTransport */ }

impl DeterministicRunner {
    pub fn new() -> Self;
    pub fn step(&mut self, inputs: &[InputFrame]) -> SimulationOutput;
    pub fn snapshot(&self) -> WorldSnapshot;
    pub fn canonical_bytes(&self) -> Vec<u8>; // postcard::to_allocvec
    pub fn digest(&self) -> u64;              // FNV-1a 64 over canonical bytes
}
```

`headless` depends on `postcard` (normal dependency) and `proptest` (dev-dependency only). It must not depend on `macroquad` or `laminar`.

### Canonical bytes and digest

`WorldSnapshot` is encoded with `postcard` (little-endian, fixed field order). `canonical_bytes` is `postcard::to_allocvec(&snapshot).expect(...)`; the encode is infallible for this type. `digest` is FNV-1a 64:

```
offset basis = 0xcbf29ce484222325
prime        = 0x100000001b3
```

The digest is a regression/CI aid, not a security hash. Cross-arch comparison uses both the full bytes for fixture snapshots and per-tick digests for long traces.

### Removed / moved modules

- `game/` is deleted after `simulation` replaces it. `game/src/config.rs` → `simulation/src/config.rs`, etc.
- `server/src/world.rs` logic splits: `ServerWorld::update` → `World`/`step`; `apply_input`/`pending`/`max_seq` → `server_adapter::InputAccumulator`; `apply_room_change`/`force_teleport` → `World` lifecycle + `step` phase 4.
- `client/src/world/game.rs` splitting: simulation state → `World`; prediction buffer/reconcile → `simulation::prediction`; macroquad draw/input → renderer/input impls; interpolation → `client_adapter::interpolation`.
- `client/src/network/prediction.rs` → `simulation::prediction`.
- `protocol`'s `game` import → `protocol::Direction`.

## Network (if any)

**The wire format does not change.** The only protocol-level change is the location of `Direction` and the removal of `protocol`'s dependency on the game crate.

| Concern | Before | After |
|---------|--------|-------|
| `Direction` definition | `game::room_graph::Direction` | `protocol::Direction`; re-exported at `simulation::room_graph::Direction` |
| `protocol` dependency | `game` | none (only `serde`) |
| `GamePacket` variants | 9 variants, indices as today | identical, identical order |
| `Direction` variant order | N/S/E/W = 0/1/2/3 | identical |
| Packets added/removed | — | none |
| Reliable/unreliable channels | unchanged | unchanged |

Adapter mapping (no new packets):

| Packet | Direction | Adapter mapping |
|--------|-----------|-----------------|
| `JoinRequest` | C→S | Server assigns ID, `World::spawn_player`, `JoinResponse` |
| `JoinResponse` | S→C | Client stores ID, spawns local `World` |
| `PlayerInput` | C→S | `InputAccumulator` latches; next tick builds `InputFrame` |
| `PlayerPos` | S→C broadcast | Server builds from `snapshot`; client uses local player's for reconciliation, remote for interpolation |
| `RequestRoomChange` | C→S | Attached to the player's next `InputFrame.room` |
| `RoomChangeResponse` | S→C one peer | From `SimulationOutput.room_changes`; client applies via `teleport_player` |
| `BulletSpawn` | S→C broadcast | From `SimulationOutput.bullet_spawns`; client applies via `spawn_bullet` |
| `PlayerDied` | S→C broadcast | From `SimulationOutput.player_hits`/`respawns` |
| `Leave` | C→S and S→C broadcast | C→S when a client quits: `World::remove_player`, adapter drops input state. S→C when the server processes an inbound `Leave` or notices a peer time out: every remaining client drops that remote view and its interpolation entry |

`server_tick` remains `World::tick()`; `server_time_ms` remains `TimeSource::now_ms()`. No full-state snapshots are sent. The existing `PlayerPos.last_seq` continues to mean "highest input seq applied for this player", sourced from `PlayerSnapshot.last_input_seq` (the `acked_inputs` event is the immediate per-tick acknowledgement and carries the same value when the player supplied a frame that tick).

**Byte-level compatibility test.** Before changing `Direction`, serialize `Direction::North/South/East/West` and `GamePacket::RequestRoomChange { id: 7, direction: Direction::East }` with postcard and record the bytes. After the move, the same bytes must be produced. This test is part of the protocol crate and must fail if the enum is reordered.

## Migration phases

Every phase is a sequence of commits on `refactor/370-architecture-refactor`, branched from `dev`. Each phase has a gate; a phase is not done until the gate is green.

### Phase 0 — Protocol layering fix

**Work.** Move `Direction` to `protocol`; drop `game` from `protocol`; add `protocol = { path = "../protocol" }` temporarily and re-export `pub use protocol::Direction;` in `game::room_graph` (and later `simulation::room_graph`); update `protocol/tests/round_trip.rs` to import `protocol::Direction`; add the byte-fixture test.

**Why first.** `protocol → game` plus `simulation → protocol` would be a cycle. The wire crate must be the bottom of the graph.

**Gate.** `cargo test --workspace` green; byte fixture identical.

### Phase 1 — Create `simulation` alongside `game`

**Work.** Copy `game` modules into `simulation`, add the manifest with only the allowed dependencies, add `#![forbid(unsafe_code)]`, add `World`/`step` type skeletons if needed to compile, add the workspace member. Keep `game` and all consumers untouched. Add the purity/denylist CI checks.

**Gate.** `cargo build -p metroidvania-simulation`, `cargo test -p metroidvania-simulation`, `cargo test --workspace`, zero-dep audit green.

### Phase 2 — Ports and value types

**Work.** Add `InputIntent`, `InputFrame`, `SimulationOutput`/events, `WorldSnapshot`/views, `Config`, `RenderFrame`, the four port traits, `TransportError`, `InboundPacket`, `PeerId`. Add compile-only mock tests and serde round-trip tests.

**Gate.** `cargo test -p metroidvania-simulation`; object-safety compile tests; no consumer changes yet.

### Phase 3 — `World` and `step`

**Work.** Move the server tick order and the player physics into `World`/`step`; move `is_newer_seq`; split bullets out of `Player`; add lifecycle methods; update `e2e` imports from `game` to `simulation`. Add characterization tests that record today's server/client behavior *before* deleting the old path.

**Sub-gates.**

3a. `step` exists and passes determinism/parity tests; old `ServerWorld` and client `World` still run the game.

3b. `server` uses `World`/`step` through a temporary in-crate adapter; old `ServerWorld::update` is removed or delegates; workspace and e2e green.

3c. `client` prediction uses `simulation::prediction`; old `network/prediction.rs` is removed; workspace and e2e green.

**Gate.** 10,000-tick determinism test, permutation test, replay round-trip, parity fixtures, `cargo test --workspace`.

### Phase 4 — `server-adapter`

**Work.** Create the crate: `LaminarTransport`, `InputAccumulator`, `ServerAdapter`/authority loop, `StdTimeSource`, packet mapping. Make `server/src/main.rs` a thin delegate. Remove the old server tick once e2e passes.

**Gate.** e2e connect/move/shoot/room-change/death/disconnect green; workspace green; server binary still starts.

### Phase 5 — `client-adapter`

**Work.** Create the crate: `Prediction`, `reconcile` wiring, `Interpolation`, `MacroquadRenderer`, `MacroquadInput`, `LaminarTransport`, `ClientAdapter`. Make `client/src/main.rs` and `main_headless.rs` thin delegates. Remove old `world/game.rs`/`network` simulation logic once e2e and the headless client pass.

**Gate.** e2e green; windowless/headless client behavior unchanged (with the known Xvfb caveat from spec 300); manual GUI checklist (join, move, jump, shoot, hit, respawn, door, disconnect) passes.

### Phase 6 — `headless` and cross-arch CI

**Work.** Create the crate with `InMemoryTransport`, `DeterministicRunner`, property tests, regression fixtures, digest helpers. Add the CI determinism matrix (x86_64 + aarch64) and the artifact compare job.

**Gate.** CI determinism job green on both architectures; digests identical; property tests green.

### Phase 7 — Cleanup and docs

**Work.** Delete `game/`; delete duplicated server/client modules; ensure binaries are thin; move client-only config constants out of `simulation` if still there; run `cargo fmt`/`clippy`/`test`; update `README.md`, `docs/progress.md`, `docs/lessons.md`; set this spec to `implemented`; write ADR-0005/0006/0007.

**Gate.** `cargo test --workspace --locked`, `cargo clippy --all-targets --workspace -- -D warnings`, `cargo fmt --check --all`; zero-dep audit; no dead code; no `game` references.

## Test strategy

| Layer | What is tested | Where |
|-------|----------------|-------|
| Existing unit | types, maps, level collision, room graph, entities, protocol round-trip | moved to `simulation`/`protocol`; unchanged assertions |
| Determinism | same inputs → same bytes; permutation invariance; duplicate/unknown inputs; seq-only variation; tick/bullet wrap; NaN/finite | `simulation/tests/determinism.rs` |
| Replay | `snapshot` → `from_snapshot` → continue = no restore | `simulation/tests/replay.rs` |
| Prediction | ring buffer wraparound/drain; reconcile convergence; stale/ack/no-ack; solid-rect guard | `simulation/tests/prediction.rs` |
| Ports | object safety; mock transport/renderer/input/time; transport swap | `simulation/tests/ports.rs` |
| Characterization | old server/client fixtures for move/jump/wall/shoot-miss/shoot-hit/death/room/cooldown | `simulation/tests/parity.rs` (fixtures recorded before deletion) |
| Property | proptest input sequences; same inputs, shuffled order, replay | `headless/tests/property_tests.rs` |
| Headless regression | scripted scenarios with digest fixtures | `headless/tests/regression_tests.rs` |
| Cross-arch | digest fixture on x86_64 and aarch64 | `headless/tests/cross_arch.rs` + CI |
| e2e | join/move/shoot/room/death/disconnect | existing `e2e/` suite |
| Perf smoke | 50 players × 600 ticks; report p95, hard ceiling | `headless/tests/perf_smoke.rs` (release) |

BDD (cucumber) is not required for the refactor itself because no player-visible behavior changes; the existing e2e suite is the behavioral regression net. If a new BDD scenario is added, it should be for "room change accepted/rejected" and "shot kills and respawns", both already covered by unit/parity tests.

### Characterization fixtures

Before deleting `ServerWorld::update`/client `World`, record at least these scenarios as byte fixtures (input script + expected post-tick snapshot/output):

1. Move right on flat ground for 60 ticks.
2. Move left into a wall; no penetration.
3. Jump while grounded; gravity arc.
4. Shoot and miss; bullet spawn at origin, persists.
5. Shoot and hit; `BulletSpawn` at impact X, `PlayerHit`, victim respawn.
6. Two shooters hit the same victim in one tick; lowest shooter ID credited.
7. Room change accepted; canonical entry, cooldown armed.
8. Room change rejected; unchanged state, cooldown armed.
9. Cooldown suppresses a second room request (no event).
10. Disconnect leaves no dangling state.

## Acceptance criteria

| ID | Criterion |
|----|-----------|
| AC-1 | `game/` deleted; `simulation` crate exists with all former `game` modules |
| AC-2 | `cargo tree -p metroidvania-simulation --locked -e normal` shows only `protocol`, `glam`, `serde`, `thiserror` |
| AC-3 | `cargo test -p metroidvania-simulation` passes; all former `game` tests move and pass |
| AC-3b | `cargo tree -p metroidvania-simulation --locked` denylist check passes (no `macroquad`, `laminar`, `postcard`, `rand`, `tokio`, `crossbeam`, `serde_json`, `log`, `tracing`) |
| AC-4 | `protocol` no longer depends on `game`; `Direction` moved to `protocol` |
| AC-5 | Byte fixture: `Direction` and `RequestRoomChange` serialize to identical bytes before/after move |
| AC-6 | `simulation/src/lib.rs` begins with `#![forbid(unsafe_code)]` |
| AC-7 | `simulation` uses only `BTreeMap` for ID-keyed state; no `HashMap`/`HashSet` |
| AC-8 | `step(world, inputs)` is the only state-advancing function; signature matches spec |
| AC-9 | `step` takes no `dt`; `TICK_DT` bits `0x3C88_8889` unit test passes |
| AC-10 | 10,000-tick determinism test: same inputs → identical canonical bytes |
| AC-11 | Permutation test: shuffled input slice produces identical canonical bytes |
| AC-12 | Duplicate frames: last-wins semantics verified |
| AC-13 | Unknown player IDs in input slice are ignored |
| AC-14 | Seq-only variation leaves physics identical |
| AC-15 | `TICK_DT` bits test passes |
| AC-16 | `step` signature test passes |
| AC-17 | Tick wrap (`u64::MAX`) produces no panic |
| AC-18 | Bullet ID wrap (`u16::MAX`) finds free ID |
| AC-19 | All floats finite after 10,000 ticks |
| AC-20 | `SimulationOutput` has no `player_positions` field |
| AC-21 | `WorldSnapshot` round-trip (`from_snapshot` + `apply_snapshot`) produces identical future |
| AC-22 | All output vectors sorted by ID |
| AC-23 | `NetworkTransport` object-safe; mock compiles; `send`/`recv`/`peers`/`broadcast` |
| AC-24 | `Renderer` object-safe; `draw(&RenderFrame)`; no `Send` bound |
| AC-25 | `InputSource` returns `InputIntent` (no `player_id`/`seq`) |
| AC-26 | `Renderer` sees only `RenderFrame` (no cooldowns/seq/World internals) |
| AC-27 | `TimeSource` never read by `step`; `tick_dt()` production returns `TICK_DT` |
| AC-28 | `WorldSnapshot` postcard round-trip passes |
| AC-29 | Existing unit tests (maps, level, collision, room graph, entities, protocol) pass in new locations |
| AC-30 | Parity fixtures recorded from `ServerWorld` match `step` output (transition tick bounded) |
| AC-31 | All e2e tests pass: join, move, jump, shoot, room, death, disconnect |
| AC-32 | Perf smoke: 50 players × 600 ticks; p95 reported; hard ceiling 10s |
| AC-33 | Manual GUI checklist passes (join, move, jump, shoot, hit, respawn, door, disconnect) |
| AC-34 | Server binary starts, accepts connections, broadcasts state |
| AC-35 | Prediction/reconciliation: ring buffer wrap, drain, convergence, solid-rect guard |
| AC-36 | `NullRenderer` compiles and runs (headless mode) |
| AC-37 | Transport swap test: `ServerAdapter` + `InMemoryTransport` join/input/broadcast cycle works |
| AC-38 | Headless client CLI/stdout contract preserved (`--duration`, `--server`, `RUSTVANIA_PACKET_LOG`, ticks line) |
| AC-39 | CI `quality` job uses `dtolnay/rust-toolchain@1.85.0` and `cargo test --workspace --locked` |
| AC-40 | `rust-toolchain.toml` pins `1.85.0`; all crates declare `rust-version = "1.85"` |
| AC-41 | CI determinism job runs on `ubuntu-24.04` and `ubuntu-24.04-arm`; artifacts byte-identical |
| AC-42 | CI determinism job sets no `RUSTFLAGS`; forbids `target-cpu=native`, `target-feature=+fma` |
| AC-43 | ADR-0005 (no serialization backend), ADR-0006 (f32 determinism), ADR-0007 (layering/ports) recorded with `Status: Accepted` |
| AC-44 | `docs/progress.md`, `docs/lessons.md`, `README.md` updated |
| AC-45 | Spec status set to `implemented` |

## Migration phases

See "Migration phases" section above for the 7-phase breakdown with gates.

## Test strategy

See "Test strategy" section above for the layer/what/where table and characterization fixtures.

## Open questions

1. `apply_snapshot` replaces the whole dynamic state (players, bullets, tick, `next_bullet_id`). `World` exposes no `players_mut`.
2. `headless::DeterministicRunner::new()` starts with no players; staging uses the additive `with_players`/`world_mut` helpers.
3. Adapters expose additive hooks not present in the spec's adapter signatures (e.g., `ServerAdapter::world_mut`, `ClientAdapter::poll`).
4. **AC-2 audit uses `-e normal` with `postcard` dev-dep.** **Resolved by ADR-0005: move round-trip tests to `headless`/`protocol`; remove `postcard` from `simulation` dev-deps.**
5. AC-30 is met by a formatted dump + digests, not raw bytes. The fixtures are **not re-recorded**; `recorded_from` is metadata only.
6. `RenderFrame` gains `room: RoomCoords` (spec amendment B1). **Owner confirmed.**
7. Bullet level fallback = lowest-id player's room; `client/src/app.rs` retained as shell. **Owner confirmed both.**
8. `PacketIO` lives in `client-adapter/src/ports.rs` with `: Send` bound. `client` re-exports via one-line shim.
9. `App` port factories: `App::new` (windowless) + `App::with_ports` (GUI). **Owner confirmed: keep both.**
10. `Leave` is bidirectional (C→S and S→C broadcast). **Spec amended in Box 6.4.**
11. e2e joins for real: `connect_client` sends `JoinRequest`, ticks authority, reads assigned id.
12. `ClientAdapter::world()/world_mut()` return `Option` (pre-join = `None`).
13. `multiplayer.rs` c3/c6 hooks + c6 strengthened: `has_remote_player(id) && remote_room(id) != Some(local_room)`. **Owner confirmed.**
14. Out-of-range room fallback = legacy `unwrap_or(&levels[0][0])` in `World::level` and `level_at` helper. **Recorded in Open Questions #14.**

---

This spec captures the complete architecture refactor as defined in the approved plan (revision 7).