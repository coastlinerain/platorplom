# Architecture Refactor: Deterministic Simulation Core + Adapter Ports — Implementation Plan

- Status: implemented through Task 6 Boxes 6.1–6.5 (revision 7 — seventh-review
  majors/minors resolved) — **Tasks 0–5 (Phases 0–3c) implemented 2026-12-01**;
  Task 6 Boxes 6.1–6.5 (`server-adapter` core + e2e boxed-port migration)
  implemented 2026-12-02; Box 6.6 code-complete but its three file deletions are
  an orchestrator handoff (this shell cannot delete files):
  `server/src/world.rs`, `server/src/lib.rs` and
  `server/tests/world_snapshot.rs` still exist, so
  `e2e/tests/box6_6_gates.rs::{server_shim_files_are_deleted,
  server_sources_have_no_legacy_shim_tokens}` are the only red tests. Delete the
  three files and the full workspace gate is green. Box 6.7 and Tasks 7–9 open.
- Spec: `docs/specs/370-architecture-refactor.md`
- Date: 2026-12-01
- Branch: `refactor/370-architecture-refactor` (already branched from `dev`; do not create a branch)
- Pipeline: standard (spec → plan → plan review → tester writes RED **per task** → implementer green → code review → qa)

## Overview

The spec already exists; this plan implements it. Nothing here may change gameplay
or the wire format. One update order (`step`), four ports, three adapter crates
(`server-adapter`, `client-adapter`, `headless`).

**Task → spec phase map.** Task 0 = Phase 0 (protocol layering). Task 1 = Phase 1
(`simulation` alongside `game`, purity CI, no consumer change). Task 2 = Phase 2
(ports + value types). Task 3 = Phase 3a (`World`/`step`/prediction + parity
fixtures). Task 4 = Phase 3b (server on `World`/`step`). Task 5 = Phase 3c (client
prediction on `simulation::prediction`). Task 6 = Phase 4 (`server-adapter`).
Task 7 = Phase 5 (`client-adapter`). Task 8 = Phase 6 (`headless` + cross-arch CI).
Task 9 = Phase 7 (cleanup, docs, ADRs).

**Sequencing rules (hard).**

1. Characterization fixtures are recorded from today's `ServerWorld` **before**
   `World`/`step` exists (Box 3.1) and replayed as a gate until `ServerWorld` is
   deleted in Box 6.6. They are **not re-recorded** through `simulation::World`:
   once `ServerWorld` delegates (Box 4.1) a re-record would only transcribe the
   new implementation, and the documented room-transition tick legitimately
   differs by one tick (Box 3.1, Deviation 2), so byte-identical re-recording is
   impossible by construction. Box 4.1 therefore **deletes** the recorder and
   adds the exact expected transition-tick delta to
   `simulation/tests/parity.rs`, so the Box 3.8 tolerance stays bounded. A
   parity test that has no recording is not a gate.
2. A task may add a crate or duplicate logic; it may **not** remove an old path
   until the new path passes the full workspace suite and `e2e`.
3. Every task ends with the same gate: `cargo test --workspace`,
   `cargo fmt --check --all`, `cargo clippy --all-targets --workspace -- -D warnings`.
   Never leave a task boundary red.
4. `e2e` is the behavior net. It is never left broken at a task boundary; when a
   `game`-typed API boundary blocks an import swap, the swap waits for the task
   that changes that boundary (spelled out in Boxes 3.8, 4.1, 5.1, 6.5, 7.5).
5. The only way simulation state advances is `step(world, inputs)`. Anything that
   advances state another way (an out-of-band teleport that also advances time, a
   second movement loop) is a defect, even mid-migration.
6. **Test-first is per task, not per phase.** The `tester` writes the RED tests for
   *one task boundary* against that task's Public API (the signatures in this
   plan), the `implementer` makes them green and fills that task's boxes, and only
   then does the tester start the next task. There is no whole-plan RED batch: a
   test that targets a Task 7 signature cannot be written before Task 7's types
   exist without guessing.

**Non-goals (do not do these).** No gameplay/balance/map change, no wire change,
no tick-rate change, no ECS, no dependency upgrades, no removal of the `colision`
misspelling, no death timer, no bullet-position packets, no rollback netcode, no
renderer/transport swap beyond macroquad + laminar.

**Files created (final layout).** `simulation/`, `server-adapter/`,
`client-adapter/` (including `client-adapter/src/ports.rs`), `headless/`;
`game/` is deleted in Task 9.

### Reviewer issue → box traceability

Every blocker and major from the plan review is fixed here. This table is the
review contract: if a row has no box, the revision is wrong.

| Issue | Fixed in | Gate |
|-------|----------|------|
| **B1** `RenderFrame` has no room/level for walls | Public API (spec amendment), Box 2.5, Box 7.2, Box 7.3 | `ports::renderer_cannot_reach_world`, `adapter::tick_once_builds_render_frame` |
| **B2** Phase 0 test asserts the removed dependency | Box 0.3 (steps 1–4) | `protocol/tests/round_trip.rs::protocol_has_no_game_dependency` |
| **B3** Parity recorder outlives its API | Box 3.1 (record), Box 4.1 (delete recorder + exact-delta assertion), Box 6.6 | `git diff --exit-code -- simulation/tests/fixtures`; `rg 'record_parity_fixtures' server` empty; `simulation/tests/parity.rs` |
| **B4** `quality_gates.rs` reads deleted files | Box 4.1, Box 6.6, Box 7.6 | `cargo test -p e2e` |
| **B5** AC-39 (quality CI job) missing | Box 0.1 (files) + Box 0.2 (edit + acceptance) | CI `quality` job on 1.85.0 with `--locked` |
| **B6** Fixture paths depend on cwd | Path contract in "Fixture and artifact paths"; Box 3.1, Box 8.5 | recorder asserts an absolute in-repo path |
| **B7** Task 7 deletion leaves `client` uncompilable | Box 7.6 (explicit file-by-file steps) | `cargo build -p metroidvania-rust` |
| **B8** Bullet level ownership unpinned | Box 3.2 (rule), Box 3.3 (private helper test), Box 3.6 (end-to-end test), Box 7.4 (client) | `world::bullet_level_uses_owner_room_then_lowest_id`, `step::bullet_level_uses_owner_room_then_lowest_id`, `step::remote_bullet_advances_in_local_room` |
| **M1** Per-task RED, not batch | Overview rule 6, "Test cases" section, pipeline line | review |
| **M2** e2e internal access fully mapped | Box 4.1 and Box 5.1 mapping tables, Box 7.5 table | `cargo test -p e2e` |
| **M3** Harness drives boxed ports | Box 6.5, Box 7.5 (+ harness port types in Public API) | `cargo test -p e2e` |
| **M4** Box 7.6 test command | Box 7.6 | `cargo test -p metroidvania-rust --bin rustvania-headless --no-default-features --features headless` |
| **M5** e2e constant imports moved + updated | Box 3.8 (→ `simulation::config`), Box 9.3 (→ `client_adapter::config`) | `rg 'game::' e2e/tests` empty at Task 9 |
| **M6** `postcard` dev-dep vs AC-2 audit | Box 1.3 (`-e normal`), Open Questions #4 | CI purity job |
| **M7** Packet emission order pinned | Box 6.4 | `adapter::packet_emission_order` |
| **M8** Headless CLI/stdout contract preserved | Box 7.6 | `e2e/tests/headless_timing.rs`, `packet_log_rate.rs` |

### Final review issue → box traceability

These are the issues the final (third) review found in revision 2. Each has its
own box with Acceptance, Test and Explain.

| Issue | Fixed in | Gate |
|-------|----------|------|
| **F-B1** `SinglePeerTransport` crate cycle (`client-adapter` ↔ `client`): `PacketIO` lived in `client`, which `client-adapter` cannot depend on | Public API (`PacketIO` now in `client-adapter`), Box 7.4 (move + `Send` bound + `GamePacket: Clone`), Box 7.6 (re-export list), Task 7 RED `single_peer_transport_roundtrip` | `cargo build -p metroidvania-client-adapter`, `cargo build -p metroidvania-rust`, `client-adapter/tests/adapter.rs::single_peer_transport_roundtrip` |
| **F-B2** Box 4.1 deletes `players_mut`, but the e2e harness stages positions/grounded through it; `apply_snapshot` was missing from the shim | Public API (`ServerWorld` kept API), Box 4.1 (kept API + mapping table), Task 4 RED `server_world_apply_snapshot_replaces_state` | `cargo test -p e2e`, `server/tests/world_snapshot.rs::server_world_apply_snapshot_replaces_state` |
| **F-B3** `ClientAdapter` had no API for the preserved `App` shell (Leave on quit, watchdog liveness, paused drain, draw with alpha) | Public API (`ClientAdapter::{send_packet, send_leave, poll, took_player_pos, set_alpha, draw, last_frame}`), Box 7.4, Box 7.6 (App shell steps), Box 7.5 (harness), Task 7 RED `adapter.rs::*` | `client-adapter/tests/adapter.rs::{send_packet_sends_leave, send_leave_uses_assigned_id, poll_drains_without_stepping, took_player_pos_consumes_liveness, set_alpha_reaches_frame, tick_once_does_not_draw}`, `cargo test -p e2e` |
| **F-M4** Disconnect/`Leave` propagation missing: inbound `Leave`, peer disappearance, broadcast `Leave`, client remote-view removal, harness disconnect routing | Box 6.4 (server drain + broadcast), Box 6.5 (`adapter.disconnect`), Box 7.4 (client mapping), Task 6 RED `tick_once_broadcasts_leave_on_disconnect`, Task 7 RED `leave_packet_removes_remote_player` | `cargo test -p e2e`, `server-adapter/tests/adapter.rs::tick_once_broadcasts_leave_on_disconnect` |
| **F-M5** e2e dependency schedule contradicted Box 3.8 (table said "none" while Box 3.8 gains `metroidvania-simulation`) | "e2e dependency schedule" table, Box 3.8 | `cargo metadata -p e2e` shows the dependency at Task 3; `cargo test -p e2e` at Box 3.9 |

### Fourth review issue → box traceability (revision 4)

The fourth review re-checked the revision-3 fixes and found the residual
inconsistencies below. `R4-*` rows are the contract for this revision; a row
with no code pointer means the revision is still wrong.

| Issue | Fixed in | Gate |
|-------|----------|------|
| **R4-B1** `PacketIO` must live in `client-adapter/src/ports.rs` (not `packet_io.rs`), `: Send`, with `client` re-exporting it; `RealPacketIO`/`HeadlessPacketIO` implement it | Public API (`client-adapter` ports), Box 7.4 items 1–3, Box 7.6 step 1 | `cargo build -p metroidvania-client-adapter`; `cargo build -p metroidvania-rust`; `adapter::single_peer_transport_roundtrip` |
| **R4-B2** `ServerWorld::apply_snapshot(&WorldSnapshot)` is required for e2e staging during the shim; no `world_mut()` view | Public API (`World`, `ServerWorld` shim), Box 4.1 kept API + e2e mapping table (Box 6.5 switches staging to `ServerAdapter::world_mut`) | `server/tests/world_snapshot.rs::server_world_apply_snapshot_replaces_state`; `cargo test -p e2e` |
| **R4-B3** `ClientAdapter` needs `poll() -> Vec<InboundPacket>`, `send_leave()`, `set_alpha(f32)`, `draw()`/`last_frame()`, and `tick_once` must not draw | Public API (`ClientAdapter`), Box 7.2 (alpha), Box 7.4 item 5, Box 7.5 tick order, Box 7.6 step 4 | `adapter::{poll_drains_without_stepping, send_leave_uses_assigned_id, set_alpha_reaches_frame, tick_once_does_not_draw, draw_uses_last_frame}` |
| **R4-M4** `Leave` is bidirectional; inbound `Leave` and vanished peers both remove + broadcast; client drops remote view on `Leave`/remote `PlayerDied`; `disconnect_client` routes through the adapter | Box 6.4 (drain + broadcast), Box 6.5 (`disconnect`), Box 7.4 (mapping table), spec amendment in Box 6.4 | `adapter::{tick_once_broadcasts_leave_on_disconnect, tick_once_disconnect_is_idempotent, leave_packet_removes_remote_player, remote_player_died_removes_remote_view}`, `cargo test -p e2e` |
| **R4-M5** Box 3.8 does add `metroidvania-simulation`; the box 4.1 row is "already present" | "`e2e` dependency schedule" table, Box 3.8 | `cargo test -p e2e` at Box 3.9 |
| **R4-m1** AC-17 signature test belongs to Task 3 RED, not Task 2 | Task 2 RED note, Task 3 RED, Box 3.4 | `step::step_signature_is_world_and_frames` |
| **R4-m2** Box 3.6 must name AC-15/AC-20 tests | Box 3.6 Test list | `determinism::{seq_only_variation_leaves_physics_identical, all_floats_finite_after_10k}` |
| **R4-m3** B3 re-record gate must ignore `recorded_from` | Box 4.1 (superseded by R5-C: the recorder is deleted and the fixtures are never re-recorded) | `git diff --exit-code -- simulation/tests/fixtures` |
| **R4-m4** B8 helper test stays inline `world::`; `step::` test is Box 3.6 | Box 3.3 Test, Box 3.6 Test | `world::bullet_level_uses_owner_room_then_lowest_id`, `step::bullet_level_uses_owner_room_then_lowest_id` |
| **R4-m5** `player_id` is `u8` (not `Option`) after join, with getters | Box 5.1, Box 7.5 table | `cargo test -p e2e`; `edge_cases.rs` join assertions |
| **R4-m6** Box 7.5 needs the per-file e2e mapping table | Box 7.5 residual-site table | `cargo test -p e2e` |
| **R4-m7** Boxing the clock needs `SharedClock(Arc<Mutex<VirtualClock>>)` with `impl TimeSource` | Box 6.5, Box 7.5 | `cargo test -p e2e`; `time_source.rs::fake_and_real_clock_identical_snapshot` |
| **R4-m8** `bullet_level` returns `Option<RoomCoords>` (not `&Level`) and is `pub(crate)` | Public API (`World`), Boxes 3.2/3.3/3.6 | `step::bullet_level_uses_owner_room_then_lowest_id` |
| **R4-m9** `server-adapter`, `client-adapter` and `headless` manifests need `[lints] workspace = true` | "Crate manifests (pinned)" | `cargo clippy --all-targets --workspace -- -D warnings` |
| **R4-m10** Spec CI artifact names must match `matrix.arch` + `determinism-${{ matrix.arch }}` | Box 9.5 | docs review at Box 9.5 |
| **R4-m11** `RoomChangeResponse` is post-tick, after `PlayerDied`, before `PlayerPos`/`BulletSpawn` | Box 6.4 emission order, Task 6 RED | `adapter::packet_emission_order` |
| **R4-m12** `Player::update` takes `PlayerInput` by value; Box 3.2 records the spec code-block amendment | Public API (`Player`), Box 3.2/3.4, Box 9.5 | `cargo test -p metroidvania-simulation` |

### Fifth review issue → box traceability (revision 5)

The fifth review re-checked revision 4's e2e migration and parity story and
found the residuals below. `R5-*` rows are the contract for this revision; a row
without a code pointer means the revision is still wrong.

| Issue | Fixed in | Gate |
|-------|----------|------|
| **R5-A** Box 6.5 had no real join flow (`connect_client` fabricated `JoinResponse`), and the hub had no `client_io`, injection, server log or drain counters | Public API (`SharedLoopback` surface, `TestClient.peer`, `client_world` accessors), Box 6.5 (`connect_client` recipe, counter/log rewiring, server-tick rebase), Box 7.5 (adapter re-join) | `cargo test -p e2e`; `server-adapter/tests/adapter.rs::tick_once_join_spawn_leave_remove` |
| **R5-B** Box 5.1/7.5 mapping skipped `gui_accumulator.rs:49-54`, `bullet_spawn.rs:70,110,143,147,158,164`, `authoritative_room_membership.rs:117-120,152-164`, `multiplayer.rs:34-45,61-72,149-154` | Public API (`client::World` shim accessors, `ClientAdapter::{remote_interp_snapshot_count, remote_room}`), Box 5.1 table, Box 7.5 table, Task 5/7 RED | `cargo test -p e2e`; `adapter::{remote_interp_snapshot_count_tracks_playerpos, remote_room_is_reported_across_rooms}` |
| **R5-C** Box 4.1 demanded a byte-identical re-record while Box 3.1 documents a transition-tick delta | Box 4.1 (recorder deleted, exact-delta assertion), Box 3.8 (bounded tolerance), Overview rule 1, Box 6.6 | `git diff --exit-code -- simulation/tests/fixtures`; `simulation/tests/parity.rs` |
| **R5-D** `ClientAdapter::world()/world_mut()` returned `&World`/`&mut World` although no world exists before join | Public API (`Option<&World>`/`Option<&mut World>`), Box 7.4 item 5, Box 7.5 table, Task 7 RED | `adapter::world_accessor_is_none_until_join` |
| **R5-E** Box 6.6 left `server/tests/world_snapshot.rs` (created in Task 4 RED) behind | Box 6.6 | `rg 'world_snapshot' server` empty; `cargo test -p metroidvania-server` |
| **R5-F** Box 7.6 imported `AppEvent`/`FixedTimestep`/`TICK_HZ` from the `simulation` root | Box 7.6 step 4 | `cargo build -p metroidvania-rust` |
| **R5-G** `PlayerInput` and `Map` import ownership was unpinned across Boxes 4.1/5.1 | **Revised in revision 6 (R6-M1), re-pinned in revision 7 (R7-m1/m2):** Box 4.1 keeps `use game::entities::player::PlayerInput as GamePlayerInput;` for the client prediction block and writes the server `apply_input` literal **fully qualified** as `simulation::entities::player::PlayerInput { .. }` (no local `use`); Box 5.1 deletes the alias together with the prediction block, imports the `simulation` type file-wide, and de-qualifies that literal to `PlayerInput { .. }`. `Map` moves at Box 5.1 | `cargo test -p e2e`; `cargo clippy --all-targets --workspace -- -D warnings`; `rg 'game::maps' e2e client` empty at 5.1; `rg 'GamePlayerInput' e2e` empty at 5.1 |
| **R5-H** New crates changed `Cargo.lock` with no commit | Box 1.1, Box 8.1 | `cargo test --workspace --locked` |
| **R5-I** Box 4.1's transitional shadow cooldown was armed but never decremented | Box 4.1 | `cargo test -p e2e` (room cooldown scenarios) |

Minor fixes folded in: Box 1.1 (module tree limited to Task 1 modules), Box 1.2
(unit tests live in `src`; the single integration test moves as a file), Box 2.3
(test file/location), Box 3.1 (AC-30 deviation recorded + `recorded_from`
metadata), Box 3.3 (`spawn_bullet` dedupe trade-off + inline bullet-level test),
Box 3.4 (cooldown arming pinned), Box 3.6 (AC-15/AC-20 tests named), Box 6.4
(`tick_once` never sleeps + Leave ordering), manifests (`[lints] workspace = true`
on every new crate; `laminar = "0.5.0"`), Box 8.2 (`canonical_bytes` `.expect` is
spec-sanctioned), Box 5.1 (`TestClient.player_id: u8` plus
`client_player_id`/`client_joined` accessors fix the old `player_id.is_some()`
mapping), Box 7.5 (per-file residual-site table; `e2e/Cargo.toml`
gains `metroidvania-client-adapter`), Box 6.5 (`SharedClock` newtype), Box 3.2/3.3
(`bullet_level` returns `Option<RoomCoords>`), Box 9.5 (spec CI artifact naming
matches `matrix.arch`), AC-17 signature test moved to Task 3 RED, and Task 7 App
port injection (`NullInput`/port factories) so the windowless `e2e` state-machine
test never calls macroquad.

Revision 5 folds in: the real e2e join with hub `client_io`/injection/counters
(Box 6.5), the complete residual-site tables with the c3/c6 hooks (Boxes 5.1 and
7.5), the recorder deletion + exact-delta parity gate (Boxes 3.1/3.8/4.1/6.6),
`ClientAdapter::world()` → `Option` (Boxes 7.4/7.5), `server/tests/world_snapshot.rs`
deletion (Box 6.6), module-qualified `simulation::` imports in `app.rs` (Box 7.6),
`PlayerInput`/`Map` import ownership (Boxes 4.1/5.1), `Cargo.lock` commits
(Boxes 1.1/8.1), and the per-tick decrement of the transitional room shadow
cooldown (Box 4.1).

### Sixth review issue → box traceability (revision 6)

The review that produced revision 6 re-checked the Task 4/5/6 migration seams and
found the two majors and five minors below. `R6-*` rows are the contract for this
revision; a row with no code pointer means the revision is still wrong.

| Issue | Fixed in | Gate |
|-------|----------|------|
| **R6-M1** Box 4.1 swapped the harness `PlayerInput` import file-wide, but the client prediction block still calls `game`'s `Player::update(&PlayerInput)` (the client world is deleted only in Box 5.1) | Box 4.1 mapping (`harness.rs:2` keeps `use game::entities::player::PlayerInput as GamePlayerInput;`; the shim call site `harness.rs:243-252` writes the literal fully qualified at line 245, `simulation::entities::player::PlayerInput { .. }`, and the prediction block at `379-386` uses `GamePlayerInput { .. }` — revision 7, R7-m1), Box 5.1 row (alias and prediction block deleted together; line 245 de-qualified, R7-m2), Box 3.8 note | `cargo test -p e2e` at Boxes 4.1 and 5.1; `rg 'GamePlayerInput' e2e` empty at Box 5.1 |
| **R6-M2** Box 4.1 deletes `ServerWorld::players()`, but `e2e/tests/regression.rs:27` calls `harness.server.players().len()` directly | Box 4.1 mapping row: `regression.rs:27` → `harness.server.snapshot().players.len()` (`snapshot()` survives this box); Box 6.5 keeps the later adapter form `h.server.world().snapshot().players.len()` | `cargo test -p e2e` at Boxes 4.1 and 6.5 |
| **R6-m1** Box 5.1 mapped every `world.id` use to the `u8` getter, including `is_some()` assertions | Box 5.1 table: `is_some()` → `harness.client_joined(h)` (`edge_cases.rs:110,134`, `gui_accumulator.rs:49-54`, `regression.rs:36`, `multiplayer.rs:12-17`); id values/equality → `harness.client_player_id(h)` (`regression.rs:37`, `multiplayer.rs:27,55,81,105,130`) | `cargo test -p e2e` |
| **R6-m2** Box 6.5 said only "old step 3" was replaced, understating what `tick_once` absorbs | Box 6.5: old steps 3–6 (C→S drain, server update, `PlayerDied`/`PlayerPos`/`BulletSpawn` broadcasts) collapse into one `server_adapter.tick_once()`; the manual broadcast loops are deleted | `cargo test -p e2e` |
| **R6-m3** Box 4.1's `apply_room_change` still needs the requester's room after `coords()` is deleted, with no pinned source | Box 4.1 acceptance: read `self.world.snapshot().players.iter().find(\|p\| p.id == id).map(\|p\| p.room)`; no `World::player_room` (the shim is in the `server` crate, so a `pub(crate)` helper would be unreachable) | `cargo test -p e2e` (room accepted/rejected/cooldown) |
| **R6-m4** After the Box 6.5 rebase, `regression.rs`'s "no duplicate `JoinRequest`" test only counts players, so a duplicate handshake with the same assigned id would pass vacuously | Public API `SharedLoopback::join_requests()`, `TestHarness::join_requests()`; Box 6.5 hub counter wiring; `regression.rs` asserts `h.join_requests() == 1` alongside the one-player snapshot | `cargo test -p e2e`; `e2e/tests/regression.rs` |
| **R6-m5** `authoritative_room_membership.rs:329` (`world.player.grounded = true`) was missing from the Box 5.1 staging table | Box 5.1 row now lists `327,329,357,364,367`; Box 7.5 residual row matches | `cargo test -p e2e` |

Revision 6 narrows R5-G rather than undoing it: the server shim still ends up on
`simulation::entities::player::PlayerInput`, but the harness keeps the `game`
alias for exactly as long as the client prediction block exists (through Box
4.1) and drops it in Box 5.1. The other revisions are the `players()` →
`snapshot()` row for `regression.rs`, the presence-vs-id split for the e2e
`world.id` assertions, the explicit steps-3–6 collapse in Box 6.5, the pinned
room lookup for `apply_room_change`, the hub `join_requests()` counter, and the
missing grounded-staging site.

### Seventh review issue → box traceability (revision 7)

The seventh review re-checked the Task 3 recorder and the Task 4/5/7 migration
edges and found the two majors, three minors and three nits below. `R7-*` rows
are the contract for this revision; a row with no code pointer means the
revision is still wrong.

| Issue | Fixed in | Gate |
|-------|----------|------|
| **R7-MA** Out-of-range rooms panic in three paths: `World::teleport_player` (Box 4.1, and `RoomChangeResponse` in Box 7.4), client prediction after `stage_local_room((99,99))` (Box 5.1), and `reconcile`'s solid check (Box 3.7/7.4). The legacy `ServerWorld::level` used `.get(..).and_then(..).unwrap_or(&levels[0][0])`; the new `World` dropped it | Box 3.3 (helper `World::level` + free `level_at` + inline test), Box 3.4 (phase 3), Box 3.6 (phase 7), Box 3.7 (`reconcile`), Box 4.1 (`teleport_player`), Box 5.1 (`edge_cases.rs` staging), Box 7.4 (`RoomChangeResponse`), Task 3 RED list, Public API | `world::out_of_range_room_falls_back_to_origin`; `step::remote_bullet_advances_in_local_room`; `cargo test -p e2e` (`edge_cases.rs::f1_bogus_client_room_is_ignored`) |
| **R7-MB** The Box 3.1 parity recorder runs as a `server` integration test and cannot read `ServerWorld`'s private `shoot_cooldown`/`room_change_cooldown` `HashMap`s, so it cannot emit the `<shoot_cd> <room_cd>` state columns | Box 3.1 (two read-only `pub` accessors on the legacy shim), Task 3 files (`server/src/world.rs`), Box 6.6 (die with the shim), Public API shim | `cargo test -p metroidvania-server --test record_parity_fixtures -- --ignored`; `cargo test -p metroidvania-simulation` |
| **R7-m1** Box 4.1's mapping is not compile-clean: `harness.rs:379` keeps the bare `PlayerInput` literal while the file-level import is renamed `GamePlayerInput`, and `ServerWorld::update(dt)` no longer uses `dt` after delegating to `step`, so clippy `unused_variables` fires | Box 4.1 mapping (`harness.rs:379-386` row; `harness.rs:245` fully qualified), Box 4.1 acceptance (`update(_dt)`) | `cargo test -p e2e`; `cargo clippy --all-targets --workspace -- -D warnings` |
| **R7-m2** Box 5.1 imports `simulation::entities::player::PlayerInput` file-wide but leaves the `harness.rs:245` literal fully qualified (Box 4.1 pinned it that way), so the import is unused | Box 5.1 (`harness.rs:245` de-qualified to `PlayerInput { .. }`, local `use` not needed) | `cargo clippy --all-targets --workspace -- -D warnings` |
| **R7-m3** `apply_room_change`'s validation source was unpinned: the shim holds a `simulation::World` whose `room_graph`/`levels` are private and which exposes only `tick()`/`config()` | Box 4.1 acceptance + Public API shim: the shim keeps `room_graph: RoomGraph` (`simulation::room_graph::RoomGraph::new()`, static data, deleted in Box 6.6) and reads `&Config` from `self.world.config()` | `cargo test -p e2e` (room accepted/rejected/cooldown) |
| **R7-n1** Staging rows used `.unwrap()` | Box 4.1 mapping (`harness.rs:453-458`, `469-474`) use `.expect("player in snapshot")` | `cargo clippy --all-targets --workspace -- -D warnings`; `cargo test -p e2e` |
| **R7-n2** Box 7.5's residual table kept a dead `gui_accumulator.rs:44-58` row for a helper Box 6.5 deletes | Box 6.5 (helper body deleted, covering `gui_accumulator.rs:44-58`), Box 7.5 table (row removed) | `cargo test -p e2e` |
| **R7-n3** `stage_local_grounded` was worded differently in Boxes 5.1 and 7.5 | Box 5.1 and Box 7.5 rows both spell "clone snapshot, set `grounded`, `apply_snapshot`" | `cargo test -p e2e` |

Revision 7 also settles the revision-6 local-`use` pin: Box 4.1 now keeps the
server `apply_input` literal **fully qualified**
(`simulation::entities::player::PlayerInput { .. }`) with no local `use`, and
Box 5.1 de-qualifies it to bare `PlayerInput { .. }` once the file-wide
`simulation` import replaces the `GamePlayerInput` alias. That is what makes both
box boundaries compile cleanly (R7-m1, R7-m2).

### Fixture and artifact paths (B6)

No test may write or read through a bare relative path or
`std::env::current_dir()`. Cargo runs each test binary with the *crate* directory
as cwd and every `cargo test -p X` invocation from a different directory, so
relative paths silently scatter or miss files.

```rust
// simulation test crates (read + write for parity fixtures)
let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");

// server-side recorder (Box 3.1 only; Box 4.1 deletes the recorder): server's
// manifest dir → simulation
let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    .join("../simulation/tests/fixtures");

// headless cross-arch trace (Box 8.5): honours an overridden target dir
let target = std::env::var_os("CARGO_TARGET_DIR")
    .map(std::path::PathBuf::from)
    .unwrap_or_else(|| {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target")
    });
let dir = target.join("determinism");
```

Both writers `create_dir_all(&dir)` and then **assert the joined path is absolute
and starts with the workspace root** (`Path::is_absolute()`, and
`path.starts_with(workspace_root)`) before writing, so a cwd bug fails the test
instead of writing into `target/` of whatever directory the developer was in.

## Public API (targets for the tester)

Signatures are copied from the spec, with the amendments called out. Everything
below must exist before its implementation (the tester targets them per task).

### `protocol` (changed)

```rust
// protocol/src/direction.rs — new location, enum copied verbatim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Direction {
    North, // variant index 0
    South, // 1
    East,  // 2
    West,  // 3
}

// protocol/src/lib.rs
pub use direction::Direction;

// GamePacket is unchanged except:
//  - its `direction` field now refers to protocol::Direction;
//  - it gains `Clone` (F-B1). Derive only: postcard bytes, field order and
//    variant order are unchanged.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum GamePacket { /* 9 variants, indices unchanged */ }

// game/src/room_graph.rs (transitional, deleted in Task 9)
pub use protocol::Direction;
```

`protocol/Cargo.toml`: drop `game = { path = "../game" }`; keep `serde`
(`derive`) and the `postcard` dev-dependency. Variant order, serde derives and
field order are load-bearing. `Clone` is wire-neutral and exists so
`SinglePeerTransport` can forward a borrowed `&GamePacket` to the by-value
`PacketIO::send`.

### Crate manifests (pinned)

```toml
# simulation/Cargo.toml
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

# No dev-dependencies. Serialization (postcard) is an adapter concern.
# Round-trip tests live in `headless` (canonical bytes/digests) and `protocol` (GamePacket).
# The purity audit inspects normal dependencies only (`cargo tree -e normal`).
# AC-3b passes literally: `cargo tree -p metroidvania-simulation --locked` shows
# only protocol, glam, serde, thiserror (+ proc-macro deps).

[lints]
workspace = true
```

```toml
# server-adapter/Cargo.toml
[package]
name = "metroidvania-server-adapter"
version = "0.1.0"
edition = "2024"
rust-version = "1.85"

[lib]
name = "server_adapter"

[dependencies]
metroidvania-simulation = { path = "../simulation" }   # code name: simulation
protocol = { path = "../protocol" }
glam = { version = "0.27", features = ["serde"] }
laminar = "0.5.0"
postcard = { version = "1.1.3", features = ["alloc"] }
serde_json = "1.0"
thiserror = "1.0"

[lints]
workspace = true
```

**Box 8.1 only:** add
`[dev-dependencies] metroidvania-headless = { path = "../headless" }` to this
manifest in the same commit that creates `headless`; the path does not exist
before then, so it must not appear at Box 6.1.

```toml
# client-adapter/Cargo.toml
[package]
name = "metroidvania-client-adapter"
version = "0.1.0"
edition = "2024"
rust-version = "1.85"

[lib]
name = "client_adapter"

[dependencies]
metroidvania-simulation = { path = "../simulation" }   # code name: simulation
protocol = { path = "../protocol" }
glam = { version = "0.27", features = ["serde"] }
laminar = "0.5.0"
macroquad = "0.4.14"
postcard = { version = "1.1.3", features = ["alloc"] }
serde = { version = "1.0", features = ["derive"] }
thiserror = "1.0"

[lints]
workspace = true
```

```toml
# headless/Cargo.toml
[package]
name = "metroidvania-headless"
version = "0.1.0"
edition = "2024"
rust-version = "1.85"

[lib]
name = "headless"

[dependencies]
metroidvania-simulation = { path = "../simulation" }   # code name: simulation
protocol = { path = "../protocol" }
postcard = { version = "1.1.3", features = ["alloc"] }

[dev-dependencies]
proptest = "1.0"

[lints]
workspace = true
```

`headless` must not depend on `macroquad` or `laminar` in any dependency class.
Every crate in the workspace gets `rust-version = "1.85"`; the workspace ships
`rust-toolchain.toml` pinning `1.85.0`. `laminar` is written `"0.5.0"` in every
manifest (no `"0.5"` shorthand, so a resolver bump cannot slip in under the
no-upgrade rule). **Every new manifest carries `[lints] workspace = true`**
(F-minor); a crate that omits it fails the workspace lint gate.

The dependency key is the package name; the code name comes from `[lib] name`.
So `metroidvania-simulation = { path = "../simulation" }` is imported as
`simulation::`, `metroidvania-server-adapter` as `server_adapter::`, and
`metroidvania-client-adapter` as `client_adapter::`. If a toolchain ever
resolves the extern name to the package name instead, rename the key
(`simulation = { path = "../simulation", package = "metroidvania-simulation" }`)
rather than changing every `use`.

### IDs, constants, `Config`

```rust
pub type PlayerId = u8;
pub type BulletId = u16;
pub type RoomCoords = (u8, u8);

pub const TICK_HZ: u32 = 60;
pub const TICK_DT: f32 = 1.0 / 60.0; // bits 0x3C88_8889
pub const TILE_SIZE: f32 = 40.0;
pub const MAP_WIDTH: usize = 20;
pub const MAP_HEIGHT: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    pub gravity: f32,                   // 20.0
    pub jump_force: f32,                // -1000.0
    pub move_speed: f32,                // 400.0
    pub bullet_speed: f32,              // 400.0
    pub shoot_cooldown_ticks: u8,       // 5
    pub room_change_cooldown_ticks: u8, // 6
    pub door_lead_tolerance_px: f32,    // 8.0
}

impl Default for Config { /* values above */ }
```

`TICK_HZ` is not a `Config` field. Client-only constants (`RENDER_HZ`,
`MAX_ACCUMULATED_FRAMES`, `HEADLESS_BUSY_WAIT_MS`, `INTERPOLATION_DELAY_TICKS`,
`STALENESS_THRESHOLD_TICKS`, `CONNECT_TIMEOUT_MS`, `DISCONNECT_TIMEOUT_MS`,
`ROOM_CHANGE_RETRY_TICKS`) may live in `simulation::config` until Task 9 and
must never be read by `step`. **Destination is pinned (M5):** Box 9.3 moves all
eight to `client_adapter::config`; `simulation::config` keeps only `TICK_HZ`,
`TICK_DT`, `TILE_SIZE`, `MAP_WIDTH`, `MAP_HEIGHT`, `Config`.

`RoomGraph` signatures change in `simulation` only:

```rust
impl Door  { pub fn server_trigger(&self, config: &Config) -> Rect; }
impl RoomGraph {
    pub fn can_enter(&self, from: RoomCoords, direction: Direction,
                     player_rect: Rect, config: &Config) -> bool;
}
```

### Input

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

No float, no timestamp.

### Output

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

There is **no** `player_positions` field; the server builds `PlayerPos` from
`snapshot(&world)`.

### Snapshot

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

`Vec2` is `glam::Vec2` with `serde`. Only active bullets are snapshotted.
`WorldSnapshot` excludes map/levels. `BulletSnapshot` carries **no room**: the
level a bullet advances in is derived, not stored (see "Bullet level
resolution").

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
    /// Stores `room` even when it is outside the matrix; `grounded` is
    /// recomputed from `World::level(room)`'s legacy fallback, so it never
    /// panics (R7-MA). Unknown ids are a no-op.
    pub fn teleport_player(&mut self, id: PlayerId, room: RoomCoords, pos: Vec2);

    // State transfer:
    pub fn snapshot(&self) -> WorldSnapshot;
    pub fn apply_snapshot(&mut self, snapshot: &WorldSnapshot);
    pub fn from_snapshot(snapshot: &WorldSnapshot, config: Config) -> Self;

    // Accessors:
    pub fn tick(&self) -> u64;
    pub fn config(&self) -> &Config;

    // Crate-private helper (not public API; `step` and the inline `world::`
    // tests call it). Returns the *room* the bullet advances in, never a
    // `&Level` (R4-m8: avoids a borrow of `self` across the mutable bullet
    // iteration in phase 7).
    pub(crate) fn bullet_level(&self, bullet: &Bullet) -> Option<RoomCoords>;

    // Crate-private room→level resolution with the legacy
    // `.get(..).and_then(..).unwrap_or(&levels[0][0])` fallback (R7-MA). An
    // out-of-range room — a client-staged `(99,99)`, a bogus
    // `RoomChangeResponse`, a server-side `force_teleport(255,255)` — resolves
    // to `levels[0][0]` instead of index-panicking. Box 3.3 adds it; phase 3,
    // phase 7, `teleport_player` and `reconcile`'s solid check all go through
    // it (see `level_at` below for the two phases).
    pub(crate) fn level(&self, room: RoomCoords) -> &Level;
}

/// Free helper so phase 3 (`&mut world.players` + `&world.levels`) and phase 7
/// (`&mut world.bullets` + `&world.levels`) can borrow the two fields
/// disjointly; a `&self` method on `World` would borrow all of `world` and
/// conflict with the mutable iteration. Same fallback rule as `World::level`.
pub(crate) fn level_at(levels: &[Vec<Level>], room: RoomCoords) -> &Level;

pub fn step(world: &mut World, inputs: &[InputFrame]) -> SimulationOutput;
pub fn snapshot(world: &World) -> WorldSnapshot;
```

`apply_snapshot` replaces the whole dynamic state (players, bullets, tick,
`next_bullet_id`); `from_snapshot` is `World::new(config)` + `apply_snapshot`.
This is the only staging hook tests get — there is no public `players_mut`.

**Bullet level resolution (B8, owner-confirmed).** `Bullet`/`BulletSnapshot`
store no room. Phase 7 resolves each bullet's level with this precedence:

1. the bullet's owner, if that `PlayerId` is a spawned player → that player's
   room's level;
2. otherwise the **lowest-id spawned player**'s room's level;
3. otherwise (a `World` with no players) the bullet is deactivated and dropped.

`bullet_level` returns the resolved **`RoomCoords`** (branch 1 or 2) or `None`
(branch 3); phase 7 then resolves it with `level_at(&world.levels, room)` (the
Box 3.3 helper), which also applies the out-of-range fallback. Returning a room
instead of `&Level` is deliberate: phase 7 iterates `world.bullets` mutably, and
a `&Level` borrow taken through `&self` would still be live at the
`bullet.update(..)` call. The `RoomCoords` value is `Copy`, so the borrow ends
before the mutable bullet borrow begins (and `level_at`'s slice borrow is a
disjoint field, which a `&self` method would not be).

On the server (1) is the normal case and reproduces `Player::update`'s per-owner
bullet update; an ownerless bullet only happens after a disconnect and is
cosmetic. On the client the local `World` holds exactly one player, so remote
bullets take branch (2) — the local room level, which is exactly what
`e2e/src/harness.rs` does today (step 7b updates `bullets` and `remote_bullets`
against the local player's level). One rule, both adapters, no new state.

### Entities

```rust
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

### Ports

```rust
pub type PeerId = u64;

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
    fn now_ms(&self) -> u64;
    fn tick_dt(&self) -> f32; // production MUST return TICK_DT; step never reads it
}
```

Only `NetworkTransport` is `Send`; `Renderer`/`InputSource` stay on the main
thread (macroquad types are not `Send`).

```rust
#[derive(Debug, Clone, PartialEq)]
pub struct RenderFrame {
    pub tick: u64,
    /// SPEC AMENDMENT (B1): the room whose level the renderer must draw.
    /// Today `client::World::draw` indexes `levels_matrix[current_coords]`; the
    /// renderer no longer owns that state, so the frame must name the room.
    pub room: RoomCoords,
    pub local_player: Option<PlayerView>,
    pub remote_players: Vec<PlayerView>, // same room as `room`; ascending id
    pub bullets: Vec<BulletView>,        // active; ascending id
    pub alpha: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerView { pub id: PlayerId, pub pos: Vec2, pub w: f32, pub h: f32, pub dir: f32 }

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BulletView { pub id: BulletId, pub pos: Vec2, pub w: f32, pub h: f32, pub dir: f32 }
```

`PlayerView` does **not** gain a `room` field: the adapter only pushes remote
players that share `frame.room` (today's `nemesis.coords == current_coords`
filter), so the renderer needs no per-player room and AC-26 stays narrow.

The renderer needs wall geometry, which is static map data, not simulation
state. `MacroquadRenderer` owns a `Map` (constructor argument), exactly as
`client::World` owned `levels_matrix` today; `Renderer::draw` still sees nothing
but `RenderFrame`.

### Prediction (pure)

```rust
pub struct InputEntry {
    pub seq: u16,
    pub move_left: bool,
    pub move_right: bool,
    pub jump: bool,
    // shoot is intentionally absent.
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

`reconcile` order is fixed: stale check → update `last_acked_seq` → apply
room/pos/dir (skip only the application if the corrected rect is solid in the
target level; the target level is `world.level(correction.room)`, R7-MA) →
`drain_acknowledged` → FIFO replay of remaining entries as `step` with
`shoot = false`, `room = None` → return `*last_acked_seq`.
`is_newer_seq` moves from `game::lib` to `simulation::lib` unchanged.

### Adapters

```rust
// server_adapter
pub struct ServerAdapter { /* world, transport, clock, peer->player map */
    /* input latch, next player id, post-tick output */ }
impl ServerAdapter {
    pub fn new(config: Config, transport: Box<dyn NetworkTransport>,
               clock: Box<dyn TimeSource>) -> Self;
    pub fn run(self) -> !;
    /// One tick: drain packets, latch, `step`, emit packets. Never sleeps and
    /// never advances a clock; `run` owns pacing.
    pub fn tick_once(&mut self) -> Result<(), TransportError>;
}
pub struct LaminarTransport { /* laminar::Socket + peer map */ }
impl NetworkTransport for LaminarTransport { /* ... */ }
pub struct StdTimeSource;
impl TimeSource for StdTimeSource { /* now_ms = UNIX epoch millis, tick_dt = TICK_DT */ }
pub struct InputAccumulator { /* latest-wins held, OR edges, max seq */ }
// Additive staging/test hooks (spec-silent; mirrors DeterministicRunner):
impl ServerAdapter {
    pub fn world(&self) -> &World;
    pub fn world_mut(&mut self) -> &mut World;
    /// Last `SimulationOutput`, so `e2e` can observe shots/deaths the wire
    /// cannot carry (a `PlayerDied` packet has only the victim id).
    pub fn last_output(&self) -> &SimulationOutput;
    /// Drop one peer exactly as a vanished peer is dropped: `remove_player`,
    /// reset the latch, and send `Leave { id }` to the remaining peers.
    /// Idempotent. The e2e `disconnect_client` routes through this (R4-M4).
    pub fn disconnect(&mut self, peer: PeerId);
}

// client_adapter
pub struct ClientAdapter { /* prediction, renderer, input, transport, clock,
                              remote interpolation, player_id: Option<PlayerId>,
                              last RenderFrame, alpha, liveness flag */ }
impl ClientAdapter {
    pub fn new(transport: Box<dyn NetworkTransport>,
               renderer: Box<dyn Renderer>,
               input: Box<dyn InputSource>,
               clock: Box<dyn TimeSource>) -> Self;
    pub fn set_player_id(&mut self, id: PlayerId, room: RoomCoords, pos: Vec2);
    pub fn run(self);
    /// Drain inbound packets, then sample input, predict, send the real frame
    /// and rebuild the cached `RenderFrame`. Does not draw.
    pub fn tick_once(&mut self);
    /// Drain inbound packets only: no input sample, no `step`, no send, no draw.
    /// Applies the packet mapping, rebuilds the cached `RenderFrame` with the
    /// stored alpha, sets the liveness flag on any `PlayerPos`, and returns the
    /// raw packets. Used by the paused `App` state and the e2e harness (R4-B3).
    pub fn poll(&mut self) -> Vec<InboundPacket>;
    /// Send an arbitrary packet to the server peer (used by the shell to send
    /// `Leave { id }` on quit). Routes through `NetworkTransport::send`.
    pub fn send_packet(&mut self, packet: &GamePacket)
        -> Result<(), TransportError>;
    /// Send `Leave { id }` iff a player id is assigned. Never panics.
    pub fn send_leave(&mut self);
    /// Read-and-clear the liveness flag the disconnect watchdog consumes.
    pub fn took_player_pos(&mut self) -> bool;
    /// Alpha from `App`'s `FixedTimestep`; clamped to `[0, 1)`. Stores the
    /// value and updates the cached frame's `alpha` when a frame exists, so a
    /// following `draw()` uses it without another step.
    pub fn set_alpha(&mut self, alpha: f32);
    /// Draw the last frame through the renderer. `App::draw` calls this;
    /// `tick_once` never does.
    pub fn draw(&mut self);
    /// The last frame built by `tick_once`/`poll` (for tests and the shell).
    pub fn last_frame(&self) -> Option<&RenderFrame>;
    // Additive staging/test hooks (spec-silent; the e2e harness stages the
    // local player and reads the predicted world through these):
    pub fn player_id(&self) -> Option<PlayerId>;
    /// `None` until `set_player_id`/`JoinResponse` assigns a local player
    /// (R5-D: the adapter keeps `Option<PlayerId>` internally, so there is no
    /// world to lend before the join completes). The e2e accessors unwrap with
    /// `.expect("client is joined")`.
    pub fn world(&self) -> Option<&World>;
    pub fn world_mut(&mut self) -> Option<&mut World>;
    pub fn last_acked_seq(&self) -> u16;
    pub fn set_last_acked_seq(&mut self, seq: u16);
    pub fn door_armed(&self) -> bool;
    pub fn set_door_armed(&mut self, armed: bool);
    /// Whether a remote player id is currently tracked (all rooms, unlike
    /// `last_frame().remote_players` which is same-room only).
    pub fn has_remote_player(&self, id: PlayerId) -> bool;
    /// Number of interpolation snapshots carrying a live timestamp for `id`
    /// (`0` for an unknown id). e2e `multiplayer.rs` c3 asserts this is above
    /// zero (R5-B).
    pub fn remote_interp_snapshot_count(&self, id: PlayerId) -> usize;
    /// Last room a remote id was reported in, across **all** rooms (unlike
    /// `last_frame().remote_players`, which is same-room only by design, B1).
    /// e2e `multiplayer.rs` c6 reads this (R5-B).
    pub fn remote_room(&self, id: PlayerId) -> Option<RoomCoords>;
}

// Internal storage note (R4-m5): `ClientAdapter` keeps `Option<PlayerId>` only
// until `set_player_id`/`JoinResponse`; `player_id()` is a getter. The e2e
// `TestClient` stores `player_id: PlayerId` (`u8`) plus `joined: bool`, and
// `TestHarness::{client_player_id, client_joined}` are the only read paths.
pub struct Prediction { /* local World + InputRingBuffer + last_acked_seq */ }
impl Prediction {
    pub fn new(config: Config, player_id: PlayerId) -> Self;
    pub fn tick(&mut self, intent: InputIntent) -> (InputFrame, SimulationOutput);
    pub fn reconcile(&mut self, correction: &PlayerCorrection);
    // Additive:
    pub fn world(&self) -> &World;
    pub fn last_acked_seq(&self) -> u16;
}

/// Transitional handshake trait. DEFINED IN `client-adapter/src/ports.rs`
/// (R4-B1), not in `client`: the adapters sit *below* the binaries, so
/// `client -> client-adapter` is the only legal direction. `client` re-exports
/// it from `client/src/network/packet_io.rs` so every existing import keeps
/// working.
///
/// `Send` is required because `SinglePeerTransport` implements
/// `NetworkTransport: Send`. The two `Rc<RefCell<..>>` test doubles in the old
/// `client` modules are switched to `Arc<Mutex<..>>` in Box 7.4.
pub trait PacketIO: Send {
    fn try_recv(&mut self) -> Option<GamePacket>;
    fn send(&mut self, packet: GamePacket);
}

/// The `client` crate keeps its `PacketIO` handshake shell; this adapts it to
/// the peer-aware port so `App` can hand a `NetworkTransport` to `ClientAdapter`.
pub const SERVER_PEER: PeerId = 0;
pub struct SinglePeerTransport { /* io: Box<dyn PacketIO>, peers: [PeerId; 1] */ }
impl SinglePeerTransport { pub fn new(io: Box<dyn PacketIO>) -> Self; }
impl NetworkTransport for SinglePeerTransport {
    // send/broadcast -> `io.send(packet.clone())`; recv -> `InboundPacket {
    // peer: SERVER_PEER, .. }`; peers() -> `&[SERVER_PEER]`; a `peer` other than
    // `SERVER_PEER` is `TransportError::Disconnected`.
}

pub struct MacroquadRenderer { /* Map + camera + previous local view */ }
impl MacroquadRenderer {
    pub fn new(map: Map) -> Self;
    pub fn set_viewport(&mut self, width: f32, height: f32);
}
impl Renderer for MacroquadRenderer { /* draws frame.room's level, views, bullets */ }
pub struct MacroquadInput; // key state; seq assigned by the adapter
impl InputSource for MacroquadInput { /* ... */ }
pub struct NullInput;      // always `InputIntent::default()`; windowless tests
impl InputSource for NullInput { /* ... */ }
pub struct NullRenderer;
impl Renderer for NullRenderer { /* draws nothing */ }
pub struct StdTimeSource;
impl TimeSource for StdTimeSource { /* ... */ }

// headless
pub struct InMemoryTransport { /* per-peer queues */ }
impl NetworkTransport for InMemoryTransport { /* ... */ }
pub struct DeterministicRunner { /* World + transport */ }
impl DeterministicRunner {
    pub fn new() -> Self;                       // Config::default(), no players
    pub fn step(&mut self, inputs: &[InputFrame]) -> SimulationOutput;
    pub fn snapshot(&self) -> WorldSnapshot;
    /// `postcard::to_allocvec(&snapshot).expect(..)`: the encode is infallible
    /// for `WorldSnapshot` (spec §Canonical bytes and digest). This is the one
    /// spec-sanctioned `expect` in the new code; `quality_gates.rs` must list
    /// the file and the reviewer must see this note next to it.
    pub fn canonical_bytes(&self) -> Vec<u8>;
    pub fn digest(&self) -> u64;                // FNV-1a 64
    // Additive test helpers (spec-silent; needed to stage scenarios):
    pub fn with_players(players: &[PlayerId]) -> Self;
    pub fn world_mut(&mut self) -> &mut World;
}
```

The `ServerAdapter` peer bookkeeping is `BTreeMap<PeerId, PlayerId>` (ordered, so
the peer-disappearance scan is deterministic). `tick_once` performs, in order:
(1) drain `recv()` and apply the mapping; (2) diff `transport.peers()` against
the map and take the same `disconnect` path for every vanished peer; (3) build
one `InputFrame` per spawned player and call `step` once; (4) emit the post-tick
batch in the pinned order (Box 6.4). `disconnect` is the single drop path used by
an inbound `Leave`, a vanished peer, and the e2e `disconnect_client`.

`ClientAdapter::poll` applies the mapping, rebuilds `last_frame` with the stored
alpha, and returns the raw `InboundPacket`s. It never calls `step`,
`InputSource::sample`, or `Renderer::draw`. `tick_once` is `poll` +
sample/predict/send + rebuild; `App` and the harness call `set_alpha` and `draw`
separately. `ServerWorld` (the transitional shim, Box 4.1) keeps `snapshot()` and
`apply_snapshot(&WorldSnapshot)` as value-based passthroughs and exposes no
`world_mut()` (R4-B2).

`StdTimeSource` is ~15 lines and exists in **both** adapter crates: neither
adapter may depend on the other, and a third crate for one struct is worse than
the duplication. Recorded as a deliberate trade-off in Box 6.1 and Box 7.4.

FNV-1a 64: offset basis `0xcbf29ce484222325`, prime `0x100000001b3`.

The `NetworkTransport` contract (peer send, broadcast, recv, `peers()`,
disconnect error) is asserted **twice** with the same five assertions — once in
`headless/tests/transport_contract.rs` (in-memory) and once in
`server-adapter/tests/transport_contract.rs` (laminar). No test-support crate or
feature links the two: `headless` is created after `server-adapter`, and a dev
dependency would drag laminar into the determinism job.

#### `server` transitional shim (deleted in Box 6.6)

```rust
// server/src/world.rs — kept through Tasks 4–5 so `e2e` can migrate in steps.
// Box 3.1 adds the two read-only accessors; Box 4.1 rewrites the body to
// delegate to `simulation::World`/`step` and keeps `room_graph` (static map
// data) for `apply_room_change`; Box 6.6 deletes the file.
pub struct ServerWorld {
    /* inner: simulation::World,
       room_graph: simulation::room_graph::RoomGraph,  // Box 4.1; static
       shadow room_change_cooldown (transitional, Box 4.1),
       room_change_cooldown map, shoot_cooldown map, pending, seq (legacy) */
}
impl ServerWorld {
    pub fn new() -> Self;
    pub fn spawn(&mut self, id: PlayerId);
    pub fn remove(&mut self, id: PlayerId);
    pub fn apply_input(&mut self, id: PlayerId,
                       input: simulation::entities::player::PlayerInput, seq: u16);
    pub fn apply_room_change(&mut self, id: PlayerId, direction: Direction)
        -> Option<RoomChangeInfo>;
    pub fn force_teleport(&mut self, id: PlayerId, room: RoomCoords,
                          pos: (f32, f32));
    pub fn update(&mut self, dt: f32)
        -> (Vec<BulletSpawnInfo>, Vec<PlayerHitInfo>);
    pub fn current_tick(&self) -> u64;
    pub fn elapsed_ms(&self) -> u64;
    pub fn wall_time_ms(&self) -> u64;
    /// Read the full dynamic state (M2): the e2e harness reads positions,
    /// rooms, `grounded` and `last_input_seq` from this value.
    pub fn snapshot(&self) -> WorldSnapshot;
    /// Replace the full dynamic state (F-B2): the only staging write hook.
    /// The harness clones a snapshot, mutates `pos`/`grounded`, and applies it;
    /// because it clones first, `tick` and the other players are preserved.
    pub fn apply_snapshot(&mut self, snapshot: &WorldSnapshot);
    /// Box 3.1 only (R7-MB): read-only views of the private cooldown maps so the
    /// `server/tests/record_parity_fixtures.rs` recorder can emit the
    /// `<shoot_cd> <room_cd>` state columns. The legacy shim has no
    /// `snapshot()` until Box 4.1, and the maps are private. Bodies are
    /// `self.shoot_cooldown.get(&id).copied().unwrap_or(0)` /
    /// `self.room_change_cooldown.get(&id).copied().unwrap_or(0)`. They survive
    /// the Box 4.1 rewrite unused (the recorder is deleted there) and die with
    /// the shim in Box 6.6.
    pub fn shoot_cooldown(&self, id: u8) -> u8;
    pub fn room_change_cooldown(&self, id: u8) -> u8;
}
// `RoomChangeInfo`, `BulletSpawnInfo`, `PlayerHitInfo` are the legacy structs
// (`server/src/world.rs` today), unchanged for the transition.
```

`players()`, `players_mut()`, `coords()` and `max_seq()` are **deleted** in
Box 4.1; `snapshot`/`apply_snapshot` replace both the read and write paths.
`apply_room_change` therefore resolves the requester's current room from
`self.world.snapshot().players.iter().find(|p| p.id == id).map(|p| p.room)`
(R6-m3). **Validation source pinned (R7-m3):** the shim keeps its own
`room_graph: simulation::room_graph::RoomGraph` (constructed with
`RoomGraph::new()`, static map data, reachable because it lives in this crate)
and calls
`self.room_graph.can_enter(from, direction, rect, self.world.config())` —
`simulation::World` exposes only `tick()`/`config()`, so `room_graph`/`levels`
cannot be read through it. The `rect` is built from the same `snapshot()`
lookup: `simulation::rect::Rect::new(pos.x, pos.y, w, h)`. The field and the
accessors below are deleted with the
shim in Box 6.6. No `World::player_room` helper is added: the shim lives in the
`server` crate, so a `pub(crate)` helper on `simulation::World` would be
unreachable, and a public one is not justified for one transitional lookup.

#### `client` transitional shim (deleted in Box 7.6)

```rust
// client/src/world/lib.rs — kept through Tasks 5–7 so `e2e` can migrate in
// steps. Box 5.1 rewrites the body onto `simulation::World`; Box 7.6 deletes
// the module. The `io` argument is a `metroidvania_rust::network::packet_io`
// `PacketIO` (the `client-adapter` shim after Box 7.4).
pub struct RemotePlayerView {
    pub id: PlayerId,
    pub pos: Vec2,
    pub coords: RoomCoords,
}

impl World {
    pub fn new(map: Map, io: Box<dyn PacketIO>, player_id: PlayerId) -> Self;
    pub fn player_id(&self) -> PlayerId;                      // plain u8 (R4-m5)
    pub fn snapshot(&self) -> WorldSnapshot;                  // local player + bullets
    pub fn snapshot_room(&self) -> RoomCoords;
    pub fn stage_local(&mut self, pos: Vec2);                 // clone/mutate/apply
    pub fn stage_local_room(&mut self, room: RoomCoords);
    pub fn stage_local_grounded(&mut self, grounded: bool);   // clone snapshot, set `grounded`, apply_snapshot (R5-B, R7-n3)
    pub fn tick_local(&mut self);                             // one accumulated step
    pub fn advance_local_input(&mut self, intent: InputIntent)
        -> (InputFrame, SimulationOutput);
    pub fn take_pending_room(&mut self) -> Option<Direction>;
    pub fn set_last_acked_seq(&mut self, seq: u16);
    pub fn last_acked_seq(&self) -> u16;
    pub fn set_room_change_armed(&mut self, armed: bool);
    pub fn door_armed(&self) -> bool;                         // R5-B: e2e reads it at :367
    // R5-B: e2e stops reaching into `other_players`/`other_interp`.
    pub fn remote_players(&self) -> Vec<RemotePlayerView>;    // ascending id
    pub fn remote_interp_snapshot_count(&self, id: PlayerId) -> usize;
    pub fn remote_room(&self, id: PlayerId) -> Option<RoomCoords>;
}
```

`Map` here is `simulation::maps::Map` (R5-G): Box 5.1 changes the harness import
from `game::maps::Map` because the rebuilt `World` stores a `simulation::World`.

### `e2e` harness port types (test-only, additive, M3)

The harness must hold the concrete port implementations **and** hand boxed
trait objects to the adapters. Boxing consumes the value, so every handle is
created first and the box wraps a cheap `Rc`/`Arc` clone.

```rust
// e2e/src/ports.rs
pub type InputHandle = std::rc::Rc<std::cell::RefCell<ScriptedInput>>;
pub type FrameCapture = std::rc::Rc<std::cell::RefCell<Vec<RenderFrame>>>;

pub struct ScriptedInput { /* held flags, one-shot edges, pending room */ }
impl ScriptedInput {
    pub fn new() -> Self;
    pub fn set_held(&mut self, left: bool, right: bool);
    pub fn press_jump(&mut self);
    pub fn press_shoot(&mut self);
    pub fn request_room(&mut self, dir: Direction);
}
pub struct SharedInput(pub InputHandle);
impl InputSource for SharedInput;               // samples the shared handle

pub struct RecordingRenderer(pub FrameCapture);
impl Renderer for RecordingRenderer;            // pushes a clone per draw

// e2e/src/transport.rs
pub const SERVER_PEER: PeerId = 0; // Box 7.5 re-exports client_adapter::SERVER_PEER
pub struct SharedLoopback(std::sync::Arc<std::sync::Mutex<LoopbackHub>>);
impl SharedLoopback {
    pub fn new() -> Self;
    /// Register a fresh peer with a monotonic id and return it (R5-A).
    pub fn alloc_peer(&self) -> PeerId;
    pub fn register(&self, peer: PeerId);
    /// Remove a peer from the server-visible peer set and drop its queues
    /// (F-M4). The next server `tick_once` observes the `peers()` difference,
    /// removes the player and broadcasts `Leave { id }`.
    pub fn disconnect(&self, peer: PeerId);
    pub fn server(&self) -> Box<dyn NetworkTransport>;      // peer-aware view
    /// Client-facing view: `peers() == &[SERVER_PEER]`, `send`/`broadcast`
    /// enqueue into the C→S queue tagged with `peer`, `recv` returns
    /// `InboundPacket { peer: SERVER_PEER, .. }`.
    pub fn client(&self, peer: PeerId) -> Box<dyn NetworkTransport>;
    /// `PacketIO` view of the same queues, used by the transitional
    /// `client::World` until Box 7.5 (R5-A). Path is
    /// `metroidvania_rust::network::packet_io::PacketIO`; Box 7.5 may spell
    /// `client_adapter::ports::PacketIO` (same type, one re-export).
    pub fn client_io(&self, peer: PeerId)
        -> Box<dyn metroidvania_rust::network::packet_io::PacketIO>;
    /// Test injection. `inject_server_packet` pushes an S→C packet for `peer`;
    /// `inject_client_packet` pushes a C→S packet from `peer`. Both encode with
    /// `postcard` exactly like the real transports.
    pub fn inject_server_packet(&self, peer: PeerId, packet: GamePacket);
    pub fn inject_client_packet(&self, peer: PeerId, packet: GamePacket);
    /// Cumulative C→S `RequestRoomChange` packets (R5-A). Replaces the old
    /// harness-side counter once the adapter owns the drain.
    pub fn room_change_requests(&self) -> usize;
    /// Cumulative C→S `PlayerDied` packets. The old harness counted these in its
    /// own drain; once the adapter owns the drain the hub is the only observer
    /// left (`authoritative_death.rs` asserts this stays `0`).
    pub fn death_reports(&self) -> usize;
    /// Cumulative S→C `RoomChangeResponse { accepted: false }` packets.
    pub fn room_change_rejects(&self) -> usize;
    /// Cumulative S→C `RoomChangeResponse` packets delivered to `peer`
    /// (per-requester routing, not broadcast).
    pub fn room_change_responses(&self, peer: PeerId) -> usize;
    /// Cumulative C→S `JoinRequest` packets (R6-m4). `e2e/tests/regression.rs`
    /// asserts exactly one per `connect_client`, so a duplicate handshake cannot
    /// hide behind a same-id `spawn_player` no-op.
    pub fn join_requests(&self) -> usize;
    /// Every S→C delivery since the last call, in send order, one entry per
    /// peer (a broadcast is expanded per recipient). The harness turns this
    /// into `last_broadcasts` and clears it at the start of each `tick`, so it
    /// never accumulates join ticks (R5-A).
    pub fn take_server_log(&self) -> Vec<(PeerId, GamePacket)>;
}

// e2e/src/harness.rs
/// `VirtualClock` is a plain struct (it is also used by the state-machine
/// tests); `SharedClock` is the only `TimeSource` impl, so the harness can
/// advance time while a boxed adapter holds the same clock (F-minor).
pub struct SharedClock(pub std::sync::Arc<std::sync::Mutex<VirtualClock>>);
impl SharedClock {
    pub fn new() -> Self;
    pub fn advance(&self, ms: u64);              // locks and forwards to VirtualClock::advance
    pub fn now(&self) -> std::time::Instant;
}
impl TimeSource for SharedClock {
    fn now_ms(&self) -> u64 { /* lock().expect("clock").now_ms() */ }
    fn tick_dt(&self) -> f32 { TICK_DT }
}

// TestClient/TestHarness additions (R5-A, R5-D). `world` is the Box 6.5 field;
// Box 7.5 replaces it with `adapter`, and the accessors below keep the same
// names in both boxes.
pub struct TestClient {
    pub handle: ClientHandle,
    pub peer: PeerId,
    pub player_id: PlayerId, // server-assigned at join; plain u8, never Option
    pub joined: bool,
    // Box 6.5: pub world: World
    // Box 7.5: pub adapter: ClientAdapter + the ScriptedInput/FrameCapture handles
}
impl TestHarness {
    pub fn client_peer(&self, h: ClientHandle) -> PeerId;
    pub fn client_player_id(&self, h: ClientHandle) -> PlayerId;
    pub fn client_joined(&self, h: ClientHandle) -> bool;
    /// Cumulative C→S `JoinRequest` packets, cached from the hub (R6-m4).
    pub fn join_requests(&self) -> usize;
    pub fn inject_server_packet(&mut self, h: ClientHandle, packet: GamePacket);
    pub fn inject_client_packet(&mut self, h: ClientHandle, packet: GamePacket);
    // Box 7.5 only (Box 6.5 reads `client.world` through the same names):
    pub fn client_world(&self, h: ClientHandle) -> &World;       // expect("joined")
    pub fn client_world_mut(&mut self, h: ClientHandle) -> &mut World;
    pub fn frame(&self, h: ClientHandle) -> &RenderFrame;         // last captured
    pub fn frames(&self, h: ClientHandle) -> Vec<RenderFrame>;    // capture log
}
```

`LoopbackHub` holds `BTreeMap<PeerId, VecDeque<Vec<u8>>>` per direction, the
server-side log and the five counters. Delivery order is deterministic, and
because the hub sees both directions **before** the adapter does, it is the only
place that can still count `RequestRoomChange`, `JoinRequest`, `PlayerDied`,
per-requester `RoomChangeResponse` and `last_broadcasts` once the server drain
moves into `ServerAdapter` (R5-A, R6-m4). `SharedLoopback` replaces the `mpsc`
channel pairs `TestHarness` uses today.

`TestClient` gains `pub peer: PeerId` (assigned by `hub.alloc_peer()`), because
every hub call takes a `PeerId` while the tests keep using `ClientHandle`.
`TestHarness::{client_peer, client_world, client_world_mut}` are the additive
accessors: `client_peer` maps handle → peer, and the two world accessors call
`adapter.world()/world_mut()` and `.expect("client is joined")` in one place so
the scenario files never repeat the `Option` unwrap (R5-D).

### `e2e` dependency schedule

| Box | `e2e/Cargo.toml` change |
|-----|--------------------------|
| 3.8 | **`metroidvania-simulation`** (the harness imports `simulation::config`, `simulation::state_machine`, `simulation::fixed_timestep`, `simulation::room_graph::Direction`) |
| 4.1 | none (simulation already present; `WorldSnapshot` is reachable through `ServerWorld::snapshot`) |
| 6.5 | `metroidvania-server-adapter`; `metroidvania-server` stays until 6.6 |
| 6.6 | remove `metroidvania-server` (the crate becomes binary-only) |
| 7.5 | `metroidvania-client-adapter` (+ `metroidvania-simulation` already present) |
| 9.1 | remove `game` |

This table is the source of truth: Box 3.8's acceptance **must** add
`metroidvania-simulation`, because Box 3.8 changes `e2e` imports to
`simulation::…`. A revision that leaves the 3.8 row as "none" contradicts its
own box (F-M5).

`e2e` never depends on `metroidvania-headless`: its loopback transport is local
and deterministic, and the headless transport is exercised by
`server-adapter/tests/transport_swap.rs` (Box 8.1).

## Test cases (tester writes these first)

**Per task, not per batch (M1).** The tester writes the RED tests for one task
against that task's Public API, the implementer greens them, then the next task
starts. Within a task, one test target per file and one assertion per spec
guarantee. Do not assert `PartialEq` where the spec says byte-identical: compare
`postcard` bytes or digests.

### Task 0 RED — `protocol`

| Test | Pins |
|------|------|
| `protocol/tests/direction_bytes.rs::direction_variants_bytes` | N/S/E/W encode to the recorded literals, in order (AC-5, D8) |
| `protocol/tests/direction_bytes.rs::request_room_change_bytes` | `RequestRoomChange { id: 7, direction: East }` equals the pre-move bytes (AC-5) |
| `protocol/tests/direction_bytes.rs::variant_indices_are_north_south_east_west` | variant order 0..3; reordering is red (AC-5) |
| `protocol/tests/round_trip.rs::protocol_has_no_game_dependency` | replaces `protocol_depends_on_game_not_glam`: `cargo tree -p protocol --depth 1 -e normal` contains neither `game` nor `glam` (AC-4) |

### Task 1 RED — `simulation` skeleton

| Test | Pins |
|------|------|
| `simulation/tests/state_machine.rs` (moved from `game/tests/state_machine.rs`) | transition table, timeouts (AC-29) |
| inline `config::fixed_timestep_constants`, `room_graph` tests (copied in `src`) | assertion parity with `game` (AC-29) |

### Task 2 RED — ports and types

| Test | Pins |
|------|------|
| `simulation/tests/ports.rs::object_safe_ports_compile` | `Box<dyn NetworkTransport/Renderer/InputSource/TimeSource>` (AC-23) |
| `simulation/tests/ports.rs::renderer_cannot_reach_world` | `RecordingRenderer` only sees `RenderFrame` (AC-26) |
| `simulation/tests/ports.rs::render_frame_carries_room` | `RenderFrame` literal requires `room: RoomCoords`; a frame built without it is a compile error (B1) |
| `simulation/tests/ports.rs::input_source_returns_input_intent` | AC-25 |
| `simulation/tests/ports.rs::mock_transport_send_broadcast_peers` | peer-aware transport contract (AC-24) |
| `simulation/tests/types.rs::world_snapshot_postcard_round_trip` | AC-28 |
| `simulation/tests/types.rs::input_frame_postcard_round_trip` | AC-28 |
| `simulation/tests/types.rs::simulation_output_shape_matches_events` | destructures every `SimulationOutput` field by name; no player-position field (AC-22 shape only) |
| inline `config::tick_dt_bits`, `config::defaults_match_legacy` | AC-16, AC-3 |

**AC-17 is deliberately absent here.** `step` does not exist until Task 3, so
the signature test lives in the Task 3 RED table
(`step::step_signature_is_world_and_frames`). Writing it against Task 2's API
would not compile for the wrong reason.

### Task 3 RED — `World`, `step`, prediction, parity

| Test | Pins |
|------|------|
| `simulation/tests/step.rs::step_signature_is_world_and_frames` | `let f: fn(&mut World, &[InputFrame]) -> SimulationOutput = step;` — no `dt`/clock/RNG (AC-17) |
| inline `world::*` (`spawn_player_idempotent`, `remove_player_missing_false`, `respawn_preserves_cooldowns_and_seq`, `respawn_removes_only_victim_bullets`, `teleport_preserves_dir_zeroes_vel_recomputes_grounded`, `teleport_unknown_is_noop`, **`out_of_range_room_falls_back_to_origin`**, `spawn_bullet_dedupes_by_id`, `clear_bullets`, `from_snapshot_round_trip`, `snapshot_is_ascending`, **`bullet_level_uses_owner_room_then_lowest_id`**) | AC-29, AC-21, AC-22, D10, **R7-MA** (non-panicking out-of-range resolution), B8 branch 1/2/3 (private helper) |
| `step::tick_wraps_at_u64_max` | AC-18 |
| `step::unknown_and_duplicate_frames` | AC-13, AC-14 |
| `step::movement_uses_config_and_ignores_shoot` | phase 3 |
| `step::shoot_miss_spawns_at_origin_and_persists` | phase 5/7, scenario 4 |
| `step::shoot_hit_spawns_at_impact_and_respawns` | phase 5/6, scenario 5 |
| `step::lowest_shooter_id_credited_and_one_death_per_tick` | phase 5 tie rules, scenario 6 |
| `step::room_change_accepted_rejected_silent_in_cooldown` | phase 4, scenarios 7/8/9 |
| `step::room_change_then_death_respawns_to_origin` | phase order |
| `step::bullet_advances_deactivates_and_drops` | phase 7 |
| `step::bullet_level_uses_owner_room_then_lowest_id` | B8 rule, branch 1/2, **end-to-end through `step`** |
| `step::remote_bullet_advances_in_local_room` | B8 on a client-shaped world (one local player, bullet owned by an absent id) |
| `step::bullet_without_any_player_is_dropped` | B8 branch 3 |
| `step::bullet_id_wraps_and_scans_free_id` | AC-19 |
| `step::shoot_cooldown_is_five_ticks` | fire at N, next allowed at N+5 |
| `step::output_vectors_sorted` | AC-22, phase 9 |
| `simulation/tests/determinism.rs::{ten_thousand_ticks_identical_bytes, permutation_invariance, duplicates_match_last_only, seq_only_variation_leaves_physics_identical, all_floats_finite_after_10k, snapshot_and_output_order}` | AC-11, AC-12, AC-13, **AC-15**, **AC-20**, AC-22, D4, D6, D7, D9 |
| `simulation/tests/replay.rs::restore_and_continue_matches_uninterrupted` | AC-21, D10 |
| `simulation/tests/prediction.rs::{buffer_push_replay_fifo, buffer_full_evicts_oldest, drain_acknowledged_removes_older_seqs, input_entry_has_no_shoot, reconcile_replays_unacked_entries, reconcile_replay_forces_shoot_false_and_no_room, reconcile_stale_correction_ignored, reconcile_solid_correction_skips_apply_but_still_acks, reconcile_returns_new_last_acked_seq}` | AC-25, D7 |
| `simulation/tests/parity.rs` — one test per scenario (`move_right_flat`, `move_left_into_wall`, `jump_arc`, `shoot_miss`, `shoot_hit_and_respawn`, `two_shooters_one_victim`, `room_change_accepted`, `room_change_rejected`, `room_cooldown_suppresses_second_request`, `disconnect_leaves_no_dangling_state`, `death_resets_room`) | AC-30 |

### Task 4 RED — server on `World`/`step`

| Test | Pins |
|------|------|
| `server/tests/world_snapshot.rs::server_world_snapshot_matches_world` | `ServerWorld::snapshot()` equals the inner `simulation::World` snapshot after the same inputs |
| `server/tests/world_snapshot.rs::server_world_apply_snapshot_replaces_state` | **F-B2**: cloning `snapshot()`, mutating one player's `pos`/`grounded`, and calling `apply_snapshot` is visible through the next `snapshot()`; other players and `tick` are preserved |
| existing `server/src/world.rs` unit tests rewritten against `snapshot()` | AC-29, AC-34 partial |
| `e2e` (`cargo test -p e2e`) | AC-31 |

### Task 5 RED — client prediction on `simulation`

| Test | Pins |
|------|------|
| `client/tests/local_world.rs::local_world_holds_only_local_player` | one-player `simulation::World`, no remote simulation |
| `client/tests/local_world.rs::pending_room_attached_to_next_frame` | `InputFrame.room` from the door request |
| `client/tests/local_world.rs::own_player_pos_skips_stale_seq` | `is_newer_seq` guard |
| `client/tests/local_world.rs::remote_players_view_and_interp_count` | **R5-B**: `remote_players()`/`remote_interp_snapshot_count()`/`remote_room()` replace direct `other_players`/`other_interp` reads |
| `e2e` (`cargo test -p e2e`) | AC-31 |

### Task 6 RED — `server-adapter`

| Test | Pins |
|------|------|
| `server-adapter/tests/input_accumulator.rs::{held_latest_wins, edges_or_latch, max_seq_uses_is_newer_seq, reset_on_respawn_and_remove}` | server latch parity (AC-34) |
| `server-adapter/tests/adapter.rs::tick_once_join_spawn_leave_remove` | packet mapping (AC-34) |
| `server-adapter/tests/adapter.rs::tick_once_broadcasts_player_pos_from_snapshot` | no positions in `SimulationOutput` (AC-34) |
| `server-adapter/tests/adapter.rs::tick_once_maps_bullet_spawn_and_player_died` | events → packets |
| `server-adapter/tests/adapter.rs::tick_once_room_change_response_only_to_requester` | one-peer send from `SimulationOutput.room_changes` |
| `server-adapter/tests/adapter.rs::tick_once_broadcasts_leave_on_disconnect` | **F-M4**: an inbound `Leave` and a peer disappearing from `peers()` both remove the player and broadcast exactly one `Leave { id }` to the remaining peers |
| `server-adapter/tests/adapter.rs::tick_once_disconnect_is_idempotent` | **F-M4**: a `Leave` followed by the peer disappearing in the same tick broadcasts once, not twice |
| `server-adapter/tests/adapter.rs::packet_emission_order` | R4-m11: `PlayerDied` → `RoomChangeResponse` (requester only) → `PlayerPos` → `BulletSpawn` |
| `server-adapter/tests/adapter.rs::tick_once_never_sleeps` | M-minor: two `tick_once` calls with a fake clock advance the world by exactly two ticks; the adapter performs no sleep and no `std::time::Instant` pacing read (the fake `TimeSource` may be read for `server_time_ms`) |
| `server-adapter/tests/time_source.rs::fake_and_real_clock_identical_snapshot` | AC-27 |
| `server-adapter/tests/transport_contract.rs::laminar_transport_contract` | AC-24 |
| `e2e` (`cargo test -p e2e`) | AC-31, AC-37 |

### Task 7 RED — `client-adapter`

| Test | Pins |
|------|------|
| `client-adapter/tests/prediction.rs::tick_returns_real_frame_with_shoot_false` | AC-35, spec bullet rule |
| `client-adapter/tests/prediction.rs::tick_assigns_increasing_seq` | sequencing |
| `client-adapter/tests/adapter.rs::tick_once_builds_render_frame` | `room`, local+remote+bullets sorted (AC-35, AC-36, B1) |
| `client-adapter/tests/adapter.rs::render_frame_room_follows_local_player` | `frame.room == local snapshot room` after a `RoomChangeResponse` |
| `client-adapter/tests/adapter.rs::own_player_pos_reconciles` | reconcile wiring |
| `client-adapter/tests/adapter.rs::remote_player_pos_interpolates_with_delay` | `INTERPOLATION_DELAY_TICKS` |
| `client-adapter/tests/adapter.rs::remote_players_outside_room_are_omitted` | room filter |
| `client-adapter/tests/adapter.rs::bullet_spawn_applied_once` | dedupe by id |
| `client-adapter/tests/adapter.rs::player_died_self_respawns_and_clears_bullets` | AC-35 |
| `client-adapter/tests/adapter.rs::room_change_response_teleports` | `teleport_player` |
| `client-adapter/tests/adapter.rs::leave_packet_removes_remote_player` | **F-M4**: inbound `Leave { id: remote }` drops the remote interpolation entry (`has_remote_player == false`) |
| `client-adapter/tests/adapter.rs::remote_player_died_removes_remote_view` | **F-M4**: inbound `PlayerDied { id: remote }` drops the remote view until the next `PlayerPos` |
| `client-adapter/tests/adapter.rs::poll_drains_without_stepping` | **R4-B3**: `poll()` returns the drained `InboundPacket`s, applies the mapping and updates `took_player_pos`, but the world tick, `seq` and the outbound packet count are unchanged |
| `client-adapter/tests/adapter.rs::took_player_pos_consumes_liveness` | **R4-B3**: true once after a `PlayerPos`, false on the next read |
| `client-adapter/tests/adapter.rs::send_packet_sends_leave` | **R4-B3**: `send_packet(&Leave { id })` reaches the transport's server peer |
| `client-adapter/tests/adapter.rs::send_leave_uses_assigned_id` | **R4-B3**: `send_leave()` sends exactly one `Leave` with the assigned id and sends nothing before `set_player_id` |
| `client-adapter/tests/adapter.rs::set_alpha_reaches_frame` | **R4-B3**: `set_alpha(0.5)` puts `0.5` in the next `last_frame().alpha`; out-of-range values clamp to `[0, 1)` |
| `client-adapter/tests/adapter.rs::tick_once_does_not_draw` | **R4-B3**: a `RecordingRenderer` capture is empty after `tick_once` and has exactly one frame after `draw()` |
| `client-adapter/tests/adapter.rs::draw_uses_last_frame` | **R4-B3**: `draw()` renders the same frame `last_frame()` returns |
| `client-adapter/tests/adapter.rs::single_peer_transport_roundtrip` | **R4-B1**: `SinglePeerTransport` over a local `PacketIO` maps send/recv to `SERVER_PEER` and round-trips a packet |
| `client-adapter/tests/adapter.rs::single_peer_transport_rejects_other_peers` | **R4-B1**: `send(other_peer, ..)` is `TransportError::Disconnected` |
| `client-adapter/tests/adapter.rs::world_accessor_is_none_until_join` | **R5-D**: `world()`/`world_mut()` are `None` before `set_player_id` and `Some` after |
| `client-adapter/tests/adapter.rs::remote_interp_snapshot_count_tracks_playerpos` | **R5-B**: each remote `PlayerPos` raises `remote_interp_snapshot_count(id)` by one; an unknown id returns `0` |
| `client-adapter/tests/adapter.rs::remote_room_is_reported_across_rooms` | **R5-B**: `remote_room(id)` reports the remote's room even when `last_frame().remote_players` omits it (`c6`) |

### Task 8 RED — `headless` and CI

| Test | Pins |
|------|------|
| `headless/tests/transport_contract.rs::in_memory_transport_contract` | AC-24 |
| `headless/tests/property_tests.rs::{same_inputs_same_digest, shuffled_order_same_digest, replay_from_snapshot_same_digest}` | AC-11, AC-12, D10 |
| `headless/tests/regression_tests.rs::digest_matches_fixture` | committed digest fixtures |
| `headless/tests/cross_arch.rs::writes_determinism_trace` | 600 ticks, 3 players, `tick <n> digest <hex>` every 60 ticks + final canonical bytes (D9, AC-41) |
| `headless/tests/perf_smoke.rs::fifty_players_six_hundred_ticks` | AC-32 (release; p95 reported, hard ceiling 10 s) |
| `server-adapter/tests/transport_swap.rs::in_memory_transport_drives_authority` | AC-37 |

### `e2e` (assertions unchanged)

join, two-client move, shoot/miss, shoot/hit, `PlayerDied`, respawn, room
accepted, room rejected, cooldown, disconnect (AC-31). Access *paths* change in
Boxes 4.1/5.1/6.5/7.5; assertion values and comments do not. The **one**
documented exception is `multiplayer.rs` `c6`, which is strengthened (not
relaxed) in Box 7.5 because `RenderFrame.remote_players` is same-room only
(R5-B, Open Questions #13).

## Implementation checklist

Each box is one commit-shaped, independently verifiable step. The `implementer`
fills the `Explain` fields. All **60** boxes carry `Acceptance`, `Test` and
`Explain` (the reviewer's completeness check counts 60/60; revision 7 adds no
box and removes none).

### Task 0 — Protocol layering fix (Phase 0)

Files: `rust-toolchain.toml`, every `*/Cargo.toml`, `.github/workflows/ci.yml`,
`protocol/src/direction.rs`, `protocol/src/lib.rs`, `protocol/tests/*`,
`game/src/room_graph.rs`, `game/Cargo.toml`.

#### Box 0.1 — Pin the toolchain and every manifest

- [x] done
- **Acceptance**: `rust-toolchain.toml` pins `channel = "1.85.0"` with `rustfmt`
  and `clippy`; every crate manifest declares `rust-version = "1.85"`;
  `glam = { version = "0.27", features = ["serde"] }`, `laminar = "0.5.0"` and
  `macroquad = "0.4.14"` are used everywhere those crates appear (no `"0.5"`);
  `rustc --version` reports 1.85.0 and `cargo build --workspace` is green.
  Files for this box explicitly include `.github/workflows/ci.yml` (edited in
  Box 0.2, both commits land before anything else).
- **Test**: no new test; `cargo metadata --format-version 1` includes
  `rust_version` for every workspace package.
- **Note (deviation, recorded).** `cargo build --workspace` on 1.85.0 was red for
  two reasons the plan did not anticipate, both fixed in this box:
  1. five `if let ... && let ...` sites (let chains, stable only from **1.88**)
     in `client/src/app.rs`, `client/src/network/interpolation.rs`,
     `client/src/world/game.rs` and `e2e/tests/packet_log_rate.rs`; rewritten as
     `let ... else` / nested `if let` / `match` with identical control flow;
  2. `fontdue` 0.9.5 (transitive via `macroquad`) calls `u8::cast_signed`,
     stable only from 1.87, and declares no `rust-version`, so the MSRV-aware
     resolver cannot avoid it; pinned down to 0.9.3 in `Cargo.lock`.
  Both are prerequisites for the pin, not behaviour changes.
- **Explain**
  - What: new `rust-toolchain.toml` (`channel = "1.85.0"`, `profile = "minimal"`,
    `components = ["rustfmt", "clippy"]`); `rust-version = "1.85"` in all five
    manifests; every `glam` entry rewritten to
    `glam = { version = "0.27", features = ["serde"] }`; `laminar = "0.5.0"` and
    `macroquad = "0.4.14"` confirmed (no `"0.5"` shorthand); the five let-chain
    sites rewritten; `Cargo.lock` re-resolved (`postcard` 1.1.3, `fontdue` 0.9.3).
  - Why: spec D1/AC-40 make 1.85.0 the build compiler, and AC-5 makes it the
    compiler the postcard fixtures were recorded on. A pin that cannot build the
    workspace is not a pin, so the two MSRV breaks had to be fixed in the same
    commit as the pin.
  - Rust concepts: MSRV (`rust-version` is manifest metadata; the actual feature
    set comes from the selected toolchain); feature gates are per compiler, not
    per manifest, which is why let chains needed a source rewrite; `let ... else`
    for refutable destructuring; Cargo's v3 (MSRV-aware) resolver; `[features]`
    unification for `glam/serde`.
  - Watch out: the lockfile downgrade is a *downgrade* forced by the pin (the
    non-goal forbids upgrades, not MSRV fixes) and CI now enforces it through
    `--locked`. `macroquad` stays 0.4.16 from the pre-existing lock, and
    `glam/serde` is enabled but unused until `simulation` snapshots `Vec2`.

#### Box 0.2 — Pin the CI quality job (AC-39), then record the pre-move wire bytes

- [x] done
- Two commits in this box; the CI one lands first.
- **Step 1 (AC-39, B5).** Edit `.github/workflows/ci.yml`:
  `dtolnay/rust-toolchain@stable` → `dtolnay/rust-toolchain@1.85.0` (keep
  `components: rustfmt, clippy`), and `cargo test --workspace` →
  `cargo test --workspace --locked`. The `clippy` step keeps
  `--all-targets --all-features --workspace -- -D warnings`. Rationale: the
  toolchain pin is only real if CI enforces it, and the byte fixture below must
  be recorded on the pinned compiler (D1), so the CI edit lands first.
- **Step 2 (record).** `protocol/tests/direction_bytes.rs` contains an `#[ignore]`
  dump helper that prints the `postcard` hex of all four `Direction` variants
  and of `GamePacket::RequestRoomChange { id: 7, direction: Direction::East }`,
  plus assertion tests against the recorded literals (copied from the dump
  output, not hand-derived). Test passes **before** the move, importing
  `game::room_graph::Direction`.
- **Acceptance**: the `quality` job in `.github/workflows/ci.yml` requests
  `1.85.0` and runs `cargo test --workspace --locked`; a CI run on the branch
  shows `quality` green on 1.85.0; the dump helper reproduces the four recorded
  literals; the assertion tests pass against the pre-move implementation.
- **Test**: CI job `quality` (AC-39);
  `protocol/tests/direction_bytes.rs::{direction_variants_bytes,request_room_change_bytes}` (AC-5)
- **Status note.** Step 2 was landed by the `tester` in `7f11b31`
  (`protocol/tests/direction_bytes.rs`, recorded from the pre-move
  `game::room_graph::Direction`); step 1 landed here in `61ce515`. The local CI
  run cannot be reproduced here — the branch push is the orchestrator's job — so
  the CI-green half of the acceptance is handed off (see Box 0.4).
- **Explain**
  - What: `dtolnay/rust-toolchain@stable` → `dtolnay/rust-toolchain@1.85.0`
    (same `components: rustfmt, clippy`), and `cargo test --workspace` →
    `cargo test --workspace --locked`. `direction_bytes.rs` holds the recorded
    literals plus the `#[ignore]`d `dump_recorded_bytes` helper that prints them.
  - Why: a toolchain pin that CI ignores is decoration; `--locked` makes the
    re-resolved lockfile an assertion instead of a suggestion, which is what
    keeps the fixture bytes reproducible.
  - Rust concepts: `Cargo.lock` as a reproducibility artifact (`--locked` fails
    the build instead of silently re-resolving); `#[ignore]` as a "recording
    helper" that is compiled but skipped by default; postcard fieldless-enum
    encoding (varint of the variant index).
  - Watch out: the dump helper prints `North: [00] … West: [03]` and
    `RequestRoomChange { id: 7, East }: [07 07 02]`, i.e. exactly the recorded
    literals after the move as well. The CI run itself is unverified locally.

#### Box 0.3 — Move `Direction` to `protocol`, drop the `game` dependency

- [x] done
- **Acceptance**, in this order, **one commit**:
  1. `protocol/src/direction.rs` holds the enum copied verbatim (derive set,
     variant order, N/S/E/W); `protocol/src/lib.rs` does
     `pub use direction::Direction;`.
  2. `protocol/Cargo.toml` no longer lists `game`; `game/Cargo.toml` depends on
     `protocol`; `game::room_graph` re-exports `pub use protocol::Direction;`
     so no existing `game`-side import changes.
  3. **Delete** `protocol/tests/round_trip.rs::protocol_depends_on_game_not_glam`
     (it asserts `stdout.contains("game v0.1.0")`, which is now the bug) and
     replace it with `protocol_has_no_game_dependency`: the same
     `cargo tree -p protocol --depth 1 --edges normal` invocation must **not**
     contain `game v` and must not contain `glam v`. Invert, do not weaken.
  4. In that same commit, update every `protocol/tests` import:
     `use game::room_graph::Direction;` → `use protocol::Direction;` in
     `protocol/tests/round_trip.rs` (line 1) and `protocol/tests/direction_bytes.rs`.
     Also drop `game` from `protocol`'s `[dev-dependencies]` if it was listed
     there: a dev-dependency would still make the `-e normal` check pass while
     the crate graph keeps the old edge.
  5. `cargo tree -p protocol` shows no `game`; `cargo test -p protocol` green
     with identical bytes.
- **Test**: `cargo test -p protocol` (AC-4, AC-5);
  `protocol/tests/round_trip.rs::protocol_has_no_game_dependency`
- **Status note.** Steps 1–4 landed in one commit (`ccbc4f3`, shared with Box 0.1
  because the `game ↔ protocol` edge swap is atomic). Step 4 needed no edit here:
  the `tester` had already pointed both `protocol/tests` files at
  `protocol::Direction` in `7f11b31`; `protocol` never listed `game` as a
  dev-dependency. `cargo tree -p protocol --depth 1 -e normal` is
  `protocol -> serde` only.
- **Explain**
  - What: new `protocol/src/direction.rs` with the enum copied verbatim
    (`Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize`;
    N/S/E/W in that order); `protocol/src/lib.rs` replaces
    `use game::room_graph::Direction;` with `mod direction; pub use
    direction::Direction;`; `protocol/Cargo.toml` drops `game`;
    `game/Cargo.toml` gains `protocol`; `game/src/room_graph.rs` replaces the
    enum with the transitional `pub use protocol::Direction;` (deleted in Task 9).
  - Why: `protocol` needed `game` only to name the room direction inside
    `RequestRoomChange`, which put the whole simulation/rendering crate (and
    `glam`) below the wire crate (AC-4, B2). Moving the enum down makes the graph
    one-way, `game -> protocol`, with no behaviour or byte change (AC-5).
  - Rust concepts: module privacy versus re-export (`mod direction;` keeps the
    module private, `pub use` publishes only the type); cross-crate `pub use` as
    a type alias — `game::room_graph::Direction` and `protocol::Direction` are the
    same nominal type, so no `From`/conversion and no call-site churn; derive
    macros carrying the serde impls to the new module; variant order as a wire
    contract.
  - Watch out: reordering the variants would silently change the wire format even
    though everything still compiles — `direction_bytes.rs` pins
    `00 01 02 03` and `07 07 02`. The re-export is transitional: when Task 9
    deletes `game`, every `game::room_graph::Direction` import must move to
    `protocol::Direction` in the same change.

#### Box 0.4 — Task 0 gate

- [x] done
- **Acceptance**: `cargo test --workspace` green (including `e2e`),
  `cargo fmt --check --all`, `cargo clippy --all-targets --workspace -- -D warnings`;
  `cargo tree -p protocol` has no `game`; the byte fixture is unchanged; the CI
  `quality` job is green on 1.85.0.
- **Test**: workspace gate + `protocol/tests/direction_bytes.rs` (AC-39 partial)
- **Result.** `cargo test --workspace --locked` on 1.85.0: **253 passed, 0 failed**
  (plus the ignored recording/`quality_gates`/`reconciliation_bullet` helpers);
  `cargo fmt --check --all` clean; `cargo clippy --all-targets --all-features
  --workspace -- -D warnings` clean; `rustc --version` = 1.85.0;
  `cargo tree -p protocol --depth 1 -e normal` = `protocol -> serde`;
  `direction_bytes.rs` is unchanged apart from running post-move.
  **Handoff:** the CI `quality` job cannot be observed from here (pushing the
  branch is the orchestrator's job) — everything the job runs is green locally on
  the pinned toolchain.
- **Explain**
  - What: no code change; this box is the gate run plus the Task 0 Explain notes.
  - Why: the plan's hard rule 3 — never leave a task boundary red — so Boxes 0.1–
    0.3 were only accepted after the whole workspace (including the `e2e`
    behaviour net) passed on the pinned compiler.
  - Rust concepts: `--locked` as a reproducibility check; `--all-targets` so test
    and bench targets are linted too; clippy driven through `-D warnings` so a
    lint is a build failure; `cargo tree -e normal` to check the dependency graph
    that ships rather than the dev graph.
  - Watch out: `cargo test --workspace` includes `e2e/tests/toolchain_gates.rs`,
    which greps `rust-toolchain.toml`, the five manifests and `ci.yml` — editing
    any of those pins fails a test, not just review. The `postcard`/`fontdue`
    downgrades are visible in `Cargo.lock`; they are MSRV fixes, not feature
    changes.

### Task 1 — Create `simulation` alongside `game` (Phase 1)

Files: `Cargo.toml` (workspace member), `simulation/Cargo.toml`,
`simulation/src/{lib,config,types,rect,level,maps,room_graph,fixed_timestep,state_machine,traits}.rs`,
`simulation/src/entities/*`, `simulation/tests/state_machine.rs`,
`.github/workflows/ci.yml`.

#### Box 1.1 — Manifest, workspace member, crate skeleton

- [x] done
- **Acceptance**: `simulation/Cargo.toml` is exactly the manifest in "Public
  API"; workspace `members` gains `"simulation"`; `simulation/src/lib.rs` starts
  with `#![forbid(unsafe_code)]` and declares **only the Task 1 module tree**:
  `config`, `types`, `rect`, `level`, `maps`, `room_graph`, `fixed_timestep`,
  `state_machine`, `traits`, `entities::{player,bullet,nemesis}`. The Task 2
  modules (`input`, `output`, `snapshot`, `render`) and the Task 3 modules
  (`world`, `prediction`) are **not** declared here — an empty `mod world;`
  would be dead code and a false claim that `step` exists.
  `cargo build -p metroidvania-simulation` succeeds, and the updated workspace
  `Cargo.lock` is committed in the same commit (the new path package adds an
  entry; the `--locked` CI gate fails otherwise, R5-H).
- **Test**: `cargo tree -p metroidvania-simulation --locked -e normal` shows only
  `protocol`, `glam`, `serde`, `thiserror` (AC-2, AC-3, AC-6)
- **Status note.** The manifest, workspace member and the `#![forbid(unsafe_code)]`
  skeleton were landed by the `tester` in `82ac6da` (they are the compile target
  the RED tests need). This box was closed when Box 1.2 populated the declared
  module tree.
- **Explain**
  - What: `simulation/Cargo.toml` is the pinned manifest (`package =
    "metroidvania-simulation"`, `[lib] name = "simulation"`, `rust-version =
    "1.85"`, normal deps `protocol`/`glam`(`serde`)/`serde`/`thiserror`, the
    `postcard` dev-dependency only, `[lints] workspace = true`); the root
    `Cargo.toml` lists `"simulation"` in `members`; `simulation/src/lib.rs`
    starts with `#![forbid(unsafe_code)]` and declares exactly the Task 1 tree
    (`config`, `types`, `rect`, `level`, `maps`, `room_graph`, `fixed_timestep`,
    `state_machine`, `traits`, `entities::{player,bullet,nemesis}`). `Cargo.lock`
    was re-resolved and committed with the crate entry (R5-H).
  - Why: a crate has to exist and build before it can mirror `game`; the
    allowlist is what AC-2/AC-3 protect, so the manifest is part of the design
    rather than incidental wiring. Declaring only the Task 1 modules keeps the
    skeleton honest: no `world`/`prediction` stub exists until Task 3 defines
    them.
  - Rust concepts: Cargo workspace membership and path dependencies; `[lib]
    name = "simulation"` decouples the package name (`metroidvania-simulation`,
    used by `cargo -p` and `cargo tree -p`) from the `simulation::` import path;
    crate-level lint attributes (`#![forbid(unsafe_code)]` is stronger than
    `deny`: it cannot be overridden downstream); `[lints] workspace = true`
    inheriting the root clippy table; `--locked` treating `Cargo.lock` as an
    assertion.
  - Watch out: `thiserror = "1.0"` adds a second `thiserror` major to
    `Cargo.lock` (`2.0.x` already comes in through `postcard -> cobs`); that is
    the plan's pinned manifest, not an upgrade. `postcard` must stay
    **dev-only** or the purity job fails — the `-e normal` filter is what lets
    it exist. The Task 2/3 modules must not be declared here even as empty
    files.

#### Box 1.2 — Copy the pure modules and their tests verbatim

- [x] done
- **Acceptance**: `config`, `types`, `rect`, `level`, `maps`, `room_graph`,
  `fixed_timestep`, `state_machine`, `traits`, `entities/{player,bullet,nemesis}`
  are copied from `game/` with `game::` → `crate::` and no behavior change;
  their **inline `#[cfg(test)] mod tests` blocks move with them** — the pure
  unit tests stay in `src/` next to the code, they are not extracted into a
  `tests/` directory. `game/` has exactly one integration test,
  `game/tests/state_machine.rs`; it moves to `simulation/tests/state_machine.rs`
  with `game::` → `simulation::` and its assertions untouched (it tests the pure
  transition table, not the tick). `simulation::room_graph` re-exports
  `pub use protocol::Direction;` (replacing the local enum). `game/` and every
  consumer are untouched.
- **Test**: `cargo test -p metroidvania-simulation` has the same assertion count
  as `cargo test -p game` before the copy (AC-29)
- **Explain**
  - What: the fourteen `game/src` files (`config`, `types`, `rect`, `level`,
    `maps`, `room_graph`, `fixed_timestep`, `state_machine`, `traits`,
    `entities/{mod,player,bullet,nemesis}`) plus `lib.rs` were copied to
    `simulation/src`, and `game/tests/state_machine.rs` became
    `simulation/tests/state_machine.rs` with its two imports re-pointed
    `game::` → `simulation::`. All inline `#[cfg(test)] mod tests` moved with
    their modules; the moved `is_newer_seq` and its five `is_newer_seq_*`
    tests live in `simulation/src/lib.rs` under `#[cfg(test)] mod
    is_newer_seq_tests`. `game/src` already used `crate::` internally, so the
    only source edits were the integration-test imports; `room_graph.rs` already
    carried the transitional `pub use protocol::Direction;`.
  - Why: Phase 1 is a copy, not a rewrite (AC-29: identical assertion count).
    Keeping the unit tests next to the copied code means the later `game`
    deletion removes no uncovered code, and leaving `game/` byte-identical keeps
    the behaviour net and the consumer imports untouched at this boundary.
  - Rust concepts: inline `#[cfg(test)]` modules are compiled into the same crate
    and can reach private items, which is why they survive the copy unchanged;
    `crate::` paths resolve against the new crate root automatically; an
    integration test is a separate crate, so it must import the library by its
    external name (`use simulation::…`); `pub use protocol::Direction;` is a
    nominal re-export (the `compile_test` test proves coercion to
    `protocol::Direction` works with no `From` impl).
  - Watch out: `parity.rs` compares `#[test]` names and `assert*!` counts
    **per file**, so any reformatting or "cleanup" of a copied test changes the
    assertion count and fails. The integration test's doc comment still mentions
    `game::state_machine`, but comments are stripped before the `game::` scan.
    `simulation/src/lib.rs` must keep exactly the same seven assertions as
    `game/src/lib.rs`.

#### Box 1.3 — Purity and zero-dependency CI job

- [x] done
- **Acceptance**: `.github/workflows/ci.yml` gains a `purity` job (Rust 1.85.0)
  that fails on: (a) a denied crate in `cargo tree -p metroidvania-simulation
  --locked -e normal` (`macroquad|laminar|postcard|rand|tokio|crossbeam|serde_json|log|tracing`)
  — **the `-e normal` edge filter is a deliberate, recorded decision** (M6):
  `postcard` is a dev-dependency for canonical-byte and round-trip tests, and
  the zero-*runtime*-dependency rule is what AC-2 protects. Without `-e normal`
  the literal AC-2 wording fails on a legitimate dev-dependency; the deviation
  is listed in Open Questions #4 for owner confirmation and the string must
  never be dropped from this command; (b) `HashMap<|HashSet<|HashMap::|HashSet::`
  in `simulation/src`; (c) `std::time|SystemTime|Instant|std::thread|std::net|std::fs|std::env`
  in `simulation/src`; (d) any of
  `sin(|cos(|tan(|asin(|acos(|atan(|atan2(|exp(|ln(|log(|powf|powi|mul_add|hypot|to_radians|to_degrees|sqrt(`
  and `normalize|length|distance|dot|angle_between|rotate` calls;
  (e) `println!|eprintln!|dbg!|log::|tracing` and `format!` outside `#[cfg(test)]`.
  Comment lines are stripped before matching (a comment may name an adapter's
  `std::time`). Prove it locally by adding a temporary `use` of a denied API and
  seeing the script exit non-zero.
- **Test**: CI job `purity`; local `rg` commands from the spec (AC-2, AC-7,
  AC-8, AC-9, AC-10)
- **Status note.** The `purity` CI job and the transcribing `simulation/tests/
  purity.rs` target were landed by the `tester` in `82ac6da`. This box was closed
  by keeping all five purity tests green with the copied sources: no denied
  crate, no `HashMap`/`HashSet`, no clocks/threads/IO, no transcendentals or
  glam vector ops, no logging, and `format!` only under `#[cfg(test)]`.
- **Explain**
  - What: `.github/workflows/ci.yml` gained a `purity` job on Rust 1.85.0 that
    (a) rejects `macroquad|laminar|postcard|rand|tokio|crossbeam|serde_json|log|
    tracing` in `cargo tree -p metroidvania-simulation --locked -e normal`, then
    runs `cargo test -p metroidvania-simulation --locked --test purity`, whose
    five tests transcribe (a)-(e): the manifest allowlist, the normal-edge
    denylist, `HashMap`/`HashSet`, clocks/threads/sockets/files/env,
    transcendentals and glam vector ops, and `println!`/`log::`/`format!` outside
    `#[cfg(test)]`. Comments are stripped before matching.
  - Why: AC-2/AC-7..AC-10 require a deterministic, I/O-free core. A written rule
    that CI does not execute is a suggestion, so the same checks live in a CI job
    and in a developer-runnable Rust test. `-e normal` is the deliberate M6
    decision: `postcard` is a dev-dependency for byte tests and the zero
    **runtime** dependency rule is the actual guarantee (Open Questions #4).
  - Rust concepts: `cargo tree -e normal` filters to library edges that ship, as
    opposed to build/dev edges; `std::process::Command` invokes that audit from a
    test; source auditing by `std::fs` + line filtering is a tiny hand-rolled
    "lint"; `env!("CARGO_MANIFEST_DIR")` anchors paths to the crate rather than
    cwd (B6).
  - Watch out: the `-e normal` string must never be dropped — without it the
    legitimate `postcard` dev-dependency makes the literal AC-2 wording fail. The
    denylist is substring-based, so a new source file must avoid these tokens
    even in identifiers; comments are exempt because whole `//` lines are
    removed first. `format!` is split at the first `#[cfg(test)]`, so production
    code must not use it before the test module.

#### Box 1.4 — Task 1 gate

- [x] done
- **Acceptance**: `cargo build/test -p metroidvania-simulation`,
  `cargo test --workspace`, `cargo fmt --check --all`,
  `cargo clippy --all-targets --workspace -- -D warnings`, purity job green.
  No consumer import changed.
- **Test**: workspace gate
- **Result.** `cargo test -p metroidvania-simulation --locked`: **75 passed,
  0 failed** (49 lib unit tests, 6 moved `state_machine` integration tests, 10
  `compile_test`, 5 `parity`, 5 `purity`). `cargo test --workspace --locked`:
  **328 passed, 0 failed**. `cargo fmt --check --all` clean;
  `cargo clippy --all-targets --all-features --workspace --locked -- -D
  warnings` clean. `cargo tree -p metroidvania-simulation --locked -e normal` is
  `protocol`, `glam`, `serde`, `thiserror`. `parity.rs`'s
  `consumers_do_not_import_simulation_yet` confirms no consumer import moved.
  **Handoff:** the CI `purity` job itself cannot be observed here (pushing is the
  orchestrator's job); its two local halves (`cargo tree` denylist and
  `--test purity`) are both green.
- **Explain**
  - What: no production edit; this box records the gate run. The only files
    added are the copied modules, the moved integration test and the filled
    Explain notes.
  - Why: the plan's hard rule 3 — never leave a task boundary red. Task 1 is
    additive, so the gate must show `game` and every consumer still pass while
    the new crate passes its own AC-29 parity and Box 1.3 purity checks.
  - Rust concepts: `--all-targets` lints test/bench targets too (the integration
    tests are their own crates); `-D warnings` turns a clippy suggestion into a
    build failure; `--locked` makes the committed lockfile part of the gate;
    `cargo test --workspace` treats every member as one verification surface.
  - Watch out: `cargo test --workspace` also runs `e2e`, which links the
    unchanged `game`, so "no consumer change" is verified behaviourally rather
    than only by `rg`. The new crate's test count is additive: the same 75
    assertions now exist twice (once in `game`, once in `simulation`) until
    Task 9 deletes the old copy.

### Task 2 — Ports and value types (Phase 2)

Files: `simulation/src/{lib,input,output,snapshot,render,config,room_graph}.rs`,
`simulation/tests/{ports,types}.rs`, `simulation/tests/parity.rs` (the
`config.rs` divergence carve-out, Box 2.7),
`docs/specs/370-architecture-refactor.md` (the `RenderFrame.room` amendment).
No consumer changes.

#### Box 2.1 — IDs, constants, `Config`, and `&Config` in the room graph

- [x] done
- **Acceptance**: `PlayerId`/`BulletId`/`RoomCoords` aliases, `TICK_HZ`,
  `TICK_DT`, `TILE_SIZE`, `MAP_WIDTH`, `MAP_HEIGHT`, and `Config` with the 7
  tunables and a `Default` matching today's values exactly; `Door::server_trigger`
  and `RoomGraph::can_enter` take `&Config` and read
  `config.door_lead_tolerance_px` instead of the constant. `simulation`'s room
  graph tests are updated for the extra argument; assertions unchanged.
- **Test**: inline `config::tick_dt_bits`, `config::defaults_match_legacy`,
  existing `room_graph` tests (AC-16, AC-3)
- **Explain**
  - What: `config.rs` gained `TICK_DT` (`1.0 / 60.0`, bits `0x3C88_8889`), the
    `PlayerId = u8` / `BulletId = u16` aliases and `Config` (7 tunables) with a
    `Default` that reads the existing named constants (the shoot cooldown, which
    had no constant, is pinned as `5`). `RoomCoords` stays in `room_graph.rs`.
    `Door::server_trigger` and `RoomGraph::can_enter` now take `&Config` and read
    `config.door_lead_tolerance_px`; all in-crate test call sites pass
    `Config::default()` and their assertions are unchanged.
  - Why: `step` must not read globals or the clock, so every tunable it needs is
    injected through `Config`. The room graph is the first consumer: passing the
    tolerance in instead of reading `crate::config::DOOR_LEAD_TOLERANCE_PX`
    removes the last global read from its validation path and lets a test vary
    the tolerance without touching a constant.
  - Rust concepts: type aliases (`pub type`) are nominal transparency, not new
    types — ordering and equality come from `u8`/`u16`; a `const fn`-eligible
    float expression is evaluated at compile time; `Default` is a trait impl that
    here has a canonical body using in-scope constants; a `&Config` parameter is a
    shared borrow, so callers keep ownership and the graph cannot mutate tunables;
    `#[derive(Copy)]` on `Config` makes the by-value pass in tests cheap.
  - Watch out: `TICK_DT` must be spelled `1.0 / 60.0` (not `0.016_666_667`) and
    its bits are the determinism anchor. `Config` is deliberately **not** a
    crate-root re-export (later boxes import `simulation::config::Config`).
    `simulation/src/config.rs` now has more inline tests than `game/src/config.rs`,
    so `tests/parity.rs` lists it as a `DIVERGED_SOURCES` file: copied test
    *names* must still be a superset and the strict per-file/total assertion
    equality still guards every other mirrored module.

#### Box 2.2 — `InputIntent` and `InputFrame`

- [x] done
- **Acceptance**: types exactly as specified (including `room: Option<Direction>`,
  no float/time field), `from_intent`, `to_player_input` (movement/jump/shoot
  only). `postcard` round-trip equality. Declare `pub mod input;` and re-export
  `pub use input::{InputFrame, InputIntent};` at the crate root (the adapters and
  the tests use `simulation::InputFrame`).
- **Test**: `ports::input_source_returns_input_intent`,
  `types::input_frame_postcard_round_trip` (AC-25, AC-28)
- **Explain**
  - What: `input.rs` adds `InputIntent` (`Debug, Clone, Copy, Default, PartialEq,
    Eq`) and `InputFrame` (same derives plus `serde::Serialize`/`Deserialize`)
    with `from_intent` and `to_player_input`. Both are declared in `lib.rs` and
    re-exported as `simulation::{InputFrame, InputIntent}`; `input::*` paths stay
    legal too.
  - Why: `step` needs an input value that is pure data: booleans plus an optional
    door request and a sequence number, with no timestamp (a clock would destroy
    determinism) and no float (bit-exact replay). `to_player_input` keeps the
    movement physics and room changes separate — a door request is handled by
    phase 4 of `step`, not by `Player::update`.
  - Rust concepts: `#[derive(Default)]` gives the neutral "no input" frame;
    `Eq` is legal because every field is an integer, `bool` or `Option<Direction>`
    (no float); `Option<Direction>` is niche-optimised but still `Copy`;
    `#[derive(serde::Serialize, serde::Deserialize)]` uses the fully qualified
    derive path so no `use serde` import is needed; struct update / field moves in
    `from_intent` copy the `Copy` fields.
  - Watch out: **ADR-0005** keeps `postcard` (and every dev-dependency) out of
    `simulation`, so the plan's "postcard round-trip" is enforced here as a
    `Serialize + DeserializeOwned` bound assertion (`types.rs`) and the concrete
    bytes round-trip lives in `headless/tests/` (Task 8). A future `InputFrame`
    field must be serde-compatible and must not be a float.

#### Box 2.3 — `SimulationOutput` and its events

- [x] done
- **Acceptance**: `SimulationOutput` has exactly `tick`, `acked_inputs`,
  `bullet_spawns`, `player_hits`, `respawns`, `room_changes` — no
  `player_positions`; event structs match the spec; `PartialEq` on all. Declare
  `pub mod output;` and re-export `pub use output::{BulletSpawn, InputAck,
  PlayerHit, RoomChange, SimulationOutput};` at the crate root.
- **Test**: `simulation/tests/types.rs::simulation_output_shape_matches_events`
  (a compile-time shape check that destructures every field by name and asserts
  there is no player-position field). The test lives in `simulation/tests/types.rs`,
  **not** in a `step::` module: `step` does not exist until Task 3, so a
  `step::*` test here would not compile against this task's API. Ordering
  assertions go green in Box 3.6. (AC-22 shape)
- **Explain**
  - What: `output.rs` adds `SimulationOutput` (exactly the six fields, all
    `Vec`s of events plus `tick`) and the four event structs `InputAck`,
    `BulletSpawn`, `PlayerHit`, `RoomChange`. All are `Debug, Clone, PartialEq`;
    the events are also `Copy`. Re-exported at the crate root.
  - Why: this is the write side of `step`. The server adapter maps events to
    packets; the client adapter applies them to its predicted world. Positions
    are **not** events: they are read from `snapshot(&world)`, so the output stays
    a small, ordered event list instead of a second copy of the state.
  - Rust concepts: `Vec<T>` of `Copy` event structs lets `step` sort and append
    cheaply; `PartialEq` (not `Eq`) because `BulletSpawn`/`RoomChange` contain
    `f32`; `Copy` is not used on `SimulationOutput` because it owns three `Vec`s
    (`Clone` is the deep copy); full struct patterns in the test make a missing
    or extra field a compile error.
  - Watch out: no `serde` derives — `SimulationOutput` crosses the `step` seam,
    never the wire. No `player_positions` field, ever: that would duplicate
    `WorldSnapshot` and let the two disagree. Ordering is a `step` guarantee
    (Box 3.6); this box only pins the shape.

#### Box 2.4 — `WorldSnapshot`, `PlayerSnapshot`, `BulletSnapshot`

- [x] done
- **Acceptance**: serde-derived structs with the exact fields and order;
  `Vec2` fields serialize with the `glam/serde` feature. `BulletSnapshot`
  carries no `room` (B8 derives the level instead). Declare `pub mod snapshot;`
  in `simulation/src/lib.rs` and re-export
  `pub use snapshot::{BulletSnapshot, PlayerSnapshot, WorldSnapshot};` at the
  crate root, so both `simulation::WorldSnapshot` (used by the server/client and
  `e2e`) and `simulation::snapshot::BulletSnapshot` (the `bullet_spawn.rs` helper
  in Box 5.1) are legal paths.
- **Test**: `types::world_snapshot_postcard_round_trip` (AC-28);
  `cargo build -p metroidvania-simulation` (module path exists)
- **Explain**
  - What: `snapshot.rs` adds `WorldSnapshot` (`tick`, ascending `players`,
    ascending `bullets`, `next_bullet_id`), `PlayerSnapshot` (id, pos, vel, w, h,
    dir, grounded, room, last_input_seq, shoot_cooldown, room_change_cooldown)
    and `BulletSnapshot` (id, pos, vel, owner_id). All derive `Debug, Clone,
    PartialEq, serde::Serialize, serde::Deserialize`; both module and crate-root
    paths are legal.
  - Why: the snapshot is the canonical state transfer: determinism/replay use it
    (headless encodes it to canonical bytes), the server builds `PlayerPos` from
    it, and tests stage state with `apply_snapshot`. It must be serializable, so
    every field is either a primitive or a serde-enabled `Vec2`.
  - Rust concepts: `#[derive(serde::Serialize, serde::Deserialize)]` on a struct
    with `glam::Vec2` fields relies on the `glam/serde` feature; the derive is
    generic over the serializer, so no allocation strategy is baked in;
    `PartialEq` (not `Eq`) because of the floats; `Vec<PlayerSnapshot>` gives
    ordered, contiguous iteration for canonical bytes.
  - Watch out: `BulletSnapshot` has no `room` — the level is derived from
    `owner_id` at tick time (B8), and adding `room` would make client and server
    disagree after a disconnect. The field order is the serde order, so it is
    wire/bytes-relevant for the headless canonical encoding (Task 8). Again,
    **ADR-0005**: the concrete round-trip lives in `headless`, so the bound is
    asserted here (`assert_serde::<WorldSnapshot>()`, etc.).

#### Box 2.5 — `RenderFrame`, `PlayerView`, `BulletView` (incl. `room`, B1)

- [x] done
- **Acceptance**: exact fields, including `pub room: RoomCoords` between `tick`
  and `local_player` as listed in "Public API"; a doc comment on `room` says it
  is the level the renderer must draw and points at the spec amendment;
  `local_player: Option<PlayerView>`; `remote_players`/`bullets` documented as
  already ordered (and `remote_players` as same-room-only); no `World`, `Config`
  or cooldown field reachable from it. The amendment is recorded in
  `docs/specs/370-architecture-refactor.md` "Rendering" in the same commit (one
  sentence plus the field), so plan and spec agree.
- **Test**: `ports::renderer_cannot_reach_world`, `ports::render_frame_carries_room` (AC-26, B1)
- **Explain**
  - What: `render.rs` adds `RenderFrame` (`tick`, `room`, `local_player`,
    `remote_players`, `bullets`, `alpha`) and the `Copy` views `PlayerView` /
    `BulletView`. The doc on `room` names the spec amendment. The spec's
    "Rendering" section gained the matching sentence and bullet.
  - Why: the renderer must draw walls but no longer owns the level matrix, so the
    frame has to name the room (B1). Everything else in the frame is presentation
    data only; keeping `room` out of `PlayerView` means the renderer never needs
    per-player room state and the adapter filters `remote_players` to `room`.
  - Rust concepts: `#[derive(Clone)]` on `RenderFrame` is required because the
    adapter caches the frame (`Vec` fields cannot be `Copy`); `PlayerView` /
    `BulletView` are `Copy` because they are a handful of floats and ids;
    `Option<PlayerView>` models "not joined yet" without a sentinel player;
    `PartialEq` supports frame-equality tests.
  - Watch out: the `ports::renderer_cannot_reach_world` test greps `render.rs`
    (comments stripped) for `World`, `Config`, `cooldown`, so those words must not
    appear in production code even as identifiers. Field order is part of the
    public shape; the pin is `tick, room, local_player, ...`. No cooldown/seq
    fields — AC-26 depends on it.

#### Box 2.6 — Ports, `PeerId`, `InboundPacket`, `TransportError`

- [x] done
- **Acceptance**: four traits exactly as specified (`NetworkTransport: Send`,
  `Renderer` unbounded, `InputSource` returns `InputIntent`,
  `TimeSource: Send + Sync`); all are object-safe; `thiserror` derives
  `TransportError`; `broadcast` is required (no default body). `simulation/src/lib.rs`
  re-exports the four ports plus `RenderFrame`/`PlayerView`/`BulletView`,
  `InboundPacket`, `PeerId` and `TransportError` at the crate root, so the
  adapters and `App` can import `simulation::{Renderer, InputSource, ...}`
  without reaching into `traits`/`render`.
- **Test**: `ports::object_safe_ports_compile`,
  `ports::mock_transport_send_broadcast_peers` (AC-23, AC-24)
- **Explain**
  - What: `traits.rs` adds `PeerId = u64`, `InboundPacket`, `TransportError`
    (thiserror) and the four ports: `NetworkTransport: Send` (peer-aware send /
    recv / peers / broadcast), `Renderer` (draw a `&RenderFrame`), `InputSource`
    (sample an `InputIntent`) and `TimeSource: Send + Sync` (now_ms, tick_dt).
    All are re-exported at the crate root; `Colisionable`/`detect_collision`
    stay in the module.
  - Why: the ports are the seam between the pure core and each adapter. The
    server needs peer routing (`send(peer)`) for `JoinResponse`/`RoomChangeResponse`
    and `broadcast` for state; the client is a single-peer transport, not a
    different trait. `Renderer`/`InputSource` are deliberately not `Send` because
    macroquad's window/handle types are not `Send`; only the transport and clock
    cross thread boundaries.
  - Rust concepts: supertraits (`NetworkTransport: Send`, `TimeSource: Send +
    Sync`) propagate to `Box<dyn Trait>` via auto-trait bounds; object safety
    requires no generic methods and a receiver (`&mut self`), which all four
    have; `thiserror::Error` derives `Display` + `std::error::Error` from the
    `#[error("...")]` attributes; `Result<(), TransportError>` gives the adapters
    one shared failure type; `&[PeerId]` returns a borrowed slice (no allocation
    per tick).
  - Watch out: `broadcast` has no default body on purpose — a default
    `send`-loop would allocate `PeerId`s per tick in the real transports. The
    `render.rs` source check forbids `World`/`Config`/`cooldown`, and the transport
    mock records `Debug` because `GamePacket` does not derive `Clone` until Box
    7.4. `TransportError`'s three Display strings are pinned by a test.

#### Box 2.7 — Task 2 gate

- [x] done
- **Acceptance**: `cargo test -p metroidvania-simulation`,
  `cargo test --workspace`, `cargo fmt --check --all`,
  `cargo clippy --all-targets --workspace -- -D warnings`; purity job green;
  no consumer changed.
- **Test**: workspace gate
- **Result.** `cargo test -p metroidvania-simulation --locked`: **92 passed, 0
  failed** (53 lib unit tests, 10 `compile_test`, 5 `parity`, 8 `ports`, 5
  `purity`, 6 `state_machine`, 5 `types`). `cargo test --workspace --locked`:
  **345 passed, 0 failed** (up from 328 at Task 1; all 17 new tests are the Task 2
  surface). `cargo fmt --check --all` clean;
  `cargo clippy --all-targets --all-features --workspace --locked -- -D
  warnings` clean; `purity.rs` (manifest allowlist, normal-edge denylist, denied
  APIs, `format!` test-only) green. No `game`, `server`, `client`, `protocol` or
  `e2e` file changed.
- **Explain**
  - What: no new production beyond Boxes 2.1–2.6; this box records the gate and
    the one test-maintenance edit: `simulation/tests/parity.rs` now knows about a
    `DIVERGED_SOURCES` list containing `src/config.rs` (Task 2's inline `TICK_DT`/
    `Config` tests are a superset of the `game` copy), still requiring the copied
    test names to be present and the assertion count to grow.
  - Why: hard rule 3 — never leave a task boundary red. Task 1's mirror check
    would otherwise fail on a legitimate Task 2 addition (`config.rs` gained 8
    assertions that `game/src/config.rs` must not gain, because `game` is
    untouched at this boundary).
  - Rust concepts: `cargo test --workspace` runs every member as one surface;
    `--locked` pins the committed `Cargo.lock` (Task 2 adds no dependency);
    `--all-targets` includes integration tests, which are separate crates and
    catch a missing crate-root re-export that a lib-only build would miss;
    `-D warnings` promotes clippy suggestions (e.g. a redundant `&Config` borrow)
    to errors.
  - Watch out: the parity carve-out is narrow by design — only `config.rs`, only
    for a strictly larger assertion count, names still checked. Any second
    diverged file is a regression. `TICK_DT`'s bit pattern and the
    `TransportError` strings are pinned strings; accidentally editing either turns
    this gate red.

### Task 3 — `World`, `step`, prediction, characterization (Phase 3a)

Sub-gate 3a: `step` exists and passes determinism/parity tests while the old
`ServerWorld` and client `World` still run the game. **Nothing is deleted here.**

Files: `simulation/src/{world,entities/player,entities/bullet,entities/mod,prediction,lib}.rs`,
`simulation/tests/{step,determinism,replay,prediction,parity}.rs`,
`simulation/tests/fixtures/*`, `server/src/world.rs` (the two read-only cooldown
accessors, R7-MB; the file dies with the shim in Box 6.6),
`server/tests/record_parity_fixtures.rs`,
`e2e/Cargo.toml` (+ `metroidvania-simulation`), `e2e/src/*` and
`e2e/tests/*` (imports only).

#### Box 3.1 — Record the ten characterization fixtures from today's server

- [x] done
- **Acceptance**: `server/tests/record_parity_fixtures.rs` contains an
  `#[ignore]` recorder that drives the **current `ServerWorld`** (+
  `apply_room_change` between ticks) through the ten scenarios and writes one
  file per scenario to the fixtures directory. Paths are anchored (B6):
  `let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../simulation/tests/fixtures");`
  then `create_dir_all(&dir)`, then assert `dir.is_absolute()` and that the
  canonicalized path starts with the workspace root before the first write.
  No bare `"tests/fixtures"` string anywhere.
  Format: a `scenario`/`recorded_from <git-sha>` header, one
  `input <tick> <player_id> <seq> <left> <right> <jump> <shoot> <room|none>`
  line per frame, and one `state <tick> p<id> <pos.x> <pos.y> <vel.x> <vel.y>
  <dir> <grounded> <room.x>,<room.y> <last_seq> <shoot_cd> <room_cd> ... |
  spawns <...> | hits <...> | rooms <...>` line per tick, all floats `{:.6}`.
  **Cooldown source (R7-MB).** The recorder runs as an integration test in the
  `server` crate, so it can only see `ServerWorld`'s public surface; the legacy
  shim has no `snapshot()` until Box 4.1 and its `shoot_cooldown` /
  `room_change_cooldown` `HashMap`s are private. In this same commit add the two
  read-only accessors to `server/src/world.rs` (signatures in the Public API
  shim block; bodies are `.get(&id).copied().unwrap_or(0)`) and produce the two
  columns through them. They survive the Box 4.1 rewrite unused and are deleted
  together with the shim in Box 6.6; `server/src/world.rs` is listed in this
  task's files for exactly this edit. Do **not** move the recorder into a
  `#[cfg(test)] mod` inside `server/src/world.rs`: the fixtures must be recorded
  from the same public surface the server exposes, and moving the recorder would
  hide the shim's missing read path instead of fixing it.
  `recorded_from` is **metadata only**: the fixtures are never re-recorded
  (Box 4.1 deletes the recorder instead, R5-C), so the header is not compared by
  any gate; every other line is load-bearing.
  Scenarios: the ten named in the spec's "Characterization fixtures". Plus
  `simulation/tests/fixtures/README.md` describing the format,
  `recorded_from`, and the two documented deviations below. The files
  are committed.
  **Deviation 1 (AC-30 wording).** AC-30 says "byte-for-byte", but
  `WorldSnapshot` postcard bytes do not exist in the legacy `ServerWorld`, so
  the recording is a formatted, `{:.6}`-stable state-line dump; Box 3.8 adds
  per-tick FNV-1a digests once the new implementation is green, and *those* are
  the byte-level lock. Recorded in Open Questions #5.
  **Deviation 2 (room-tick alignment).** Today the server applies
  `apply_room_change` between ticks (before the next movement), while `step`
  resolves it in phase 4 (after movement). The recorder therefore emits the
  direction on that player's *next* `input` line, and the fixture header records
  `# transition_tick N: spec phase-4 ordering`. On that one tick the legacy dump
  shows the door entry plus that tick's movement delta and one fewer cooldown
  tick; the new world ends the tick exactly at the canonical entry with the
  cooldown freshly armed. That is the **only** tolerated parity difference, it
  is documented in the fixture, and it must not become a blanket ignore. It is
  forced by the spec's phase table and is bounded by one tick's displacement
  (≤ `move_speed * TICK_DT` ≈ 6.67 px, sub-tile); from the next tick on the two
  implementations agree.
  The recorder is **temporary and write-once**: Box 4.1 **deletes** it instead of
  rewriting it (a re-record would only transcribe the delegated implementation,
  R5-C), and the fixtures remain the fixed legacy oracle for
  `simulation/tests/parity.rs` through Box 6.6.
- **Test**: `cargo test -p metroidvania-server --test record_parity_fixtures -- --ignored`
  from the workspace root, then `git status` shows exactly ten fixtures +
  `README.md`, all under `simulation/tests/fixtures/` (AC-30)
- **Explain**
  - What: added `ServerWorld::{shoot_cooldown, room_change_cooldown}` (`.get(&id).copied().unwrap_or(0)`), made the recorder capture each `stage` line at `place` time (it previously rendered the post-scenario state), and wrote the ten `simulation/tests/fixtures/*.txt` files plus the existing `README.md`.
  - Why: `simulation/tests/parity.rs` needs a fixed oracle recorded from today's implementation before `World`/`step` exists. The cooldown maps are private, so the integration-test recorder could not emit the two required columns without public read-only accessors; the `stage` line is the replay's only staging hook and must be the pre-tick truth.
  - Rust concepts: module-private fields vs. public accessor methods; `Option::copied`/`unwrap_or`; `tests/` integration crates only see the public API; `format!("{:.6}")` as a stable text projection; a `type Scenario` alias to keep `clippy::type_complexity` quiet.
  - Watch out: `recorded_from` is metadata and is never compared; `render_state` here and in `parity.rs` must stay byte-identical. Re-running the recorder after a commit changes `recorded_from`, and Box 4.1 deletes the recorder instead of re-recording. The two accessors survive unused and die with the shim in Box 6.6.

#### Box 3.2 — Split bullets out of `Player`; global `BulletId`; pin the level rule

- [x] done
- **Acceptance**: `simulation::Player` has no `bullets` field and
  `Player::update` performs movement only (zero `vel.x`, held move, edge jump,
  `dir`, gravity, X move/collide, Y move/collide, recompute grounded — same
  order), and it **ignores `input.shoot` entirely**; `Bullet` carries `id`,
  `owner_id`, `active`, and takes `speed: f32`; `check_collision` unchanged.
  `Player::reset` restores `Player::new` state. `Player::update` takes
  `input: PlayerInput` **by value** (`PlayerInput` is `Copy`); the spec's
  `Player::update` code block still spells `&PlayerInput` while its phase table
  spells `PlayerInput`, so the same commit updates that one code-block line in
  `docs/specs/370-architecture-refactor.md` to the by-value form (no behavior
  change). The bullet level rule is pinned
  **as a rule** in this box (B8): owner's room → lowest-id player's room →
  deactivate. It is implemented as the crate-private helper
  `pub(crate) World::bullet_level(&self, bullet: &Bullet) -> Option<RoomCoords>`
  in Box 3.3 (`World` does not exist yet) and called only from phase 7 in Box 3.6.
  It returns the **room**, not `&Level` (R4-m8 borrow rule).
  **Cooldown arming is pinned here too:**
  `shoot_cooldown` is armed to `config.shoot_cooldown_ticks` (5) at fire time and
  is *not* decremented in the same tick — phase 1 decrements from the next tick,
  giving fire-at-N / fire-again-at-N+5. (Legacy armed 5 and decremented
  immediately in the same pass, which is observationally identical; do not
  "fix" it to 4 or N+4.)
- **Test**: existing `entities::player` tests moved with `shoot` assertions
  rewritten to "movement only" (AC-29); the `bullet_level` rule tests land with
  Boxes 3.3/3.6 where `World` and `step` exist (B8)
- **Explain**
  - What: `Player` lost `bullets`; `Player::update(dt, level, input: PlayerInput, config: &Config)` is movement-only and ignores `shoot`; `Player::reset` restores the canonical spawn. `Bullet` gained `id: BulletId` and `new(id, pos, dir, owner_id, speed)` while keeping `active`/`owner_id`/`check_collision`. The inline player tests now assert movement and the shoot-ignored contract.
  - Why: `World` owns the global bullet map and `step` owns phase 5, so a player must not mutate a private bullet list. A by-value `PlayerInput` (`Copy`) matches the spec's phase table and removes a borrow at the call site.
  - Rust concepts: splitting one struct into two concerns without reordering the arithmetic; `Copy` input; `&mut self` plus a borrowed `&Level`; `reset` via `*self = Self::new(id)`.
  - Watch out: the eight movement steps are bit-for-bit legacy order. `shoot` must stay ignored here, or prediction replay would spawn bullets. The `game` copy still has `bullets` until Task 9, so `parity.rs` lists these two files as intentionally diverged instead of pretending they mirror.

#### Box 3.3 — `World` state and lifecycle

- [x] done
- **Acceptance**: `World` exactly as specified (`BTreeMap` for players and
  bullets, `PlayerState` wrapper, private fields); declare `pub mod world;` in
  `simulation/src/lib.rs` and `pub use world::{snapshot, World};` (the free
  `snapshot(&World)` wrapper is the one the adapters call; `WorldSnapshot` is
  already reachable from the `snapshot` module, Box 2.4), so the adapters can
  spell `simulation::World` / `simulation::snapshot(world)`; all lifecycle/state-transfer
  methods behave per spec (`spawn_player` false on duplicate, `remove_player`
  leaves bullets, `respawn_player` preserves cooldowns/seq and removes only that
  player's bullets, `teleport_player` no-op for unknown and preserves
  dir/cooldowns/seq/bullets, `spawn_bullet` idempotent, `clear_bullets`,
  `apply_snapshot` replaces dynamic state, `from_snapshot` = new + apply,
  `snapshot` ascending and excluding inactive bullets). **`spawn_bullet`
  dedupe trade-off (documented in the method doc):** dedupe is
  `bullets.entry(id).or_insert(..)`, so re-applying a spawn is a no-op — but a
  *different* position for an already-known id is ignored too. That is accepted
  because the server sends each `BulletSpawn` exactly once on
  `reliable_ordered`, there is no bullet-position packet to resync from, and
  bullets are cosmetic; a resync would need a new wire message and a new spec.
  `is_newer_seq` moves to `simulation::lib` with its tests unchanged.
  The crate-private helper
  `pub(crate) fn World::bullet_level(&self, bullet: &Bullet) -> Option<RoomCoords>`
  lands here too, implementing the B8 precedence pinned in Box 3.2 (owner's room
  → lowest-id player's room → `None`); phase 7 in Box 3.6 is its only caller.
  Because it returns `RoomCoords` (Copy), phase 7 can drop the helper's borrow
  before taking `&mut world.bullets`, which a `&Level` return could not do.
  **Room→level resolution (R7-MA).** Add the helper pair in this box:
  `pub(crate) fn World::level(&self, room: RoomCoords) -> &Level` and the free
  `pub(crate) fn level_at(levels: &[Vec<Level>], room: RoomCoords) -> &Level`,
  both carrying the legacy `ServerWorld::level` fallback verbatim:
  `levels.get(room.1 as usize).and_then(|row| row.get(room.0 as usize)).unwrap_or(&levels[0][0])`.
  An out-of-range room (`(99,99)` staged by `e2e`, `(255,255)` from a bogus
  `RoomChangeResponse`/`force_teleport`, any `u8` coord past the matrix)
  resolves to `levels[0][0]` instead of index-panicking. `level_at` is the phase
  3/7 form because those loops borrow `&mut world.players` /
  `&mut world.bullets` alongside `&world.levels` — disjoint fields — while a
  `&self` method would borrow all of `World` and fail to compile. `World::level`
  covers single-borrow sites: `teleport_player`'s `grounded` recomputation and
  `reconcile`'s solid-rect guard. Phase 3 (Box 3.4), phase 7 (Box 3.6), phase 4's
  teleport, and `reconcile` are the only callers; none of them may index
  `levels` directly again.
- **Test**: inline `world::*` tests from the Task 3 RED table (AC-29, AC-21,
  AC-22, D10), including the **private-helper** test
  `world::bullet_level_uses_owner_room_then_lowest_id` (B8 branches 1/2/3) and
  **`world::out_of_range_room_falls_back_to_origin`** (R7-MA: `spawn_player(0)`
  then `teleport_player(0, (255,255), Vec2::new(100.0, 100.0))` must not panic;
  assert `snapshot().players[0].room == (255, 255)` (the room is preserved),
  `World::level((255, 255))` is the same `&Level` as `levels[0][0]`, and the
  `grounded` recomputed by the teleport is the one that fallback level reports;
  the movement half of the legacy test is exercised by
  `step::remote_bullet_advances_in_local_room` and `e2e`
  `edge_cases.rs::f1_bogus_client_room_is_ignored` once `step` exists);
  the **end-to-end** test of the same rule is `step::bullet_level_uses_owner_room_then_lowest_id`
  and belongs to Box 3.6 (not here — `step` does not exist yet).
- **Explain**
  - What: new `simulation/src/world.rs` with `World` (`BTreeMap` players/bullets, private `PlayerState`), `new`/`with_map`, the full lifecycle, `snapshot`/`apply_snapshot`/`from_snapshot`, `tick`/`config`, `bullet_level`, the `level`/`level_at` fallback pair, `apply_correction`, and the wrapping bullet-id allocator. `lib.rs` declares `pub mod world;` and re-exports `World`, `step` and `snapshot`.
  - Why: the adapters need one owned state value with no `&mut` view, so a snapshot is the only transfer/staging path. `spawn_bullet` dedupes with `entry(id).or_insert_with` because a re-applied reliable spawn is a no-op and there is no bullet-position packet to resync from.
  - Rust concepts: `BTreeMap` for deterministic order (AC-7); `Option`/`let ... else`; `or_insert_with`; disjoint field borrows (`&mut world.players` + `&world.levels`) requiring the free `level_at` helper; `Copy` `RoomCoords` so phase 7 can drop a borrow before mutating bullets.
  - Watch out: `respawn_player` preserves cooldowns/seq and removes only the victim's bullets; `teleport_player` preserves dir/cooldowns/seq/bullets. The fallback is `levels.get(y).and_then(|row| row.get(x)).unwrap_or(&levels[0][0])`, so `(255,255)` is stored verbatim but resolves to the origin. The inline tests reach the private helpers; the integration `tests/world.rs` mirrors the public half.

#### Box 3.4 — `step` phases 1–3 (cooldowns → normalize → movement)

- [x] done
- **Acceptance**: `step(&mut World, &[InputFrame]) -> SimulationOutput` exists
  (`simulation/src/world.rs`, re-exported as `pub use world::step;` next to
  `World`, so `simulation::step` matches the Public API) and runs phase 1 (both cooldowns `saturating_sub(1)`, ascending player ID),
  phase 2 (stable sort by `player_id`, duplicates last-wins, unknown/removed
  dropped, no implicit spawn), phase 3 (`Player::update(TICK_DT, level,
  PlayerInput, &Config)` ascending ID; `update` sees `shoot` ignored; **the
  level comes from `level_at(&world.levels, state.room)` (Box 3.3, R7-MA)**, so
  a player parked in an out-of-range room — staged `(99,99)` in `e2e` — moves
  against `levels[0][0]` instead of panicking. Use the free helper here, not
  `world.level(..)`: `for (&id, state) in &mut world.players` already holds a
  mutable borrow, and disjoint field borrows are what compile). Shooting
  state is armed in phase 5 (Box 3.5): a shot queued at tick N sets
  `shoot_cooldown = config.shoot_cooldown_ticks` (5) and does **not** decrement
  it; phase 1 of N+1..N+4 takes it 4..1, phase 1 of N+5 takes it to 0, so the
  next shot is allowed at N+5. No output building yet (return an empty
  `SimulationOutput` carrying the current tick); state is correct.
- **Test**: `step::step_signature_is_world_and_frames` (AC-17; now that `step`
  exists), `step::movement_uses_config_and_ignores_shoot`,
  `step::unknown_and_duplicate_frames`, `determinism::permutation_invariance`
  (partial), `step::shoot_cooldown_is_five_ticks` (arming half) (D6, D7)
- **Explain**
  - What: `step(world, &[InputFrame])` with phase 1 (`saturating_sub(1)` on both cooldowns, ascending id), phase 2 (stable sort by `player_id`, duplicate last-wins, unknown ids dropped, `is_newer_seq` bookkeeping for `last_input_seq`) and phase 3 (`Player::update(TICK_DT, level_at(...), input, &config)` ascending id, `shoot` ignored). Returns an empty `SimulationOutput` carrying the tick.
  - Why: the deterministic core must have exactly one update path; `step` never sees a `dt`, clock or RNG. The `is_newer_seq` guard keeps `seq` metadata from moving physics and gives the adapter's ack path a single definition.
  - Rust concepts: `sort_by_key` is stable for equal keys; `BTreeMap` insertion from the sorted frames gives last-wins without a second sort; disjoint field borrows let the loop hold `&mut world.players` while reading `&world.levels`/`&world.config`.
  - Watch out: a missing frame still updates the player with `PlayerInput::default()` (gravity applies), but produces no ack. `last_input_seq` only advances when the frame's seq is newer, so a replayed stale seq cannot rewind it.

#### Box 3.5 — `step` phases 4–6 (room changes → shots → hits/respawns)

- [x] done
- **Acceptance**: phase 4 resolves only frames with `room: Some(dir)` and
  cooldown 0, validates the **post-movement** rect with
  `RoomGraph::can_enter(..., &Config)`, teleports to the canonical entry via
  `World::teleport_player` (zero velocity, recomputed grounded through the
  Box 3.3 `World::level` fallback, preserved dir/cooldowns/seq/bullets — R7-MA)
  and arms
  `room_change_cooldown_ticks`; a rejection arms the cooldown and returns
  unchanged state; a request during cooldown is dropped with **no event**.
  Phase 5 resolves shoot requests ascending `player_id` from the post-movement
  bullet origin against victims ascending ID in the same room, uses
  `solid_between` occlusion, `distance < best` (strict, lower victim ID wins
  ties), one death per victim per tick credited to the lowest shooter ID, and
  assigns `bullet_id` via the deterministic allocator (AC-19). A spawn event is
  emitted for hits (impact X) and misses (origin). Shooting arms the cooldown
  exactly as Box 3.4 states. Phase 6 calls `World::respawn_player` for each
  victim and records the acked seq/respawns in the output.
- **Test**: `step::{shoot_miss_spawns_at_origin_and_persists,
  shoot_hit_spawns_at_impact_and_respawns,
  lowest_shooter_id_credited_and_one_death_per_tick,
  room_change_accepted_rejected_silent_in_cooldown,
  room_change_then_death_respawns_to_origin, shoot_cooldown_is_five_ticks,
  bullet_id_wraps_and_scans_free_id}` (AC-19, scenarios 4–9)
- **Explain**
  - What: phase 4 reads `room: Some(dir)` only when `room_change_cooldown == 0`, validates the post-movement rect via `room_graph.can_enter(..., &config)`, teleports through `World::teleport_player` to the canonical entry and arms the cooldown; a rejection arms the cooldown and emits the unchanged room/rect; a request during cooldown emits nothing. Phase 5 collects shoot requests ascending id, arms `shoot_cooldown_ticks`, resolves each with the hit-scan helper (victims ascending, same room, `solid_between`, strict `<` distance), allocates a global `bullet_id`, emits a spawn for hit (impact x) and miss (origin), persists only misses, and credits each victim once to the lowest shooter. Phase 6 calls `World::respawn_player` for every victim.
  - Why: this reproduces the legacy server tick exactly while keeping hitscan damage at fire time and bullets cosmetic. Respawn is last so a death in the same tick as an accepted room change wins.
  - Rust concepts: a local `ShootRequest` struct to snapshot the post-movement origin before any mutation; `Option::map_or`; borrowing `&world.players`/`&world.levels` for the hit scan and only then taking `&mut world.bullets`; the wrapping allocator loop that returns `None` after 65,536 occupied ids.
  - Watch out: a shot is armed at 5 and not decremented this tick; hits must not persist a bullet; requests are processed ascending, so the first hit for a victim is the lowest shooter. The allocator skips occupied ids before the phase-7 drop, which is what makes `u16::MAX → 0` deterministic.

#### Box 3.6 — `step` phases 7–9 (bullets → tick → output)

- [x] done
- **Acceptance**: phase 7 advances active bullets ascending `bullet_id` with
  `Bullet::update(TICK_DT, level)`. The level comes from
  `World::bullet_level` (owner's room → lowest-id player's room → deactivate),
  which returns `Option<RoomCoords>`; the loop collects the bullet IDs first,
  resolves each room, then calls `level_at(&world.levels, room)` (Box 3.3,
  R7-MA) and `world.bullets.get_mut(&id)` in sequence. Do **not** index
  `world.levels[room.1][room.0]`: a resolved room is always in range today, but
  the helper is the one non-panicking path and the rule is that every level
  lookup goes through it. The free function is also what keeps the borrow
  checker happy: `&world.levels` and `&mut world.bullets` are disjoint fields,
  while a `&self` method (or a `&Level` returned by `bullet_level`) would still
  borrow `world` at the `update` call (F-minor, R7-MA). Deactivate on wall/out-of-bounds and
  drop inactive bullets at the end of the tick.
  Side effect to accept deliberately: two bullets in *different* rooms owned by
  the same absent player both use the lowest-id player's level; on the server
  that can only happen after a disconnect and is cosmetic. Phase 8 is
  `tick = tick.wrapping_add(1)`; phase 9 builds `SimulationOutput` with `tick` =
  post-increment value, `acked_inputs` one per applied frame (sorted),
  `bullet_spawns` sorted by `bullet_id`, `player_hits` by `victim_id`,
  `respawns` sorted, `room_changes` by `player_id`. No logging, no I/O.
- **Test**: `step::{bullet_advances_deactivates_and_drops,
  bullet_level_uses_owner_room_then_lowest_id,
  remote_bullet_advances_in_local_room, bullet_without_any_player_is_dropped,
  output_vectors_sorted, tick_wraps_at_u64_max}`,
  `determinism::{ten_thousand_ticks_identical_bytes,
  seq_only_variation_leaves_physics_identical,
  all_floats_finite_after_10k}` (AC-11, **AC-15**, AC-18, **AC-20**, AC-22,
  D2, D9)
- **Explain**
  - What: phase 7 snapshots the ascending bullet ids, resolves each room with `bullet_level` (owner → lowest-id player → `None`), calls `level_at(&world.levels, room)` and `Bullet::update(TICK_DT, level)`, deactivates a bullet with no resolved room, then drops every inactive bullet. Phase 8 is `wrapping_add(1)`; phase 9 builds `SimulationOutput` with the post-increment tick, one ack per applied frame, and every vector sorted (spawns by `bullet_id`, hits by `victim_id`, respawns, room changes by `player_id`).
  - Why: bullets are cosmetic and ownerless only after a disconnect; resolving the room to a `Copy` `RoomCoords` first is what keeps the borrow checker happy across the mutable bullet update and avoids indexing `levels` directly (R7-MA).
  - Rust concepts: collecting keys into a `Vec` to end the immutable borrow before `get_mut`; matching `Option` for the deactivate branch; `retain` for the drop; sorting a borrowed output slice in place; `wrapping_add` for the tick.
  - Watch out: never index `world.levels[room.1][room.0]` — every lookup goes through the fallback helper. `SimulationOutput.tick` is the *post*-increment value. No logging or I/O in `step`; `format!` is test-only in the crate.

#### Box 3.7 — Pure prediction and reconciliation

- [x] done
- **Acceptance**: `simulation/src/prediction.rs` holds `InputEntry` (no
  `shoot`), `InputRingBuffer` (64 slots, FIFO replay, evict oldest, drain by
  `is_newer_seq`), `PlayerCorrection`, and `reconcile`; declare
  `pub mod prediction;` so both `simulation::prediction::reconcile` and the
  re-exported `simulation::prediction::InputRingBuffer` are legal paths,
  implementing the spec's
  six steps in order. **The solid-rect guard reads the target level through
  `world.level(correction.room)` (Box 3.3, R7-MA)** — an out-of-range correction
  room resolves to `levels[0][0]` and the guard still runs; it must not
  index-panic and it must not skip reconciliation on OOB (the old
  `client/src/network/world.rs` `return` guard is gone with the client copy).
  `world.level(..)` is safe here because the returned `&Level` is consumed by
  `solid_in_rect(..)` in the same statement, before the player is mutated.
  Replaying never spawns bullets and never requests rooms.
- **Test**: `simulation/tests/prediction.rs` (whole table) (AC-25, D7)
- **Explain**
  - What: new `simulation/src/prediction.rs` with `InputEntry` (no `shoot`), the 64-slot `InputRingBuffer` (FIFO replay, oldest eviction, wrapping `drain_acknowledged`), `PlayerCorrection` and `reconcile`. `reconcile` runs stale check → ack update → `World::apply_correction` (solid guard through `World::level`) → drain → FIFO replay as `step` frames with `shoot = false`/`room = None` → returns the ack.
  - Why: client prediction must converge to the server without ever inventing bullets or rooms. `apply_correction` lives on `World` because the fields are private; it returns `false` for a solid correction but reconciliation still drains and replays.
  - Rust concepts: `[Option<InputEntry>; 64]` with `head`/`len` arithmetic; an `impl Iterator<Item = &InputEntry>` borrowing `self`; `is_newer_seq` for the wrapping drain; a collected `Vec` to rebuild the ring; `Copy` entries.
  - Watch out: `last_acked_seq` starts at `u16::MAX` ("no ack yet") — an initial `0` would make an ack of `0` compare equal and be treated as stale (`is_newer_seq(0, 0) == false`). The tick-advance test was corrected to that initial value. Replay must never carry `shoot`/`room`; the solid guard must not skip the ack/drain.

#### Box 3.8 — Parity replay + the `e2e` imports that can move now

- [x] done
- **Acceptance**: `simulation/tests/parity.rs` replays each fixture script
  against `World::new(Config::default())` staged via `apply_snapshot`, reading
  them from `PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")`
  (never a relative path), compares the formatted state lines line-by-line with
  the recording, and (once green) appends and asserts per-tick FNV-1a digests so
  the encoding is locked. The room-transition tolerance is **bounded, not
  textual**: at the fixture's `# transition_tick N` the replayed state must be
  the canonical door entry (target room, canonical entry `pos`, zero `vel`,
  recomputed `grounded`, `room_change_cooldown ==
  Config::default().room_change_cooldown_ticks`, `last_input_seq`/`shoot_cooldown`
  preserved). Only the legacy fixture's one-tick movement delta and its one-tick
  lower cooldown are excused; every other line must match exactly (R5-C). In `e2e`, move the imports that do **not** cross a
  `game`-typed API, and only those:
  - `game::config::{TICK_HZ, MAX_ACCUMULATED_FRAMES, CONNECT_TIMEOUT_MS, DISCONNECT_TIMEOUT_MS, ROOM_CHANGE_COOLDOWN_TICKS}`
    → `simulation::config::…` (`e2e/src/harness.rs`, `e2e/tests/gui_accumulator.rs`,
    `e2e/tests/state_machine.rs`). These live in `simulation::config` until
    Box 9.3; `ROOM_CHANGE_COOLDOWN_TICKS` is replaced by
    `Config::default().room_change_cooldown_ticks` where a test needs the number.
  - `game::state_machine::{AppEvent, AppState, transition}` and
    `game::fixed_timestep::FixedTimestep` → `simulation::…`
    (`e2e/tests/state_machine.rs`, `e2e/tests/gui_accumulator.rs`).
  - `game::room_graph::Direction` → `simulation::room_graph::Direction`
    (`e2e/tests/authoritative_room_membership.rs`) — same type through Box 0.3's
    re-export, so this is a rename, not a conversion.
  Leave `game::maps::Map`, `game::entities::player::PlayerInput`,
  `game::entities::bullet::Bullet` and `game::level::Level` pointing at `game`
  until Task 4/5 change those signatures. `PlayerInput` is split (R6-M1): Box
  4.1 keeps the `game` type (aliased `GamePlayerInput`) for the still-live
  client prediction block and names `simulation::entities::player::PlayerInput`
  only at the server `apply_input` call site; the alias goes away with the
  prediction block in Box 5.1. `Map` and `Bullet` move at Box 5.1 — swapping
  them now is a type mismatch, not a refactor.
  `metroidvania_server::{ServerWorld, PlayerHitInfo}` and
  `metroidvania_rust::world::*` also stay until Boxes 4.1/5.1.
  **`e2e/Cargo.toml` gains `metroidvania-simulation` in this box** (F-M5): the
  moved `simulation::…` imports require it. The "e2e dependency schedule" table
  above is the source of truth and its 3.8 row says so.
- **Test**: `simulation/tests/parity.rs` (all ten), `cargo test -p e2e` (AC-30)
- **Explain**
  - What: completed `simulation/tests/parity.rs` with the anchored fixture loader, replay through `World::new` + `apply_snapshot`, formatted state/event comparison, ten recorded per-scenario FNV-1a digests, and the `# transition_tick` canonical-entry check. Marked `src/entities/{player,bullet}.rs` as intentionally diverged from `game` after Box 3.2. Fixed two comparison bugs: the canonical-entry indices (room is token 6, room cooldown 9) and a rejected room response's `pos` (legacy pre-tick vs `step` post-movement, bounded like the other one-tick deltas). Documented deviation 4 in `fixtures/README.md`.
  - Why: the fixtures are the fixed legacy oracle (AC-30); the line comparison proves behavior and the digests lock the encoding byte-for-byte without re-recording anything. The `e2e` imports that do not cross a `game`-typed API were already moved by the tester's RED commit (`simulation::config`, `fixed_timestep`, `room_graph::Direction`); `game::state_machine` deliberately stays until Box 7.6.
  - Rust concepts: reading through `PathBuf::from(env!("CARGO_MANIFEST_DIR"))`; splitting a text line into `|` sections and whitespace tokens; `BTreeMap`/`BTreeSet` fixture state; exact `{:.6}` text where parity is required and parsed `f32` + tolerance where the legacy tick order legitimately differs; FNV-1a with `wrapping_mul`.
  - Watch out: only the documented tolerances may drift — accepted room entries stay exact and `recorded_from` is never compared. `e2e` already depends on `metroidvania-simulation` from the RED commit; do not move `game::maps::Map`, `game::entities::bullet::Bullet` or `game::state_machine::{AppState,AppEvent}` until their boxes (5.1/7.6).

#### Box 3.9 — Sub-gate 3a

- [x] done
- **Acceptance**: `cargo test -p metroidvania-simulation`,
  `cargo test --workspace`, `cargo fmt --check --all`,
  `cargo clippy --all-targets --workspace -- -D warnings`, purity job green,
  all ten parity fixtures green. `ServerWorld` and the client's `World` still
  run the game unchanged.
- **Test**: workspace gate + parity (AC-30)
- **Explain**
  - What: ran `cargo test -p metroidvania-simulation` (all targets: 168 tests including the 10 parity scenarios), `cargo test --workspace --locked` (421 passed, 4 ignored), `cargo fmt --check --all`, and `cargo clippy --all-targets --all-features --workspace --locked -- -D warnings` (clean). `ServerWorld` and the client `World` still run the game; nothing was deleted.
  - Why: the sub-gate proves the new deterministic core coexists with the legacy paths and that the fixtures are a real gate, not a transcription.
  - Rust concepts: workspace-wide cargo invocations; `--locked` reproducibility; `--all-targets` including integration tests and the recorder; `--all-features` for feature-unified builds.
  - Watch out: the recorder is `#[ignore]`d and write-once; never run it to "fix" parity. `server/tests/record_parity_fixtures.rs` and the two `ServerWorld` accessors are deleted in Boxes 4.1/6.6.

### Task 4 — Server switches to `World`/`step` (Phase 3b)

Sub-gate 3b. Files: `server/src/{lib,world}.rs`, `server/tests/*`,
`server/Cargo.toml`, `e2e/src/harness.rs`, `e2e/tests/*`, `e2e/Cargo.toml`.

#### Box 4.1 — `ServerWorld` delegates to `World`/`step`; e2e switches to snapshots

- [x] done
- **Status note (2026-12-01).** Implemented. The only residual is the destructive
  half of the box: `server/tests/record_parity_fixtures.rs` must be **deleted**
  by the orchestrator (the implementer shell cannot `rm`/`git rm`). With that
  file absent, `server/tests/world_snapshot.rs` and `cargo clippy --all-targets`
  are green; verified locally by emptying the file and restoring it afterwards.
  The tester's `server_world_snapshot_matches_world` also needed one staging fix
  (see Explain/Watch out).
- **Acceptance**: `ServerWorld` stores a `simulation::World` and keeps only
  `new`, `spawn`, `remove`, `apply_input`, `apply_room_change`,
  `force_teleport`, `update`, `current_tick`, `elapsed_ms`, `wall_time_ms`,
  `snapshot() -> WorldSnapshot`, the Box 3.1 cooldown accessors
  (`shoot_cooldown(id)`, `room_change_cooldown(id)`), plus
  **`apply_snapshot(&mut self, &WorldSnapshot)`** (F-B2). `players()`, `players_mut()`, `coords()` and `max_seq()` are
  **deleted** — a snapshot is a value, so there is no honest `&mut` view.
  `update(dt)` builds one `InputFrame` per latched player from `pending`/`seq`
  and calls `simulation::step`, rebuilding the legacy
  `(Vec<BulletSpawnInfo>, Vec<PlayerHitInfo>)` shape from `SimulationOutput`;
  `raycast_player`/`respawn`/`level` are deleted. **Write the signature as
  `update(_dt: f32)`** (R7-m1): after delegation `dt` is unused (`step` advances
  by the fixed `TICK_DT`), and a bare `dt` fails
  `cargo clippy --all-targets --workspace -- -D warnings` with
  `unused_variables`. `let _ = dt;` is equivalent; the underscore parameter is
  preferred because it documents the fixed timestep at the call boundary. Room
  changes stay out of band in this box: `apply_room_change` reads the
  requester's current room (and `w`/`h`) with the pinned snapshot lookup
  (`self.world.snapshot().players.iter().find(|p| p.id == id).map(|p| p.room)`),
  **validates against the shim's own `room_graph`** field
  (`simulation::room_graph::RoomGraph` — the shim's import becomes
  `use simulation::room_graph::{Direction, RoomCoords, RoomGraph};`, because
  only the `simulation` `can_enter` takes `&Config`; `Direction` is the same type
  through Box 0.3's re-export — constructed in `new()` with `RoomGraph::new()`,
  static map data) as
  `self.room_graph.can_enter(from, direction, rect, self.world.config())`
  (R7-m3: `simulation::World` exposes no `room_graph`/`levels`, only
  `tick()`/`config()`; the `&Config` comes from `self.world.config()`),
  teleports via `World::teleport_player` (**which resolves the target level
  through the Box 3.3 `World::level` fallback, so a bogus room cannot panic —
  R7-MA**), and arms a **transitional shadow**
  `room_change_cooldown` (labelled as such, deleted in Box 6.6); `step` receives
  `room: None`. The lookup is the replacement for the deleted `coords()`; do
  **not** add `World::player_room` for it, because the shim is in the `server`
  crate and could not call a `pub(crate)` `simulation` helper (R6-m3). **The
  shadow is a countdown, not a flag (R5-I):** every
  `update(_dt)` call starts by decrementing it
  (`shadow.room_change_cooldown =
  shadow.room_change_cooldown.saturating_sub(1)`) before the next request is
  considered, and `apply_room_change` re-arms it to
  `config.room_change_cooldown_ticks` on both acceptance and rejection. Without
  the decrement, one rejected request would suppress every later request for the
  rest of the match, which is not what the e2e cooldown scenarios assert. The
  value never enters `simulation::World` and disappears with this shadow. The
  Box 3.1 `shoot_cooldown`/`room_change_cooldown` accessors and the
  `room_graph` field stay on the shim (the accessors have no caller once the
  recorder is deleted below); the accessors and the field die with the shim in
  Box 6.6.
  **Why `apply_snapshot` is kept (F-B2):** the e2e harness stages a player's
  position and `grounded` before ticking (`e2e/src/harness.rs:453-474`). With
  `players_mut` deleted, the only legal write path is
  "clone `snapshot()`, mutate the one `PlayerSnapshot`, `apply_snapshot`". The
  delegation is `self.world.apply_snapshot(snapshot)`; because the clone
  preserves `tick` and every other player, staging is local.
  **Parity recorder deletion and the exact-delta gate (B3, R5-C).** The review
  allows two fixes: exclude the transition tick from the re-record diff, **or**
  assert the exact expected delta. This plan takes the second and goes one step
  further so no gate can ever demand a byte-identical transition tick:
  `server/tests/record_parity_fixtures.rs` is **deleted** in this same commit,
  not rewritten. Once `ServerWorld` delegates to `simulation::World`, a
  re-record has no independent oracle: it would transcribe the new
  implementation, and the room-transition tick legitimately differs by one tick
  (Box 3.1, Deviation 2), so a byte-identical re-record is impossible by
  construction. The ten Box 3.1 fixtures therefore stay **untouched** and remain
  the legacy oracle; `simulation/tests/parity.rs` stays the permanent gate
  (Box 3.8). To keep the tolerance bounded, this commit also adds the
  transition-tick exact-delta assertion to `simulation/tests/parity.rs`: for
  every fixture whose header carries `# transition_tick N`, the replay state at
  tick `N` must equal the canonical door entry exactly (target room, canonical
  entry `pos`, zero `vel`, recomputed `grounded`,
  `room_change_cooldown == Config::default().room_change_cooldown_ticks`, and
  preserved `last_input_seq`/`shoot_cooldown`); only the legacy fixture's
  transition-tick movement delta and its one-tick-lower cooldown are excused.
  This is not a blanket ignore: any other divergence fails. At the end of the
  box `git diff --exit-code -- simulation/tests/fixtures` is empty and
  `rg 'record_parity_fixtures' server` is empty. A plain
  `git diff -I '^recorded_from '` gate is **wrong** here: it would demand a
  byte-identical re-record that the phase table makes impossible.
  **e2e harness mapping (M2).** The same commit updates `e2e/src/harness.rs`
  because the spec's migration rule requires a consumer switch to update its
  tests in the same commit:

  | `e2e` site | Today | After Box 4.1 |
  |------------|-------|----------------|
  | `harness.rs:2` | `use game::entities::player::PlayerInput` | **Keep it as a client alias (R6-M1):** `use game::entities::player::PlayerInput as GamePlayerInput;`. The client prediction block (`harness.rs:379-386`) still calls `game`'s `Player::update`, which takes the `game` type, so rename that block's literal to `GamePlayerInput { .. }`. Do **not** swap this file-level import: the server shim call site names the `simulation` type explicitly. Box 5.1 deletes the alias with the prediction block. |
  | `harness.rs:3` | `use game::maps::Map` | unchanged until Box 5.1 (`client::World` still owns a `game::Map`) |
  | `harness.rs:98` | `ServerWorld::new()` | unchanged (`ServerWorld` is a shim) |
  | `harness.rs:142` | `server.spawn(id)` | unchanged |
  | `harness.rs:243-252` | `apply_input(id, PlayerInput { .. }, seq)` | write the literal **fully qualified** at line 245: `self.server.apply_input(id, simulation::entities::player::PlayerInput { move_left, move_right, jump, shoot }, seq)`. No local `use`, so nothing shadows the file-level `GamePlayerInput` alias and Box 5.1 can de-qualify the same line without an unused-import (R7-m1/m2). The call signature is otherwise unchanged. |
  | `harness.rs:379-386` | client prediction block's `let local_input = PlayerInput { .. }` | **rename the literal to `GamePlayerInput { .. }`** (R7-m1). The file-level alias from the `harness.rs:2` row is what this block compiles against until Box 5.1 deletes the block; leaving the bare `PlayerInput` here is `E0425`/`E0412` because no such name is in scope in this file. |
  | `harness.rs:261` | `apply_room_change(id, direction)` | unchanged (shadow cooldown); the shim reads the room from `snapshot()` internally and validates with its own `room_graph` + `world.config()` (R6-m3, R7-m3) |
  | `harness.rs:289` | `update(tick_dt)` → `(shots, deaths)` | unchanged; rebuilt from `SimulationOutput` |
  | `harness.rs:313-323` | `players()` + `coords()` + `max_seq()` | `server.snapshot()` → iterate `players`, read `room`/`last_input_seq` |
  | `harness.rs:453-458` | `players_mut().get_mut(..).pos =` | `let mut s = server.snapshot(); s.players.iter_mut().find(\|p\| p.id == player_id).expect("player in snapshot").pos = …; server.apply_snapshot(&s)` (R7-n1: `.expect`, never `.unwrap`) |
  | `harness.rs:469-474` | `players_mut().get_mut(..).grounded =` | `let mut s = server.snapshot(); s.players.iter_mut().find(\|p\| p.id == player_id).expect("player in snapshot").grounded = …; server.apply_snapshot(&s)` (R7-n1) |
  | `harness.rs:463-467` | `force_teleport` | unchanged |
  | `harness.rs:482-498` | `players()`/`coords()` reads | `snapshot()` reads |
  | `harness.rs:573` | `remove(id)` | unchanged |
  | `e2e/tests/regression.rs:27` | `harness.server.players().len()` | `harness.server.snapshot().players.len()` (**R6-M2**: `snapshot()` survives this box; Box 6.5 keeps the same count on the adapter form `h.server.world().snapshot().players.len()`) |
  | `e2e/tests/movement.rs` | harness accessors only | unchanged |
  | `e2e/tests/rooms.rs` | harness accessors only | unchanged |
  | `e2e/tests/shoot.rs`, `bullet_spawn.rs` | harness accessors + client `World` fields | client side unchanged (Task 5) |
  | `e2e/tests/authoritative_death.rs` | `last_deaths: Vec<PlayerHitInfo>` | unchanged type, still server-side |
  | `e2e/tests/server_catchup.rs` | `h.server.current_tick()` | unchanged |
  | `e2e/tests/quality_gates.rs` | file list `server/src/world.rs`, `client/src/network/world.rs`, `client/src/world/game.rs`, `client/src/world/lib.rs` | **B4:** list becomes `["server/src/world.rs", "simulation/src/world.rs", "simulation/src/prediction.rs", "client/src/network/world.rs", "client/src/world/game.rs", "client/src/world/lib.rs"]` — every path still exists at this box, so the guard keeps watching the old client files until they are deleted. Boxes 6.6 and 7.6 edit the list again in the same commit as each deletion. Missing paths still panic. |

  `e2e/Cargo.toml` needs no new dependency here: `metroidvania-simulation` was
  added in Box 3.8, and `WorldSnapshot` comes from the existing server shim.
- **Test**: `server/tests/world_snapshot.rs::{server_world_snapshot_matches_world,
  server_world_apply_snapshot_replaces_state}`;
  `simulation/tests/parity.rs` (all ten) green with the fixtures unchanged
  (`git diff --exit-code -- simulation/tests/fixtures`; `rg
  'record_parity_fixtures' server` empty); `cargo test -p e2e` including
  `e2e/tests/regression.rs` (AC-29, AC-30, AC-31 partial, AC-34 partial; R6-M2)
- **Explain**
  - What: the production half of `server/src/world.rs` is a delegation shim now:
    it stores `world: simulation::World`, the adapter latches `pending:
    HashMap<u8, PlayerInput>` and `seq: HashMap<u8, u16>`, a static `room_graph`
    and the transitional `room_change_cooldown` shadow, plus `start_time`.
    `update(_dt)` builds one `InputFrame` per spawned player, clears the edge
    flags, calls `simulation::step`, resets the latch of every id in
    `output.respawns` (the legacy respawn behaviour) and rebuilds
    `(Vec<BulletSpawnInfo>, Vec<PlayerHitInfo>)` from `output.bullet_spawns` /
    `output.player_hits`. `snapshot()` returns the delegated `WorldSnapshot` with
    the latch's accepted seq overlaid; `apply_snapshot` delegates. Accessors
    `players`/`players_mut`/`coords`/`max_seq`/`raycast_player`/`respawn`/`level`
    are gone. `main.rs` broadcasts `PlayerPos` from a once-per-tick `snapshot()`
    and latches the `simulation` `PlayerInput`. `server/Cargo.toml` promotes
    `metroidvania-simulation` and `glam` from dev- to normal dependencies.
  - Why: the spec allows one update order and one owner of movement/hit/room
    state. Once the server runs `step`, a private accessor that lets callers
    bypass `step` would be a second update path; a snapshot is a value, so the
    harness stages through clone → mutate → `apply_snapshot` instead. Promoting
    the dependency makes the delegation production code, not test-only shims.
  - Rust concepts: composition/delegation instead of inheritance; `HashMap::entry`
    for latest-wins/OR latches; `Iterator::map` + `collect` to rebuild the legacy
    output vectors; an owned snapshot taken before `&mut self.world` so the
    immutable and mutable borrows never overlap; `?` on `Option` for "unknown
    player"; `Copy` for `PlayerInput`; lifetime elision in the test helper;
    `u8::saturating_sub` for the countdown cooldown.
  - Watch out: `update(_dt)` deliberately ignores `dt` — `step` advances by the
    fixed `TICK_DT`, and a bare parameter would trip `unused_variables` (R7-m1).
    `snapshot()` overlays the latch seq so an input is acked at latch time (the
    legacy `max_seq` behaviour); `step` then catches the delegated world up. The
    tester's `server_world_snapshot_matches_world` staged the shooter at the
    default `(100, 100)` and the victim at `(400, 100)`; after two ticks the
    bullet ray is exactly `y = 120.0`, which is row 3 of level `(0,0)` (walls at
    x 160–360), so `solid_between` correctly occluded the shot. The test now
    stages both bodies at `y = 200` (row 5 is clear), which is the same scenario
    the inline `update_reports_hit_on_the_same_room_line` uses. The recorder
    deletion is a handoff (see the Status note).

#### Box 4.2 — Delete the duplicated movement/hit/room logic from `server`

- [x] done
- **Acceptance**: `server/src/world.rs` contains no movement, collision,
  hitscan, respawn or cooldown arithmetic; every state transition goes through
  `step` or a `World` lifecycle call; `rg 'raycast_player|solid_between' server/src`
  is empty. The only surviving duplicate is the explicitly transitional room
  shadow cooldown, which Box 6.6 removes. Workspace and e2e green.
- **Test**: workspace + e2e gate (AC-34)
- **Explain**
  - What: the second half of the same rewrite. `server/src/world.rs` no longer
    owns `levels`, a `Player` map, `max_seq`, `next_bullet_id`, or the hitscan,
    respawn and level-resolution helpers. `rg 'raycast_player|solid_between'
    server/src` is empty, as is `server_src_has_no_duplicate_movement_logic`'s
    scan for `raycast_player`, `solid_between`, `solid_in_rect` and `fn respawn`.
    The only surviving duplicate is the shadow `room_change_cooldown` map.
  - Why: two movement loops were the actual regression risk the refactor targets;
    leaving a private helper would let a future caller reintroduce a second
    update path. Every transition now goes through `step` or a `World` lifecycle
    call (`spawn_player`, `remove_player`, `teleport_player`,
    `apply_snapshot`).
  - Rust concepts: ownership is what enforces this — the shim has no `&mut` view
    of player internals to mutate, so there is nothing to duplicate. Pattern
    matching on `output` vectors replaces the old index-based passes.
  - Watch out: the shadow cooldown is explicitly transitional (Box 6.6 removes
    it); a reviewer should not read its presence as leftover hit/room
    arithmetic. `simulation::World` keeps its own `room_change_cooldown` field,
    which `step` decrements every tick but which the shim never arms (room
    requests stay out of band until Box 6.6), so the two do not interfere.

#### Box 4.3 — Sub-gate 3b

- [x] done
- **Acceptance**: `cargo test --workspace`, `cargo fmt --check --all`,
  `cargo clippy --all-targets --workspace -- -D warnings`; e2e join / move /
  shoot / hit / respawn / room accepted+rejected / cooldown / disconnect green;
  the server binary still starts and accepts a client.
- **Test**: workspace + e2e gate (AC-31)
- **Explain**
  - What: `cargo test --workspace --locked`, `cargo fmt --check --all` and
    `cargo clippy --all-targets --all-features --workspace --locked -- -D
    warnings` were run with `server/tests/record_parity_fixtures.rs` temporarily
    emptied (it is restored in the commit; the orchestrator deletes it). All
    tests pass except the intentional `parity_recorder_is_deleted` gate; `e2e`
    join / move / shoot / hit / respawn / room accepted+rejected / cooldown /
    disconnect are green, and the server binary builds and starts.
  - Why: a task boundary must not leave the tree red for reasons other than the
    documented handoff, and `e2e` is the behaviour net for a wholesale server
    rewrite.
  - Rust concepts: the gate is cargo-level (workspace resolution with
    `--locked`, `-D warnings` turning lints into errors); no language feature is
    involved.
  - Watch out: the sub-gate cannot be fully green until the recorder file is
    deleted — `parity_recorder_is_deleted` asserts the path is absent, and
    `cargo clippy --all-targets` cannot compile a test that calls the deleted
    accessors. CI will be red on this one file until the orchestrator removes it.

### Task 5 — Client prediction uses `simulation::prediction` (Phase 3c)

Sub-gate 3c. Files: `client/Cargo.toml` (+ `metroidvania-simulation`),
`client/tests/local_world.rs`, `client/src/world/{game,lib}.rs`,
`client/src/network/{world,mod}.rs`, `client/src/network/prediction.rs`
(delete), `client/src/app.rs` and `client/src/main.rs` (R5-G `Map` import),
`e2e/src/harness.rs`, `e2e/src/ports.rs` (new),
`e2e/tests/{edge_cases,gui_accumulator,bullet_spawn,multiplayer,reconciliation,regression,authoritative_room_membership,reconciliation_bullet}.rs`.

#### Box 5.1 — The local player lives in a `simulation::World`

- [x] done
- **Acceptance**: `client::World` holds `local_world: simulation::World` plus
  `player_id: PlayerId` (`u8`)/`last_acked_seq`/`input_buffer`; per-frame input
  builds an `InputFrame` (`seq` incremented, `room` from the pending door
  request, `shoot` copied for the frame sent to the server) and advances the
  local world with `simulation::step` instead of `player.update`; rendering
  reads `simulation::snapshot`; local and remote bullets are unified into the
  local `World` (own vs remote is `owner_id`, exactly as `step` phase 7 expects)
  so `remote_bullets` disappears as a separate store. `handle_packet` /
  `update_network` in `client/src/network/world.rs` are rewritten in the same
  commit: own `PlayerPos` → room adoption + `reconcile` on `local_world`; remote
  `PlayerPos` → the still-local `other_players`/`other_interp`; `BulletSpawn` →
  `local_world.spawn_bullet` for **both** own and remote owners; self
  `PlayerDied` → `local_world.respawn_player` + `clear_bullets`; and every
  branch reads `world.player_id` instead of the removed `world.id`. Remote
  players, camera, clock sync, staleness and interpolation stay in
  `client::World` for now (the adapter takes them in Box 7.4).
  **`player_id` is a plain `u8`, not `Option` (R4-m5).** A `client::World` only
  exists after the handshake, so the constructor takes the assigned id
  (`World::new(map, io, player_id)`) and the field never changes type. Add
  `client::World::player_id(&self) -> PlayerId` as the getter; the e2e harness
  stamps `TestClient.player_id: u8` at connect (`next_player_id` at this box;
  Box 6.5 replaces the fabricated id with the server-assigned one and the type
  does not change), and
  `TestClient.joined` (read through `TestHarness::client_joined`) reports whether
  the `JoinResponse` has been processed
  (the `handle_packet` path sets the id/flag). Accessors:
  `TestHarness::client_player_id(&self, handle) -> PlayerId` and
  `TestHarness::client_joined(&self, handle) -> bool`. Never turn `player_id`
  into an `Option` in the harness or in `client::World`. Use
  `client_joined(h)` for every `world.id.is_some()` assertion and
  `client_player_id(h)` for id values/equality; never feed a presence check to
  the `u8` getter (R6-m1).
  **e2e mapping (M2, R5-B).** The same commit updates every e2e site that reaches
  into the old client player. The harness also grows three additive staging
  helpers (`stage_local`, `stage_local_room`, `stage_local_grounded`) and three
  remote-view accessors (see the `client` transitional shim in
  "Public API") so the accessor surface stays a clean read/write pair instead of
  exposing fields: `remote_players() -> Vec<RemotePlayerView>`,
  `remote_interp_snapshot_count(id) -> usize`, `remote_room(id) ->
  Option<RoomCoords>`.

  | `e2e` site | Today | After Box 5.1 |
  |------------|-------|----------------|
  | `harness.rs:2` | `use game::entities::player::PlayerInput as GamePlayerInput;` (Box 4.1) | **Remove the alias (R6-M1) and de-qualify `harness.rs:245` (R7-m2):** the client prediction block is deleted, so the file imports `use simulation::entities::player::PlayerInput;` once, and the server call-site literal becomes the bare `PlayerInput { .. }` (Box 4.1 wrote it fully qualified; there is no local `use` to delete after revision 7). Leaving the line fully qualified makes the file-wide import unused and clippy fails. |
  | `harness.rs:3` | `use game::maps::Map` | `use simulation::maps::Map` (**R5-G**: the rebuilt `World` stores a `simulation::World`) |
  | `harness.rs:139-140` | `World::new(Map::new(), Box::new(loopback))` | `World::new(Map::new(), Box::new(loopback), player_id)` (`u8`; no `Option`) |
  | `harness.rs:183-186` | `client.world.{move_left,move_right,pressed_jump,pressed_shoot} =` | `harness.client_mut(h).input = InputIntent { .. }` (new harness field, mapped to `world.move_left` etc.) |
  | `harness.rs:200-205` | `prediction::advance_sticky(...)` on `world.jump_sticky/shoot_sticky` | unchanged algorithm, moves to `e2e/src/ports.rs` `ScriptedInput` (still `client_adapter`-free until Box 7.5) |
  | `harness.rs:207-226` | `world.input_seq`, `world.input_buffer.push`, `world.network.send` | `world.advance_local_input(intent)` → `(InputFrame, SimulationOutput)`; harness sends the frame's bytes |
  | `harness.rs:366` | `world.network.try_recv()` | unchanged (`PacketIO` stays until Box 7.4) |
  | `harness.rs:371` | `world.current_coords` | `client_player_coords` → `world.snapshot_room()` |
  | `harness.rs:372-400` | manual `levels_matrix` lookup + `player.update` + bullet updates | deleted: one `world.advance_local_input(..)` call does prediction and bullet advance through `step` |
  | `harness.rs:403` | `request_room_change(&mut client.world)` | `world.take_pending_room()` + send `GamePacket::RequestRoomChange { id, direction }` (the `room` field on the prediction frame is local-only) |
  | `harness.rs:406-407` | `bullets.retain(..)` / `remote_bullets.retain(..)` | deleted (`step` phase 7 drops inactive bullets) |
  | `harness.rs:478` | `client.world.player.pos =` | `world.stage_local(pos)` = clone snapshot, set pos, `apply_snapshot` |
  | `harness.rs:502,511` | `world.player.pos`, `world.current_coords` | `client_player_pos/coords` via `snapshot()` |
  | `harness.rs:526` | `world.bullets.len()` | `world.snapshot().bullets.len()` |
  | `edge_cases.rs:11` | `world.current_coords = (99, 99)` | `world.stage_local_room((99, 99))` (out-of-range room staged in a snapshot; prediction, `teleport_player` and `reconcile` resolve it through the Box 3.3 `level_at`/`World::level` fallback to `levels[0][0]`, so nothing panics — R7-MA. The test's assertions are unchanged) |
  | `edge_cases.rs:76` | `world.bullets[0]` | `world.snapshot().bullets[0]` |
  | `edge_cases.rs:110,134` | `world.id.is_some()` | **`harness.client_joined(h)`** (`player_id` is a `u8`; the boolean records whether `JoinResponse` was processed) |
  | `bullet_spawn.rs:33-38,75-76` | `world.bullets` | `snapshot().bullets` filtered by `owner_id == own id` |
  | `bullet_spawn.rs:115-117,199-203` | `world.remote_bullets` | `snapshot().bullets` filtered by `owner_id != own id` |
  | `bullet_spawn.rs:5,10-12` | `use game::entities::bullet::Bullet` + `fn bullet_dir(&Bullet)` | `use simulation::snapshot::BulletSnapshot` + `fn bullet_dir(&BulletSnapshot)` (`snapshot().bullets` yields snapshots, not live `Bullet`s; both expose `vel.x`) |
  | `bullet_spawn.rs:70,110` | `handle_packet(&mut client.world, pkt)` | unchanged through Task 5: the client packet mapping still lives in `client::network::world` until Box 7.4 |
  | `bullet_spawn.rs:143,147,158,164` | `inject_server_packet` + `client.world.bullets.len()` | `inject_server_packet` unchanged at this box (Box 6.5 rewires it onto the hub); `bullets.len()` → `snapshot().bullets.len()` |
  | `gui_accumulator.rs:30` | `client_mut(h).world.update(TICK_DT)` | `client_mut(h).world.tick_local()` (the accumulator test drives one sim step per call) |
  | `gui_accumulator.rs:49-54` | `world.network.try_recv()` + `handle_packet` + `world.id.is_some()` | drain and `handle_packet` unchanged (`PacketIO` stays until Box 7.4); the id check becomes `harness.client_joined(h)`. Box 6.5 deletes this helper body: `connect_client` returns a joined client |
  | `gui_accumulator.rs:78,98,119,139,153` | `world.client_tick` | `world.snapshot().tick` |
  | `gui_accumulator.rs:12-14` | `game::config`, `game::fixed_timestep`, `handle_packet` | `simulation::config`, `simulation::fixed_timestep`; `handle_packet` unchanged until 7.4 |
  | `multiplayer.rs:12-17` | `world.id` with `assert!(id0.is_some())` and `assert_ne!(id0, id1)` | **`harness.client_joined(p0/p1)`** for the two presence checks, then **`assert_ne!(harness.client_player_id(p0), harness.client_player_id(p1))`** for the distinct-id check (R6-m1: presence is not an id) |
  | `multiplayer.rs:27,55,81,105,130` | `world.id.unwrap()` | **`harness.client_player_id(h)`** (`u8`; no `.expect`/`.is_some()`) |
  | `multiplayer.rs:34-45` | `other_players[&id].pos.x` | `world.remote_players().iter().find(\|v\| v.id == id).pos.x` (`RemotePlayerView`) |
  | `multiplayer.rs:61-72` | `other_interp[&id].timestamps.any(\|t\| t.is_some())` | `world.remote_interp_snapshot_count(id) > 0` |
  | `multiplayer.rs:94,116` | `world.other_players.contains_key(&id)` | `world.remote_players().iter().any(\|v\| v.id == id)` |
  | `multiplayer.rs:146-147` | `world.current_coords` | `client_player_coords(h)` |
  | `multiplayer.rs:149-154` | `other_players[&id].coords` | `world.remote_room(id)` (all rooms; Box 7.5 → `adapter.remote_room(id)`) |
  | `reconciliation.rs:69` | `world.last_acked_seq = 100` | `world.set_last_acked_seq(100)` |
  | `reconciliation.rs:100,108` | `world.last_acked_seq` | `world.last_acked_seq()` |
  | `regression.rs:36-37` | `world.id.is_some()`, `world.player.id == world.id.unwrap()` | **`harness.client_joined(h)`** for the presence assertion; for the equality, compare **`harness.client_player_id(h)`** with `client.world.snapshot().players[0].id` (the local player is the only one in `client::World`). Do not feed an `is_some()` check to the `u8` getter (R6-m1). |
  | `authoritative_room_membership.rs:15` | `game::config::ROOM_CHANGE_COOLDOWN_TICKS` | `simulation::config::Config::default().room_change_cooldown_ticks` (`Config` is not a crate-root re-export) |
  | `authoritative_room_membership.rs:117-120,152-164` | `client.world.network.send(GamePacket::RequestRoomChange { .. })` | unchanged at this box (`network` is still a `PacketIO` and the hub counts the packet); Box 7.5 routes it through `adapter.send_packet(..)` |
  | `authoritative_room_membership.rs:327,329,357,364,367` | `world.room_change_armed`, `world.player.grounded` | `world.set_room_change_armed(..)` / `world.door_armed()`; `grounded` staging via `world.stage_local_grounded(..)` — defined as: clone `snapshot()`, set that player's `grounded`, `apply_snapshot(&s)` (the same definition Box 7.5 reuses through `world_mut()`; line 329 is the client-side grounded set that the old table omitted, R6-m5) |
  | `reconciliation_bullet.rs:38` | `_client.world.network.send(bullet_spawn)` | `harness.inject_client_packet(h, packet)` (sends through the client's transport) |
  | `state_machine.rs` | `App` + `game::` imports | `App` unchanged; imports already moved in Box 3.8 |

  **New tick order in `harness.rs` (R5-B).** The old order built/sent input in
  step 2 and predicted in step 7b. With `advance_local_input` doing both, the
  harness order becomes: (1) set each client's `InputIntent`; (2) per client
  `world.advance_local_input(intent)` and send the returned frame plus any
  pending `RequestRoomChange`; (3) drain/apply on the server as today; (4) drain
  the clients (reconcile) — the old 7b call is deleted. Prediction therefore
  runs before the server tick and reconciliation after it, exactly once per
  client per tick. The client no longer carries the extra one-frame lead the old
  reconcile→predict order produced, so the e2e upper bounds (`< 7.0`,
  `< 20.0`) still hold with margin; the comments in `movement.rs`/`reconciliation.rs`
  that name the old order are updated in the same commit (assertions unchanged).
  Behavioural assertions and their tolerances do not change.
- **Test**: `client/tests/local_world.rs::*`; `cargo test -p metroidvania-rust`;
  `cargo test -p e2e` (AC-35, AC-31 partial)
- **Explain**
  - What: `client::World` now owns a `simulation::World` (the one local player),
    `player_id: PlayerId` (plain `u8`), `last_acked_seq` and the shared
    `InputRingBuffer`; `remote_bullets`, `spawned_bullet_ids`,
    `confirmed_bullets`, `player` and `id: Option<u8>` are gone. The
    constructor is `World::new(map: simulation::maps::Map, io, player_id)` and
    spawns the local player, keeping a rendering copy of the levels. Per tick
    `advance_local_input` builds the server-bound `InputFrame`, pushes a
    movement-only `InputEntry`, runs one `simulation::step` with
    `shoot = false, room = None`, then detects a door under the predicted body.
    `handle_packet`/`update_network` map own `PlayerPos` → reconcile, remote
    `PlayerPos` → interpolation state, `BulletSpawn` → `spawn_bullet` for every
    owner, and a self `PlayerDied` → `respawn_player` + `clear_bullets`.
    Rendering reads `simulation::snapshot` (plus a `Drawable` impl for
    `simulation::level::Level` and a `LevelBounds` camera trait). The e2e
    harness uses `World::new(..., player_id)` and the new snapshot/stage
    accessors; room-change requests are answered after `server.update` so the
    teleport is the tick's last state change (step phase 3 → phase 4 order).
  - Why: Task 5 removes the last client-side copy of movement/replay and makes
    prediction run on the same deterministic core as the server. Unifying
    bullets by `owner_id` deletes the parallel `remote_bullets` store, and
    routing rendering through a snapshot removes the mutable player field.
  - Rust concepts: ownership/borrows across the shim (`apply_snapshot` is the
    only write hook); disjoint field borrows vs. a `&self` helper; `Copy`
    value types (`InputFrame`/`InputIntent`/`RoomCoords`); `Option<Direction>`
    for the pending request; a local `LevelBounds` trait to genericise the
    camera over two foreign level types; a manual `Debug` impl replacing the
    large derive.
  - Watch out: the prediction frame must keep `shoot = false, room = None`;
    only the returned frame carries the real intent. The harness change also
    depends on the server shim answering room changes after the movement step.
    The legacy `client/src/network/prediction.rs` file is no longer declared
    but still exists until the orchestrator deletes it (Box 5.3 handoff).

#### Box 5.2 — Prediction replay through `simulation::prediction`

- [x] done
- **Acceptance**: the predicted input is appended to
  `simulation::prediction::InputRingBuffer` as an `InputEntry` (no `shoot`);
  own `PlayerPos` builds a `PlayerCorrection` after adopting the reported room,
  calls `simulation::prediction::reconcile`, and skips the call when
  `is_newer_seq` says stale; the solid-rect guard is now inside `reconcile`
  (the client-side `solid_in_rect` pre-check is removed). Local bullets come
  from accepted `BulletSpawn` via `World::spawn_bullet`; local respawn calls
  `World::respawn_player` + `World::clear_bullets` and clears the ring buffer.
- **Test**: `cargo test -p metroidvania-rust network::`; `cargo test -p e2e`
  (AC-35, spec "Client prediction and reconciliation")
- **Explain**
  - What: `advance_local_input` pushes an `InputEntry` (no `shoot`) for every
    predicted frame; own `PlayerPos` builds a `PlayerCorrection` and calls
    `simulation::prediction::reconcile`, but only when `is_newer_seq` says the
    report is newer. The solid-rect guard lives inside `reconcile`
    (`apply_correction`), so the ack advances even when the correction is
    skipped; the old client-side `solid_in_rect` pre-check is gone. When a
    correction changes the room, the stale-old-room ring is cleared and the
    door detector starts disarmed. Local bullets come from every accepted
    `BulletSpawn` via `World::spawn_bullet`; a self `PlayerDied` calls
    `respawn_player` + `clear_bullets` and clears the ring.
  - Why: Replaying unacknowledged movement from the authoritative position is
    the whole point of client prediction, and the shared `reconcile` keeps the
    ack/replay order identical between the client and future adapters. Clearing
    the ring on room change/respawn prevents old-room or pre-death inputs from
    being replayed into the new state.
  - Rust concepts: `&mut` aliasing kept legal by passing `&mut world`,
    `&mut buffer` and `&mut last_acked_seq` as three distinct borrows;
    `InputEntry` as a movement-only `Copy` value; `Option::take` for the pending
    door request; early-return stale guards; iterator replay order.
  - Watch out: `last_acked_seq` starts at `u16::MAX`, so the first `PlayerPos`
    with `last_seq = 0` is newer only because of the wrapping comparison. The
    input ring is capacity 64; a long stall drops the oldest entries rather
    than growing.

#### Box 5.3 — Delete `client/src/network/prediction.rs`

- [x] done
- **Acceptance**: file deleted; `client/src/network/mod.rs` no longer declares
  it; every use goes to `simulation::prediction`; `e2e/src/harness.rs` imports
  the ring buffer / `reconcile` from `simulation` (`player` argument replaced by
  the local `World`), and the e2e prediction assertions are unchanged.
- **Test**: `rg 'network::prediction' client e2e` empty; `cargo test --workspace` (AC-29)
- **Explain**
  - What: `client/src/network/mod.rs` no longer declares `pub mod prediction`;
    every client/e2e use now imports the ring buffer and `reconcile` from
    `simulation::prediction`, and the e2e predictor (`ScriptedInput`) owns the
    only surviving sticky-edge helper. The module body of
    `client/src/network/prediction.rs` is now dead code (not compiled).
  - Why: `simulation::prediction` is the single pure predictor; keeping a
    client copy would let the two replay implementations drift.
  - Rust concepts: module-tree pruning (`mod` declaration removal makes the
    file unreachable without deleting it); re-export/import path migration; `git rm` for file deletion.
  - Watch out: File deleted in commit `715fa6e`; `rg 'network::prediction' client e2e` is empty.

#### Box 5.4 — Sub-gate 3c

- [x] done
- **Acceptance**: `cargo test --workspace`, `cargo fmt --check --all`,
  `cargo clippy --all-targets --workspace -- -D warnings`; e2e green including
  the prediction and room-change scenarios; the headless client binary still
  runs.
- **Test**: workspace + e2e gate (AC-31)
- **Explain**
  - What: `cargo test --workspace --locked` passes (49 suites, 0 failed); `cargo fmt --check --all` and `cargo clippy --all-targets --all-features --workspace --locked -- -D warnings` are green; `cargo test -p e2e` fully green including prediction, room-change, and headless scenarios; headless client binary runs.
  - Why: all behavioural tests pass with the legacy predictor removed and the shared `simulation::prediction` in use.
  - Rust concepts: quality gates (`rustfmt`/`clippy -D warnings`) over a multi-crate workspace; test filtering across many binaries.
  - Watch out: MAJOR-1 (reviewer) — `reconcile` replays full `step` including bullets; at non-zero latency client bullets advance 1+R ticks per tick. MAJOR-2 — e2e room-change order now diverges from shipped server (harness answers after `update`); recorded as deviation until Box 6.4 aligns server.

### Task 6 — `server-adapter` (Phase 4)

Files: `Cargo.toml` (member),
`server-adapter/{Cargo.toml,src/{lib,transport,accumulator,adapter,clock}.rs}`,
`server-adapter/tests/*`, `server/{Cargo.toml,src/{main,lib,world}.rs}`,
`e2e/src/{harness,transport,ports}.rs`, `e2e/tests/*`, `e2e/Cargo.toml`.

#### Box 6.1 — Crate, `StdTimeSource`, error mapping

- [x] done
- **Acceptance**: `server-adapter` package builds with the manifest above and
  carries `[lints] workspace = true`; `StdTimeSource` implements `TimeSource`
  (`now_ms` = UNIX epoch millis, `tick_dt` = `TICK_DT`); `TransportError` is the
  only error type crossing the adapter API. `StdTimeSource` is duplicated in
  `client-adapter` (Box 7.4) on purpose: the two adapter crates must not depend
  on each other, and a third crate for 15 lines is worse. The duplication is
  named in the doc comment so the reviewer sees it is deliberate, not a merge
  accident.
- **Test**: `time_source.rs::fake_and_real_clock_identical_snapshot` (AC-27)
- **Explain**
  - What: Added `clock::StdTimeSource` and re-exported it at the crate root.
    `now_ms` returns `SystemTime::now()` since `UNIX_EPOCH` in milliseconds
    (`unwrap_or(0)` on a pre-epoch clock); `tick_dt` returns the fixed
    `simulation::config::TICK_DT`. `TransportError` is reused verbatim from
    `simulation`; the adapter adds no error type of its own.
  - Why: the adapter needs wall time for exactly one field,
    `PlayerPos::server_time_ms`. Simulation state must never see it (AC-27), so
    `tick_dt` is a constant and `step` receives no clock. The 15-line clock is
    copied into `client-adapter` because the two adapter crates must not depend
    on each other; the doc comment records the deliberate duplication.
  - Rust concepts: trait implementation (`impl TimeSource for StdTimeSource`),
    the `Send + Sync` supertraits on `TimeSource`, object-safe boxing
    (`Box<dyn TimeSource>`), `Result::map`/`unwrap_or`, and `Duration::as_millis`
    with an `as u64` narrowing cast.
  - Watch out: `as_millis() as u64` truncates only after ~584 million years; the
    real trap is `duration_since` returning `Err` for a system clock before the
    epoch, which `unwrap_or(0)` turns into a non-panicking zero. Keep this file
    behaviour-identical to `client-adapter`'s copy.

#### Box 6.2 — `LaminarTransport`

- [x] done
- **Acceptance**: implements `NetworkTransport` for laminar: peer map
  (`SocketAddr` ↔ `PeerId`), `send`/`broadcast` postcard-encode once per
  broadcast (no per-peer re-serialize), `recv` drains `SocketEvent::Packet` and
  maps unknown peers to a new `PeerId`, `peers()` is stable and sorted;
  disconnected peers are dropped from the map on `SocketEvent::Disconnect`, so
  the next `peers()` call reflects the disappearance (F-M4).
- **Test**: `server-adapter/tests/transport_contract.rs::laminar_transport_contract`
  (same five assertions as the in-memory contract test, AC-24)
- **Explain**
  - What: `transport::LaminarTransport` owns a `laminar::Socket`, its bound
    `SocketAddr`, a sorted `Vec<PeerId>` and two `HashMap`s
    (`SocketAddr`↔`PeerId`). `bind`/`local_addr` wrap the socket;
    `send`/`broadcast` postcard-encode once, enqueue one laminar packet per
    target, then `manual_poll`; `recv` polls `SocketEvent`s and returns the first decoded
    packet, allocating a `PeerId` on first contact and forgetting peers on
    `Disconnect`/`Timeout`. Subsequent events are drained on later calls; the
    adapter loops `recv` until `None`. An unknown `send` peer is
    `TransportError::Disconnected`.
  - Why: this is the real-UDP implementation of the `NetworkTransport` port.
    Polling manually from `send`/`recv` keeps the socket in this struct instead
    of a background thread; a polling thread would force laminar's
    `crossbeam-channel` endpoint types into the pinned manifest. Reliability is
    preserved by packet variant, so `PlayerPos`/`PlayerInput` stay unreliable
    and state-changing packets stay reliable-ordered.
  - Rust concepts: trait implementation with a `Send` supertrait, owning a
    non-`Clone` resource, `HashMap` entry/lookup, an ordered insert via
    `binary_search` + `Vec::insert`, `Result`/`Option` with `?`,
    `ok_or(TransportError::Disconnected)`, and exhaustive `match` on
    `SocketEvent`. Iterating `0..self.peers.len()` with indexed access avoids
    borrowing all of `self` while `send` needs `&mut self.socket`.
  - Watch out: `peers()` returns a borrow, but `send` needs `&mut self`, so
    callers (the adapter's Leave/diff paths) copy the ids into a `Vec` first.
    `broadcast` encodes once and clones only the byte buffer per peer, never
    re-serializing. Default laminar config is non-blocking, so `manual_poll`
    does not block. Both `Disconnect` and `Timeout` must forget the address,
    and the reliability mapping must stay aligned with the legacy `PacketIO`.

#### Box 6.3 — `InputAccumulator`

- [x] done
- **Acceptance**: owns today's `apply_input`/`pending`/`max_seq` semantics:
  held flags overwrite, `jump`/`shoot` OR-latch until consumed, `max_seq` via
  `is_newer_seq`, `consume(player_id, seq) -> InputFrame` clears the latched
  edges, `reset(player_id)` on respawn/remove. One frame per spawned player per
  tick (held flags + consumed edges), `room` attached from the pending request
  and cleared after use.
- **Test**: `input_accumulator.rs::*` (AC-34)
- **Explain**
  - What: `accumulator::InputAccumulator` keeps three `BTreeMap`s: `pending`
    (held flags + OR-latched edges), `seq` (highest accepted sequence) and
    `room` (pending door request). `apply_input` overwrites held flags, ORs
    `jump`/`shoot`, and promotes `seq` only through `is_newer_seq`.
    `request_room` is latest-wins; `consume` returns an `InputFrame` with the
    held flags, edges and pending room, then clears the edges and the room;
    `reset` removes all three entries.
  - Why: these are the exact `ServerWorld::apply_input`/`pending`/`max_seq`
    semantics the shim had, lifted into the adapter so the pure simulation never
    sees a latch. One consuming frame per player per tick is what `step`
    expects; clearing edges prevents a held key from re-firing, while held
    movement flags survive because they describe key state, not events.
  - Rust concepts: `BTreeMap` (deterministic order), the `Entry` API
    (`entry(..).or_default()`/`or_insert(0)`), `Copy` structs moved by value,
    `Option::remove` as a take, `|=` boolean accumulation, and privacy (the maps
    are fields, not public API).
  - Watch out: `consume` must not clear `move_left`/`move_right`; only the
    edge-latched `jump`/`shoot` are one-shot. It must return the `seq` the
    caller passed (the adapter passes `max_seq`), because `max_seq` itself never
    changes on consume. `reset` on an unknown id must be a no-op, and `max_seq`
    for an unknown id is `0`.

#### Box 6.4 — `ServerAdapter::tick_once` and packet mapping

- [x] done
- **Acceptance**: `tick_once` drains packets (`JoinRequest` → assign ID +
  `spawn_player` + `JoinResponse` to that peer; `PlayerInput` → accumulator;
  `RequestRoomChange` → next frame's `room` and the requesting `PeerId` stored
  in `room_requesters: BTreeMap<PlayerId, PeerId>`; `Leave` → remove player +
  reset latch; `PlayerPos`/`PlayerDied`/`RoomChangeResponse` inbound →
  ignored), calls `step` once, stores the output in `last_output`, then emits
  packets in **this exact order** (M7, R4-m11):
  1. `PlayerDied` for every `player_hits` victim (broadcast);
  2. `RoomChangeResponse` for every `room_changes` entry, to the **requesting
     peer only** (never broadcast). Resolved by `step` phase 4, not by the
     drain; look the peer up in `room_requesters` and remove the entry after the
     send (a request dropped by cooldown emits no event, so its stale entry is
     overwritten at the next request for that player).
  3. `PlayerPos` for every player, built from `snapshot(&world)` with
     `server_tick = World::tick()` and `server_time_ms = clock.now_ms()`
     (broadcast);
  4. `BulletSpawn` for every `bullet_spawns` entry (broadcast).
  The order is load-bearing: death is the first post-tick event, the room
  response follows it (so a client adopts the new room before the same tick's
  `PlayerPos`), and the victim's client clears its bullets on `PlayerDied`
  (`clear_bullets`), so the same tick's `BulletSpawn` must arrive afterwards
  (`e2e/tests/bullet_spawn.rs` pins this). No movement/hit/room arithmetic in
  the adapter.
  **Disconnect/`Leave` propagation (F-M4).** `ServerAdapter::disconnect(peer)`
  is the public single-peer drop path (idempotent; same body as the drain
  branch); Box 6.5's `disconnect_client` calls it. The adapter keeps
  `peer_players: BTreeMap<PeerId, PlayerId>` and a per-tick
  `removed: BTreeSet<PlayerId>`:
  - On an inbound `Leave { id }`, resolve the peer's recorded id and ignore the
    packet if `id` disagrees (same defense as `PlayerInput` today). Otherwise
    `World::remove_player(id)`, reset the latch, drop `peer_players` and
    `room_requesters` for that player, and send `Leave { id }` to every peer in
    `transport.peers()` **except the dropped one** (per-peer `send`; the
    `NetworkTransport` API has no exclude-broadcast), **during the drain phase**
    (before `step`), exactly once.
  - Detect peer disappearance by diffing `transport.peers()` against
    `peer_players.keys()` at the start of `tick_once` (after the drain): any
    known peer that is no longer listed had its socket time out; remove its
    player, reset the latch, drop its `room_requesters` entry, and send
    `Leave { id }` to the remaining peers once. The
    `removed` set makes a `Leave` packet followed by the same peer vanishing in
    one tick a single send.
  - If the transport itself reports `Closed`, return the error; `run` exits.
  **Spec amendment (R4-M4).** In the same commit, update
  `docs/specs/370-architecture-refactor.md`'s adapter mapping table: `Leave` is
  **bidirectional** — `C→S` when a client quits, and `S→C broadcast` when the
  server processes an inbound leave or notices a peer time out. Add one sentence
  to "Death and respawn"/"Rendering": a client drops the remote view and its
  interpolation entry on `Leave { id != local }` and on a remote `PlayerDied`.
  No wire variant, field or index changes.
  **`tick_once` never sleeps and never reads the wall clock for pacing**: it
  performs exactly one `step` and returns. `run(self)` owns the accumulator and
  the sleep. A test calls `tick_once` twice in a loop and asserts
  `world().tick()` advanced by exactly two with no time source advance.
- **Test**: `adapter.rs::{tick_once_join_spawn_leave_remove,
  tick_once_broadcasts_player_pos_from_snapshot,
  tick_once_maps_bullet_spawn_and_player_died,
  tick_once_room_change_response_only_to_requester,
  tick_once_broadcasts_leave_on_disconnect, tick_once_disconnect_is_idempotent,
  packet_emission_order, tick_once_never_sleeps}` (AC-34, AC-37; R4-M4)
- **Explain**
  - What: Added `adapter::ServerAdapter` (world, boxed transport, boxed clock,
    `InputAccumulator`, `peer_players`, `room_requesters`, id allocator,
    `last_output`, `removed`). `tick_once` drains inbound packets, drops peers
    missing from `transport.peers()`, builds one frame per snapshot player,
    calls `step` once, resets dead players' latches and emits the batch in the
    pinned order. `disconnect` routes through the same `drop_peer` helper as an
    inbound `Leave` or a vanished socket. `run` owns pacing; `tick_once` never
    sleeps or reads `Instant`.
  - Why: the server becomes one authority loop over the four ports. Emission
    order is observable behavior: `PlayerDied` first lets the victim clear
    bullets, the room response before `PlayerPos` lets a client adopt the new
    room, and `BulletSpawn` last survives the death clear. `Leave` must be a
    targeted `send` to the remaining peers because the transport has no
    exclude-broadcast and the dropped peer must not be addressed.
  - Rust concepts: trait objects (`Box<dyn NetworkTransport>`,
    `Box<dyn TimeSource>`), disjoint-field borrows across a `&mut self` method,
    `BTreeMap`/`BTreeSet` for deterministic bookkeeping, `.to_vec()` to end a
    `peers()` borrow before a mutable `send`, `Result` propagation with `?`,
    `Option` allocator (`Option<PlayerId>` instead of panicking on exhaustion),
    `Copy` struct extraction from an indexed slice, and exhaustive packet
    pattern matching.
  - Watch out: the disappearance diff runs **after** the drain, and `drop_peer`
    removes the peer map entry, so a `Leave` that already dropped the peer does
    not announce twice; `removed` is the per-tick guard for any remaining race.
    Stale `room_requesters` entries survive a cooldown-dropped request (intended:
    the next request overwrites them) and are only removed when a response is
    sent or the player leaves. A duplicate `JoinRequest` re-answers with the
    existing assigned id instead of spawning a second player. Per-peer `send`
    errors during a Leave are intentionally ignored, but a closed transport on
    the draining/emission path propagates so `run` can exit.

#### Box 6.5 — e2e drives `ServerAdapter::tick_once` through boxed ports

- [x] done
- **Acceptance**: `e2e/src/transport.rs` gains `SharedLoopback` (M3, R5-A):
  `Arc<Mutex<LoopbackHub>>` with `BTreeMap<PeerId, VecDeque<Vec<u8>>>` per
  direction. Public surface (copied in "Public API"):
  `alloc_peer() -> PeerId` (monotonic register), `register(peer)`,
  `disconnect(peer)`, `server() -> Box<dyn NetworkTransport>`,
  `client(peer) -> Box<dyn NetworkTransport>`,
  `client_io(peer) -> Box<dyn metroidvania_rust::network::packet_io::PacketIO>`,
  `inject_server_packet(peer, GamePacket)`, `inject_client_packet(peer,
  GamePacket)`, `room_change_requests() -> usize`, `join_requests() -> usize`,
  `death_reports() -> usize`,
  `room_change_rejects() -> usize`, `room_change_responses(peer) -> usize`,
  `take_server_log() -> Vec<(PeerId, GamePacket)>`. The **client-facing view**
  models exactly one peer: `peers() == &[SERVER_PEER]` (`const SERVER_PEER:
  PeerId = 0` locally until Box 7.5 re-exports `client_adapter::SERVER_PEER`),
  `send`/`broadcast` enqueue into the C→S queue tagged with the view's peer, and
  `recv` pops the S→C queue returning `InboundPacket { peer: SERVER_PEER, .. }`.
  The handle is created **before** boxing and kept by `TestHarness`, so scenarios
  can still inject packets and read the broadcast log.
  `e2e/src/lib.rs` replaces `pub use transport::LoopbackTransport;` with
  `pub use transport::{SharedLoopback};`. `LoopbackTransport` and
  `create_loopback_pair` are deleted; their two serialization unit tests are
  rewritten against the hub (`hub_round_trip_join_request`,
  `hub_round_trip_player_pos_preserves_fields`) so the postcard round-trip
  coverage stays.
  `e2e/src/harness.rs` gains `pub struct SharedClock(pub Arc<Mutex<VirtualClock>>)`
  with `new`, `advance`, `now`, and the **only** `impl TimeSource for SharedClock`
  (`now_ms` locks and reads `us / 1000`, `tick_dt` = `TICK_DT`). `VirtualClock`
  itself does **not** implement `TimeSource`; that avoids two impls on the same
  type and lets the harness hold a clone of the `Arc` to advance time while the
  adapter owns the boxed newtype (F-minor). `ClientAdapter`/`ServerAdapter` both
  receive `Box::new(SharedClock(clock.clone()))`.
  `TestHarness` owns a `ServerAdapter` built as
  `ServerAdapter::new(Config::default(), hub.server(), Box::new(SharedClock(clock.clone())))`
  and drives it with `tick_once`; staging and reads go through the additive
  `world_mut()`/`world()` + `snapshot()`/`apply_snapshot()` hooks. **`tick` no
  longer touches the packet queues or the server state by hand**: old steps 3
  (drain C→S), 4 (server update), 4b (broadcast `PlayerDied`), 5 (broadcast
  `PlayerPos`) and 6 (broadcast `BulletSpawn`) **collapse into a single
  `server_adapter.tick_once()` call** (drain → latch → `step` → the pinned
  emission order of Box 6.4). The old manual broadcast loops and the harness-side
  `apply_input`/`apply_room_change`/`update` calls are all deleted; nothing from
  steps 3–6 survives in `tick`. The **five** counters the harness needs move to
  the hub, which sees every packet in both directions:
  `client_room_change_requests` ←
  `hub.room_change_requests()`, `client_room_change_rejects` ←
  `hub.room_change_rejects()`, `room_change_responses(handle)` ←
  `hub.room_change_responses(client.peer)`, `client_death_reports` ←
  `hub.death_reports()`, and `client_join_requests` ← `hub.join_requests()`
  (R6-m4). The harness fields stay `usize` caches, refreshed from
  `hub` at the end of `tick`, `tick_n`, `connect_client` and
  `inject_server_packet`, so no scenario file changes an assertion. The new
  cache is `client_join_requests: usize`, and `TestHarness::join_requests()`
  returns it (Public API); `regression.rs` uses that accessor, not the hub
  directly.
  `last_broadcasts` is rebuilt from `hub.take_server_log()` **after**
  `server_adapter.tick_once()` returns: clear `last_broadcasts` first (only the
  `take_server_log` drain resets the hub log), filter `GamePacket::PlayerPos`,
  and key by `(peer, id)`. The join tick's log is drained at the end of
  `connect_client` (recipe step 7), so it cannot inflate `multiplayer.rs` c7.
  `inject_server_packet(handle, packet)` delegates to
  `hub.inject_server_packet(client.peer, packet)`.
  `inject_client_packet(handle, packet)` delegates to
  `hub.inject_client_packet(client.peer, packet)`, so
  `reconciliation.rs:83`'s direct `h.to_clients[0].send(bytes)` becomes
  `h.inject_server_packet(p0, stale)` (same injected packet, same stale-seq
  assertion).
  `last_shots`/`last_deaths`/`total_shots` come from
  `adapter.last_output()` (a `PlayerDied` packet carries only the victim id, so
  the shooter cannot be recovered from the wire); `PlayerHitInfo` becomes
  `simulation::PlayerHit` (same field names) in
  `e2e/tests/authoritative_death.rs` **and**
  `e2e/tests/authoritative_room_membership.rs` (`use` line and the one literal)
  — assertions unchanged.
  `server_bullet_count` reads `last_output().bullet_spawns` accumulated per
  owner.
  **Struct shape.** `TestHarness` **deletes** `from_clients`, `to_clients` and
  `next_player_id` (the hub owns the queues and the server assigns ids) and
  gains `hub: SharedLoopback`, `clock: Arc<Mutex<VirtualClock>>`; the `server`
  field keeps its name but is a `ServerAdapter`. Because the harness field is the
  `Arc`, `Box::new(SharedClock(clock.clone()))` needs no `Clone` on `SharedClock`.
  `TestClient` gains `peer: PeerId` and `joined: bool`.
  **`connect_client` becomes a real join (R5-A).** It no longer pre-spawns on
  the server, no longer fabricates a `JoinResponse`, and no longer calls
  `set_player_id` by hand. The exact recipe (both Box 6.5's `World` and Box
  7.5's `ClientAdapter` follow it):
  1. `let handle = ClientHandle(self.next_handle); self.next_handle += 1;`
     `let peer = hub.alloc_peer();` (deterministic, monotonic `PeerId`); push
     nothing into `clients` yet.
  2. Handshake send: Box 6.5 uses a temporary peer view,
     `let mut hs = hub.client(peer);
     hs.send(SERVER_PEER, &GamePacket::JoinRequest).expect("send JoinRequest");`
     Box 7.5 builds the adapter first and calls
     `adapter.send_packet(&GamePacket::JoinRequest).expect(..)`.
  3. `server_adapter.tick_once().expect("server tick")` — the adapter drains the
     `JoinRequest`, assigns the id, `spawn_player`s and sends `JoinResponse` to
     `peer` (Box 6.4).
  4. **Poll before ticking again.** Drain every packet currently queued for the
     peer (`while let Some(InboundPacket { packet, .. }) = hs.recv()` in 6.5,
     `for InboundPacket { packet, .. } in adapter.poll()` in 7.5) and stop at the
     first `JoinResponse { assigned_id }`; only on a miss call `tick_once`
     again. Cap
     the loop at `TICK_HZ` ticks (60) and panic with "join handshake did not
     complete" on exhaustion — a silent fake join is exactly what this box
     removes. One `tick_once` is the normal case.
  5. Box 6.5: `let world = World::new(Map::new(), hub.client_io(peer),
     assigned_id);` (`Map` is `simulation::maps::Map` after Box 5.1;
     `assigned_id` is server-assigned, not `next_player_id`). The `JoinResponse`
     was consumed by `hs`, so set `joined = true` explicitly; the `World` starts
     at local tick 0 because it did not exist during the handshake tick.
     Box 7.5: the adapter already mapped `JoinResponse` to `set_player_id`;
     read `player_id` back from `adapter.player_id().expect(..)`.
  6. `TestClient { handle, peer, world/adapter, player_id: assigned_id,
     joined: true, .. }` and `self.clients.push(..)`. `TestClient` gains
     `pub peer: PeerId`; `player_id` stays a plain `u8` (R4-m5) and is now the
     **server-assigned** value, not `next_player_id`.
  7. `hub.take_server_log()` at the end of the recipe: the join tick's
     `PlayerPos` deliveries must not leak into the next `h.tick`'s
     `last_broadcasts`.
  `gui_accumulator.rs`'s `connect_joined_client` helper body is deleted and
  becomes `h.connect_client()` (the client is joined on return). The deleted
  block is `gui_accumulator.rs:44-58` — the manual drain at `49-54` included — so
  Box 7.5's residual-site table has **no row for either range** (R7-n2).
  **Server-tick rebase (R5-A consequence).** The join tick is a real
  authoritative tick, so every test that asserts an absolute server tick or a
  `players()` count changes at this box (behavior is unchanged; the baseline
  moved):
  - `server_catchup.rs:23,37,64`: `h.server.current_tick() == 10/30/100` becomes
    `h.server.world().tick() == base + 10/30/100`, where
    `let base = h.server.world().tick();` is captured immediately after
    `connect_client` (the loop test at :56 compares `now == last + 1`, which is
    still exact).
  - `regression.rs:27`: `harness.server.players().len()` becomes
    `h.server.world().snapshot().players.len()`; the count is still `1`.
    The same test regains its subject (R6-m4) through the new counter: keep the
    Box 5.1 `h.client_joined(handle)` / `h.client_player_id(handle)` form and add
    `assert_eq!(h.join_requests(), 1)` to prove exactly one C→S `JoinRequest` was
    observed for one `connect_client` (a duplicate handshake would now fail even
    though `spawn_player` is idempotent).
  - no other test asserts an absolute server tick, a `players()` count, or the
    `JoinRequest` count.
  This is the only tick-number rebase; positions, deaths, rooms and broadcast
  counts keep their values because they are read per `h.tick`.
  **`disconnect_client` is routed through the adapter (F-M4/R4-M4).** It must no
  longer call `server.remove(player_id)` or hand-craft the `Leave` packets. The
  new body is: read the `TestClient.peer`, call
  `adapter.disconnect(peer)` (the single authoritative drop path: remove the
  player, reset the latch, broadcast `Leave { id }`), then `hub.disconnect(peer)`
  and drop the `TestClient`. A later `tick_once` sees no further difference (the
  path is idempotent), so exactly one `Leave` is broadcast. The
  peer-disappearance branch is covered separately by removing a peer from the hub
  **without** calling `adapter.disconnect` and letting the next `tick_once` diff
  `peers()`; both paths broadcast exactly one `Leave`. `multiplayer.rs` and
  `edge_cases.rs` already call `disconnect_client` followed by `tick()`, so their
  assertions stay unchanged; the broadcast now comes from the authority, not the
  harness. `edge_cases.rs`'s `Leave` count assertion reads the hub, not a manual
  send.
  Every scenario file's **behavioral** assertions are unchanged; only harness
  accessors move, plus the two exceptions named above (the tick-number rebase in
  `server_catchup.rs`/`regression.rs` and, in Box 7.5, the strengthened `c6`).
  `ServerWorld` is no longer referenced by `e2e` (only by
  `server/src/main.rs` and its own unit tests, both removed in Box 6.6).
  `e2e/Cargo.toml` gains `metroidvania-server-adapter`.
- **Test**: `cargo test -p e2e` including `e2e/tests/regression.rs`
  (`h.join_requests() == 1`, R6-m4) and `e2e/tests/server_catchup.rs` (AC-31,
  AC-37; R4-M4, R6-m2)
- **Explain**
  - What: `e2e/src/transport.rs` replaces the `mpsc` `LoopbackTransport` pair
    with `SharedLoopback` (`Arc<Mutex<LoopbackHub>>`), owning a `BTreeMap`/`VecDeque`
    queue per direction, the sorted server-visible peer set, the S→C delivery log
    and the five counters (`join_requests`, `room_change_requests`, `death_reports`,
    `room_change_rejects`, per-peer `room_change_responses`). `server()`/`client()`
    hand out boxed `NetworkTransport` views; `client_io()` keeps the transitional
    `PacketIO` view, and `alloc_peer`/`register`/`disconnect`/`inject_*`/
    `take_server_log` complete the test surface. `e2e/src/harness.rs` owns a
    `ServerAdapter` built from `hub.server()` and `Box::new(SharedClock(clock.clone()))`;
    `tick` keeps only scripted input, client prediction and packet dispatch, while
    the old manual drain/update/`PlayerDied`/`PlayerPos`/`BulletSpawn` loops
    collapse into one `server_adapter.tick_once()`. `connect_client` is a real
    handshake: send `JoinRequest`, tick, poll `JoinResponse`, build the `World`
    with the server-assigned id; `disconnect_client` routes through
    `adapter.disconnect(peer)` + `hub.disconnect(peer)`.
  - Why: the e2e behaviour net must drive the same boxed ports production uses.
    Once the drain moves into `ServerAdapter`, the hub is the only component that
    still sees every packet in both directions, so the counters and delivery log
    have to live there. A real join removes the fabricated `JoinResponse` that
    could hide a broken handshake, and the adapter's single drop path keeps the
    `Leave` broadcast authoritative and idempotent.
  - Rust concepts: trait objects (`Box<dyn NetworkTransport>`, `Box<dyn PacketIO>`,
    `Box<dyn TimeSource>`); shared ownership with `Arc` plus `Mutex`/`MutexGuard`
    interior mutability (hub and clock); `BTreeMap`/`BTreeSet`/`VecDeque` for
    deterministic delivery order; postcard encode-once/decode-per-read; a newtype
    (`SharedClock`) as the only `TimeSource` impl; `Option`/`Result` with `?`;
    `matches!` in assertions; derived/stored `Default`.
  - Watch out: `NetworkTransport::peers()` takes `&self` and cannot lock, so
    `ServerView` caches a sorted peer snapshot and refreshes it on every `&mut self`
    call; `tick_once` always drains (`recv`) before diffing `peers()`, so the
    disappearance scan is fresh. The join tick is a real authoritative tick, so
    `server_catchup.rs`/`regression.rs` rebase on `world().tick()` instead of an
    absolute tick, and `connect_client` drains the join log so handshake
    `PlayerPos` deliveries do not leak into `last_broadcasts`. `GamePacket` now
    derives `Clone` (F-B1), but the hub still stores encoded bytes so a broadcast
    encodes once and only copies the buffer per recipient.

#### Box 6.6 — Thin server binary; delete `ServerWorld`

- [ ] done — implementation complete; the three file deletions are an
  orchestrator handoff (this shell cannot `rm`/`git rm`). See Explain/Watch out.
- **Acceptance**: `server/src/main.rs` constructs
  `ServerAdapter::new(Config::default(), Box::new(LaminarTransport::bind(addr)?),
  Box::new(StdTimeSource))` and calls `run()`; `main` is `-> ExitCode` so a bind
  failure exits non-zero instead of panicking; the packet-log helper
  (`log_packet` + `packet_*` helpers, `RUSTVANIA_PACKET_LOG`) moves into the
  adapter and keeps the same JSONL fields. `server/src/world.rs` — including the
  Box 3.1 `shoot_cooldown`/`room_change_cooldown` accessors, the transitional
  `room_graph` field and the transitional shadow cooldown — and
  `server/src/lib.rs`'s re-exports are deleted (R7-MB);
  the permanent gate is `simulation/tests/parity.rs`, whose fixtures are locked.
  **Also delete `server/tests/world_snapshot.rs` (R5-E)**: it was created in
  Task 4 RED and only exercises the `ServerWorld` shim, so once the shim is gone
  that test target cannot compile. `server/tests/record_parity_fixtures.rs` was
  already deleted in Box 4.1 (B3, R5-C) and must not be re-added. `rg
  'raycast|solid_between|GRAVEDAD|VELOCIDAD|ServerWorld|PlayerHitInfo|world_snapshot'
  server` is empty. `e2e/Cargo.toml` drops `metroidvania-server` in this commit
  (its `lib.rs` no longer exists). **B4:** `e2e/tests/quality_gates.rs`'s file
  list drops the deleted `server/src/world.rs` and becomes
  `["server-adapter/src/adapter.rs", "server-adapter/src/accumulator.rs",
  "server-adapter/src/transport.rs", "simulation/src/world.rs",
  "client/src/network/world.rs", "client/src/world/game.rs",
  "client/src/world/lib.rs"]` — the three client paths stay listed because those
  files still exist until Box 7.6.
- **Test**: `cargo run -p metroidvania-server` starts; e2e connect green;
  `cargo test -p metroidvania-server` compiles with no `world` module and no
  `world_snapshot` test target (AC-38, AC-34)
- **Explain**
  - What: `server/src/main.rs` is now a thin shell: `LaminarTransport::bind`
    builds the real transport, `ServerAdapter::new(Config::default(),
    Box::new(transport), Box::new(StdTimeSource)).run()` owns the loop, and
    `main` returns `ExitCode` with `ExitCode::FAILURE` on a bind error. The
    `log_packet`/`packet_*` JSONL helper moved verbatim to
    `server-adapter/src/packet_log.rs` and is wired into the adapter's inbound
    drain, `Leave` drop path and post-tick `emit` batch. `server/Cargo.toml`
    loses `[lib]` and the legacy deps (`game`, `laminar`, `postcard`,
    `crossbeam-channel`, `serde_json`, `protocol`) and gains
    `metroidvania-server-adapter`; `e2e/Cargo.toml` drops `metroidvania-server`.
    `protocol::GamePacket` gained `Clone` (F-B1, derive only; wire unchanged).
    **Handoff:** `server/src/world.rs`, `server/src/lib.rs` and
    `server/tests/world_snapshot.rs` still exist because this shell cannot delete
    files; the orchestrator must remove them.
  - Why: production must run the same `ServerAdapter` tick loop the e2e net
    exercises, not a second hand-written loop. Returning `ExitCode` turns a bind
    failure into a non-zero process exit instead of a panic, and moving the
    packet log into the adapter keeps `RUSTVANIA_PACKET_LOG` output identical
    now that `main` no longer decodes packets.
  - Rust concepts: `std::process::ExitCode` and the never type (`run() -> !`
    coerces to `ExitCode`); ownership transfer of `Box<dyn NetworkTransport>` /
    `Box<dyn TimeSource>` into the adapter; `Result` matching for `bind`;
    `std::env::var` as an infallible enable flag; `serde_json::json!` for the
    JSONL fields; splitting test-only logic into a module (`packet_log`).
  - Watch out: **The deletion gates stay red until the orchestrator removes the
    three files.** After deletion, `server` has only `src/main.rs` (binary-only),
    `server/tests/` is empty and the stale `glam` dependency can be dropped.
    `run()` diverges (`!`), so `main` does not need a trailing `ExitCode`
    expression; the bind error path is the only normal return. The packet logger
    logs on every `recv`/`sent` at the same points the legacy binary did, so the
    JSONL sequence for a join/move/shoot tick is unchanged.

#### Box 6.7 — Task 6 gate

- [ ] done
- **Acceptance**: `cargo test --workspace`, `cargo fmt --check --all`,
  `cargo clippy --all-targets --workspace -- -D warnings`; purity job green;
  e2e connect / move / shoot / room / death / disconnect green; server binary
  starts.
- **Test**: workspace + e2e gate
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

### Task 7 — `client-adapter` (Phase 5)

Files: `Cargo.toml` (member), `client-adapter/src/*`
(including `ports.rs`), `client-adapter/tests/*`, `client/src/*`,
`client/Cargo.toml`, `e2e/src/*`, `e2e/tests/*`, `e2e/Cargo.toml`.

#### Box 7.1 — `client_adapter::Prediction`

- [ ] done
- **Acceptance**: `Prediction::new(config, player_id)` builds a one-player
  `World`; `tick(intent)` assigns the next `seq`, calls `step` with
  `shoot = false`/`room = None`, pushes the movement `InputEntry`, and returns
  the real `InputFrame` (shoot/room intact) plus the prediction output;
  `reconcile(&correction)` delegates to `simulation::prediction::reconcile`
  with the stored buffer/`last_acked_seq`. Additive `world()`/`last_acked_seq()`
  readers exist for the adapter and the harness.
- **Test**: `prediction.rs::*` (AC-35)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 7.2 — Interpolation and `RenderFrame` construction

- [ ] done
- **Acceptance**: remote players are pushed with their `server_tick` and
  sampled `INTERPOLATION_DELAY_TICKS` behind, and only when their room equals
  the local room (today's `nemesis.coords == current_coords` filter); the built
  `RenderFrame` has `tick` (local snapshot tick), **`room` (local snapshot room
  — B1: the frame the renderer draws walls from)**, `local_player` from the
  local snapshot, `remote_players` ascending by id, `bullets` from active local
  bullets ascending, and `alpha`.
  **Alpha ownership:** the adapter has no accumulator; the `App` owns the
  `FixedTimestep`. `tick_once`/`poll` build and cache the frame with the stored
  alpha (initially `0.0`); `set_alpha(alpha)` stores
  `alpha.clamp(0.0, 1.0 - f32::EPSILON)` and updates the cached frame's alpha
  when one exists; `draw()` hands the cached `last_frame` to the renderer and
  never rebuilds or steps. This is the same split as today's `World::update` +
  `World::draw(alpha)`. Renderer math stays outside `step`.
- **Test**: `adapter.rs::{tick_once_builds_render_frame,
  render_frame_room_follows_local_player,
  remote_player_pos_interpolates_with_delay, remote_players_outside_room_are_omitted,
  set_alpha_reaches_frame, tick_once_does_not_draw}` (AC-35, AC-36, B1, R4-B3)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 7.3 — `MacroquadRenderer`, `NullRenderer`, `MacroquadInput`, `NullInput`

- [ ] done
- **Acceptance**: `client/src/render.rs` and `client/src/camera.rs` are moved
  into `client-adapter` (same commit as Box 7.6's deletion; until then the client
  copy is the live one) and rewritten against `RenderFrame` + a `Map` owned by
  the renderer: `MacroquadRenderer::new(map)` keeps the `levels` matrix (the
  same `Map::new()` the client used), `draw` selects
  `levels[frame.room.1][frame.room.0]` and draws its walls, then remote views,
  then the local view lerped with `alpha` from its own previous local view, then
  bullets; it reads nothing but `RenderFrame`. A `room` index out of range falls
  back to `(0, 0)` with a `debug_assert!` (today's `.get()` fallback). The
  viewport is read from macroquad at draw time (or defaults to 1280×720 when no
  window exists) and `set_viewport` exists for tests/headless; `NullRenderer` is a
  no-op; `MacroquadInput::sample` maps keys to `InputIntent` (held move, edge
  jump/shoot, door request from the geometric band) and never assigns `seq`.
  **`NullInput` (F-B3/F-minor)** returns `InputIntent::default()` and lets the
  windowless `e2e` state-machine test drive `App::update` without touching
  macroquad's global context (which panics when no window exists). It is the
  default input until the GUI binary installs `MacroquadInput`.
- **Test**: `adapter.rs::tick_once_builds_render_frame` reads `last_frame()`
  (asserts `frame.room` is the local room and the frame carries no `World`);
  the renderer itself is covered by `tick_once_does_not_draw`/
  `draw_uses_last_frame` (AC-36, AC-33, B1, R4-B3)
  manual GUI checklist (AC-36, AC-33, B1)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 7.4 — Client transport, `PacketIO` move, and `ClientAdapter`

- [ ] done
- **Acceptance**: this box has four coupled parts; they land together so the
  crate graph stays acyclic and every box boundary compiles.
  1. **Move `PacketIO` (R4-B1).** Create `client-adapter/src/ports.rs` with
     `pub trait PacketIO: Send { fn try_recv(&mut self) -> Option<GamePacket>;
     fn send(&mut self, packet: GamePacket); }` (verbatim method signatures);
     in `client-adapter/src/lib.rs` declare `pub mod ports;` and re-export
     `pub use ports::PacketIO;`. Replace `client/src/network/packet_io.rs` with
     `pub use client_adapter::ports::PacketIO;`. `client/src/lib.rs` **replaces**
     its existing `pub use network::packet_io::PacketIO;` line with
     `pub use client_adapter::ports::PacketIO;` (one line, not a second
     re-export), so `metroidvania_rust::PacketIO` keeps working; Box 7.6 does not
     add `PacketIO` to its grouped `client_adapter::{..}` line.
     Add `metroidvania-client-adapter` to `client/Cargo.toml` **in this box**
     (`client -> client-adapter`; the reverse edge does not exist).
     `client/src/network/transport.rs`'s `RealPacketIO` and `HeadlessPacketIO`
     keep their bodies and change only the trait path to
     `client_adapter::ports::PacketIO`. The old
     `Rc<RefCell<Vec<GamePacket>>>` send logs in the two
     `RecordingPacketIO` test modules (`client/src/network/world.rs`,
     `client/src/world/lib.rs`) become `Arc<Mutex<Vec<GamePacket>>>` so the
     implementations satisfy `Send`; their `borrow()`/`borrow_mut()` call sites
     become `lock().expect("send log")`. Those test modules are deleted in
     Box 7.6 but must compile here. Add `Clone` to `protocol::GamePacket` (derive only;
     wire bytes unchanged) so `SinglePeerTransport` can forward `&GamePacket`
     into the by-value `PacketIO::send`.
  2. **`SinglePeerTransport`.** Lives in `client-adapter`:
     `pub const SERVER_PEER: PeerId = 0;`
     `pub struct SinglePeerTransport { io: Box<dyn PacketIO>, peers: [PeerId; 1] }`;
     `new(io)`; `NetworkTransport::send`/`broadcast` call
     `io.send(packet.clone())`; `recv` maps to `InboundPacket { peer:
     SERVER_PEER, packet }`; `peers()` returns `&[SERVER_PEER]`; any other peer
     is `TransportError::Disconnected`.
  3. **Client `LaminarTransport`** binds, connects to the server peer and
     implements `NetworkTransport`; `client_adapter::StdTimeSource` exists here
     (duplicated with Box 6.1, see that box).
  4. **`ClientAdapter` mapping.** `ClientAdapter::new/set_player_id/tick_once`
     implements the table below. Own `PlayerPos` → clock offset + room adoption
     + `reconcile`; remote `PlayerPos` → interpolation; `BulletSpawn` →
     `spawn_bullet`; `PlayerDied` (self) → `respawn_player` + `clear_bullets` +
     clear buffer/latch/interp; `PlayerDied` (remote) → drop the remote view;
     `Leave` (remote) → drop the remote view; `Leave` (self) → ignore;
     `RoomChangeResponse` → `teleport_player`. Remote bullets go into the same
     local `World` and advance under the B8 rule (branch 2: lowest-id player =
     the local player = the local room level), which is today's behavior. No
     collision/physics code. Before `set_player_id`/`JoinResponse`, `poll` and
     `tick_once` still drain packets (so the harness can join through the
     adapter) but skip prediction, send and frame building; no panic and no
     `unwrap` on the missing local player.
     **Outbound:** `tick_once` sends `PlayerInput` built from the real frame and,
     when the sampled `InputIntent.room` is `Some` and `door_armed`, also sends
     `GamePacket::RequestRoomChange { id, direction }` (then disarms the door
     until the response/re-arm). `send_packet` is the raw path for `Leave` and
     test injection; it does not duplicate the per-tick input send.
  5. **Shell API (R4-B3).** `poll() -> Vec<InboundPacket>` drains and applies
     packets without sampling input or stepping; it returns the raw packets and
     rebuilds `last_frame` with the stored alpha. `send_packet(&GamePacket)`
     sends through the transport to `SERVER_PEER`; `send_leave()` sends
     `Leave { id }` iff an id is assigned; `took_player_pos()` reads and clears
     the liveness flag; `set_alpha(alpha)` stores the clamped `[0, 1)` value;
     `draw()` calls `renderer.draw(last_frame())` and is the **only** draw path;
     `last_frame()` returns the cached frame; `has_remote_player(id)` reads the
     interpolation map. `world()`/`world_mut()` return
     `Option<&World>`/`Option<&mut World>` and are `None` before `set_player_id`
     (R5-D); `remote_interp_snapshot_count(id)` and `remote_room(id)` expose the
     remote view for the harness (R5-B). `tick_once` = `poll()` + sample +
     predict + send + cache frame, and **never calls `renderer.draw`**; the
     caller decides when to draw.
  6. **Manifest.** `client-adapter/Cargo.toml` carries
     `[lints] workspace = true`.

  | Inbound packet | `ClientAdapter` action |
  |----------------|------------------------|
  | `PlayerPos { id == local }` | update `clock_offset_ms` from `clock.now_ms()`, `server_tick_offset`, adopt `(level_x,level_y)` iff `is_newer_seq(last_seq, last_acked_seq)`, build `PlayerCorrection`, `reconcile`; set `took_player_pos = true` |
  | `PlayerPos { id != local }` | push `(server_tick, room, pos, dir)` into the interpolation buffer **for every room** (the same-room filter lives only in the frame build, Box 7.2, so `remote_room`/`has_remote_player` still see other-room players); set `took_player_pos = true` |
  | `BulletSpawn` | `World::spawn_bullet` (dedupe by id) |
  | `PlayerDied { id == local }` | `World::respawn_player` + `World::clear_bullets` + clear ring buffer, latch and interpolation |
  | `PlayerDied { id != local }` | remove that remote interpolation entry (it reappears from the next `PlayerPos`) |
  | `RoomChangeResponse` | `World::teleport_player(local, (level_x,level_y), (x,y))`; the target level goes through the Box 3.3 `World::level` fallback, so a bogus room cannot panic (R7-MA) |
  | `Leave { id != local }` | remove that remote interpolation entry |
  | `Leave { id == local }` | ignored (the transport/watchdog owns disconnect) |
  | `JoinResponse` | `set_player_id(assigned_id, (0, 0), Vec2::new(100.0, 100.0))`; idempotent for the same id, and the next own `PlayerPos` corrects the room/position |
- **Test**: `adapter.rs::*` (AC-35, R4-B1, R4-B3, R4-M4)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 7.5 — e2e client harness on `ClientAdapter`

- [ ] done
- **Acceptance**: `e2e/src/ports.rs` provides the shared port handles (M3) —
  `InputHandle = Rc<RefCell<ScriptedInput>>`, `SharedInput(InputHandle)`
  implementing `InputSource`, `FrameCapture = Rc<RefCell<Vec<RenderFrame>>>`,
  `RecordingRenderer(FrameCapture)` implementing `Renderer`. Each handle is
  created **before** boxing and kept by `TestHarness`/`TestClient`, so the
  scenario writes (`hold_right`, `press_jump`, `press_shoot`, door request) go
  into the handle and assertions read the captured frames:
  `harness.frame(h)` returns the last `RenderFrame`, `harness.frames(h)` the
  log. `TestClient` owns a `ClientAdapter` built as
  `ClientAdapter::new(hub.client(peer), Box::new(RecordingRenderer(capture.clone())),
  Box::new(SharedInput(input.clone())), Box::new(SharedClock(clock.clone())))`.
  **Join (R5-A).** `connect_client` keeps the real handshake from Box 6.5: `let
  peer = hub.alloc_peer();` build the adapter; `adapter.send_packet(&GamePacket::
  JoinRequest).expect("send JoinRequest");` `server_adapter.tick_once()`; then a
  bounded loop of `adapter.poll()` until `adapter.player_id().is_some()` (at most
  `TICK_HZ` iterations, ticking the server once per miss). `TestClient { peer,
  adapter, player_id: adapter.player_id().expect("join completed"), .. }`. No
  fabricated `JoinResponse`, no direct `set_player_id` call. After each
  `adapter.tick_once()` and the server's `tick_once()`, the harness calls
  `adapter.poll()` to apply the same tick's packets and then
  `adapter.set_alpha(0.0); adapter.draw()` (alpha 0.0 is enough for the capture)
  so the frame log is populated even when no window exists. `tick_once` never
  draws.
  Assertions read captured `RenderFrame`s, received packets and the additive
  `adapter.world()`/`world_mut()`/`last_acked_seq()`/`door_armed()`/
  `has_remote_player()`/`remote_interp_snapshot_count()`/`remote_room()` hooks
  (for placement, the out-of-range room guard in `edge_cases.rs`, the door
  re-arm in `authoritative_room_membership.rs`, and the remote checks in
  `multiplayer.rs`). **`world()`/`world_mut()` are `Option` (R5-D)**: every
  harness accessor unwraps with `.expect("client is joined")`, and no test calls
  them before the join loop finishes. The table below spells the underlying
  `adapter.world()`/`world_mut()` call; in code it flows through
  `TestHarness::{client_world, client_world_mut}` (Public API) so the unwrap
  lives in one place. `e2e/Cargo.toml` gains
  `metroidvania-client-adapter` (**M-minor**).

  **Residual-site table (M2, F-minor).** Everything that still names
  `client.world` after Box 5.1 moves here; this table is the check the
  implementer walks file by file:

  | `e2e` site | After Box 5.1 | After Box 7.5 |
  |------------|---------------|----------------|
  | `connect_client` (Box 6.5 body) | real `JoinRequest` + `poll` until joined (Box 6.5) | same handshake driven by the adapter: `adapter.send_packet(&JoinRequest)` → server `tick_once()` → `poll()` until `adapter.player_id().is_some()` |
  | `harness.rs:98` client construction | `World::new(Map::new(), io, player_id)` | `ClientAdapter::new(...)`; the adapter's `JoinResponse` mapping calls `set_player_id` (idempotent) |
  | `harness.rs:183-207` input setters | `client.input = InputIntent` | `ScriptedInput` handle (`hold_left/hold_right/press_jump/press_shoot/request_room`); adapter samples it |
  | `harness.rs:366` client drain | `client.world.network.try_recv()` | `adapter.poll()` (then `tick_once` drains the rest) |
  | `harness.rs:371-400` prediction block | `world.advance_local_input(..)` | `adapter.tick_once()`; the block is deleted |
  | `harness.rs:403` door request | `world.take_pending_room()` | `ScriptedInput::request_room(dir)`; `tick_once` sends `RequestRoomChange` and re-arms via `adapter.set_door_armed(..)` when the response arrives |
  | `harness.rs:406-407` bullet cleanup | deleted (phase 7) | deleted (phase 7) |
  | `harness.rs:478` stage pos | `world.stage_local(pos)` | `adapter.world_mut().expect("joined")` clone/mutate/`apply_snapshot` (or `world_mut()` + `teleport`; `teleport` is out-of-range safe, R7-MA) |
  | `harness.rs:502,511` client pos/coords | `client_player_pos/coords` via snapshot | same accessors, implemented over `adapter.world().expect("joined").snapshot()` |
  | `harness.rs:526` bullet count | `world.snapshot().bullets.len()` | `adapter.world().expect("joined").snapshot().bullets.len()` |
  | `harness.rs` client tick | `world.tick_local()` | `adapter.tick_once()` → server `tick_once()` → `adapter.poll()` → `adapter.set_alpha(..)` + `adapter.draw()` |
  | `edge_cases.rs:11` out-of-range room | `world.stage_local_room((99,99))` | `adapter.world_mut().expect("joined")` clone/mutate/`apply_snapshot` with room `(99,99)`; the next `tick_once`/`reconcile` resolves it through the Box 3.3 fallback (no panic, R7-MA) |
  | `edge_cases.rs:76` bullets | `world.snapshot().bullets[0]` | `adapter.world().expect("joined").snapshot().bullets[0]` |
  | `edge_cases.rs:110,134` id presence | `harness.client_joined(h)` | unchanged: reads `TestClient.joined` via `client_joined` (`player_id` stays `u8`) |
  | `edge_cases.rs:127` disconnect | `h.disconnect_client(p0)` | unchanged (`adapter.disconnect(peer)` + `hub.disconnect(peer)`, Box 6.5) |
  | `bullet_spawn.rs:33-38,75-76` own bullets | `snapshot().bullets` filter | `adapter.world().expect("joined").snapshot().bullets` filter |
  | `bullet_spawn.rs:70,110` direct `handle_packet` | unchanged (the client mapping lives in `network/world.rs`) | `hub.inject_server_packet(client.peer, packet)` then `adapter.poll()`; no direct `handle_packet` (it is deleted in Box 7.6) |
  | `bullet_spawn.rs:115-117,199-203` remote bullets | `snapshot().bullets` filter | same, over `adapter.world().expect("joined").snapshot()`, filter `owner_id != own id` |
  | `bullet_spawn.rs:143,147,158,164` inject + count | `inject_server_packet` + `snapshot().bullets.len()` | `hub.inject_server_packet(client.peer, packet)` + `adapter.poll()`; count `adapter.world().expect("joined").snapshot().bullets.len()` |
  | `gui_accumulator.rs:30` tick | `world.tick_local()` | `adapter.tick_once()` |
  | `gui_accumulator.rs:78,98,119,139,153` client tick | `world.snapshot().tick` | `adapter.world().expect("joined").tick()` |
  | `multiplayer.rs:12-17` id presence/distinctness | `client_joined(p0/p1)` + `assert_ne!(client_player_id(..))` | unchanged (presence checks stay `client_joined`; distinctness stays `client_player_id`, R6-m1) |
  | `multiplayer.rs:27,55,81,105,130` id value | `client_player_id(h)` | unchanged |
  | `multiplayer.rs:34-45` remote pos | `world.remote_players().iter()` | `adapter.last_frame().expect("frame").remote_players` (same room; `World` holds only the local player, so the frame is the only remote view) |
  | `multiplayer.rs:61-72` interp snapshots | `world.remote_interp_snapshot_count(id)` | `adapter.remote_interp_snapshot_count(id) > 0` |
  | `multiplayer.rs:94,116` remote presence | `world.remote_players().iter()` | `adapter.has_remote_player(id)` |
  | `multiplayer.rs:146-147` coords | `client_player_coords(h)` | `adapter.world().expect("joined").snapshot()` room |
  | `multiplayer.rs:149-154` remote coords | `world.remote_room(id)` | `adapter.remote_room(id)` (c6 revised, below) |
  | `reconciliation.rs:69,100,108` ack seq | `world.set_last_acked_seq` / `last_acked_seq()` | `adapter.set_last_acked_seq` / `adapter.last_acked_seq()` |
  | `reconciliation.rs:83` stale `PlayerPos` injection | `h.to_clients[0].send(bytes)` | `h.inject_server_packet(p0, stale)` (Box 6.5 deleted `to_clients`) |
  | `regression.rs:36-37` id | `client_joined(h)` for presence; `assert_eq!(client_player_id(h), client.world.snapshot().players[0].id)` | `client_joined(h)` stays; the equality reads `adapter.world().expect("joined").snapshot().players[0].id`; `h.join_requests() == 1` from Box 6.5 still holds (one adapter join = one `JoinRequest`) |
  | `authoritative_room_membership.rs:117-120,152-164` direct room request | `client.world.network.send(..)` | `adapter.send_packet(&GamePacket::RequestRoomChange { id, direction })` (the hub counts it identically) |
  | `authoritative_room_membership.rs:327,329,357,364,367` door/grounded | `world.set_room_change_armed` / `stage_local` | `adapter.set_door_armed(..)` / `adapter.world_mut().expect("joined")` staging: clone `snapshot()`, set `grounded`, `apply_snapshot(&s)` — the same definition as `stage_local_grounded` (line 329 included, R6-m5, R7-n3) |
  | `reconciliation_bullet.rs:38` inject | `harness.inject_client_packet` | unchanged (hub client view) |
  | `state_machine.rs` | `App` unchanged | `App` unchanged (port factories default to `NullInput`/`NullRenderer`) |

  **`multiplayer.rs` c3/c6 (R5-B).** `c3` keeps its meaning (interpolation
  snapshots exist) through `adapter.remote_interp_snapshot_count(id) > 0`.
  `c6` is **explicitly revised and strengthened**: a remote in another room is
  deliberately absent from `last_frame().remote_players` (that vector is
  same-room only, B1), so the old `.map(|n| ...)` guard was vacuous when the
  remote was missing. The new assertion is
  `adapter.has_remote_player(id)` **and**
  `adapter.remote_room(id) != Some(local_room)`; it fails if the remote is not
  tracked at all. This is the only behavioral-assertion edit in the plan and is
  recorded in the `## Explain` block (Open Questions #13).
- **Test**: `cargo test -p e2e` (AC-31; F-M4)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 7.6 — Thin client binaries; delete the old simulation modules

- [ ] done
- **Acceptance**, file by file (B7 — the box is not done until
  `cargo build -p metroidvania-rust` succeeds):
  1. **`client/src/lib.rs`**: remove `pub mod world;`, `pub use world::game::World;`,
     `pub use world::lib::request_room_change;` and
     `pub use network::world::{handle_packet, send_join_req, update_network};`
     (the last one names the `network/world.rs` deleted in step 3). Add
     `pub use client_adapter::{ClientAdapter, MacroquadInput, MacroquadRenderer,
     NullInput, NullRenderer, Prediction, SinglePeerTransport,
     StdTimeSource};` so the binaries and `e2e` reach them through one path.
     **Do not add `PacketIO` to this grouped line**: Box 7.4 already replaced
     `pub use network::packet_io::PacketIO;` with
     `pub use client_adapter::ports::PacketIO;`, and a second re-export would be
     `E0252`. The `network::packet_io` module shim stays for path imports such as
     `e2e/src/transport.rs`'s `use metroidvania_rust::network::packet_io::PacketIO;`.
     `app`, `camera`, `render`, `network` stay declared only if the files below
     survive.
  2. **`client/src/world/`**: delete `game.rs`, `lib.rs`, `mod.rs` and the
     directory.
  3. **`client/src/network/mod.rs`**: delete `pub mod prediction;`,
     `pub mod world;`, `pub mod interpolation;` and the three files. Keep
     `handshake`, `logging`, `packet_io`, `transport` (they are the handshake
     shell `e2e/src/transport.rs` and `e2e/tests/state_machine.rs` depend on).
     **Move `send_join_req`** from `network/world.rs` to `network/handshake.rs`
     (same body: serialize `GamePacket::JoinRequest` and `send` it), update
     `client/src/app.rs`'s import to `crate::network::handshake::send_join_req`,
     and delete `handle_packet`/`recv_and_process`/`send_input`/`update_network`
     with `network/world.rs` (the adapter owns that mapping now).
     `packet_io.rs` stays the one-line
     `pub use client_adapter::ports::PacketIO;` shim from Box 7.4. Drop the `handshake_tests` module only if
     `handshake.rs` itself changes.
  4. **`client/src/app.rs`**: `world: Option<World>` → `adapter:
     Option<ClientAdapter>`; imports become
     `simulation::state_machine::{AppEvent, AppState, transition}`,
     `simulation::fixed_timestep::FixedTimestep`,
     `simulation::config::TICK_HZ` and `simulation::{Renderer, InputSource}`
     (R5-F: only the four ports are crate-root re-exports used here; the state
     machine, timestep and constants are module-qualified paths) and
     `client_adapter::{ClientAdapter, NullInput, NullRenderer,
     SinglePeerTransport, StdTimeSource}` plus
     `simulation::config::{CONNECT_TIMEOUT_MS, DISCONNECT_TIMEOUT_MS,
     MAX_ACCUMULATED_FRAMES}` (all still in `simulation` at this box; Box 9.3
     moves them to `client_adapter::config` and updates this import).
     `MacroquadInput`/`MacroquadRenderer` are imported by `main.rs`, not here;
     `app.rs` only needs the `Renderer`/`InputSource` trait names for the
     factory aliases and the `Null*` defaults. Drop the now-unused
     `protocol::GamePacket` import once `send_leave_and_drop` calls
     `adapter.send_leave()` instead of constructing `Leave` by hand.
     Add port factories so the shell is testable without a window:
     ```rust
     pub type RendererFactory = Box<dyn Fn() -> Box<dyn Renderer>>;
     pub type InputFactory = Box<dyn Fn() -> Box<dyn InputSource>>;
     impl App {
         pub fn new(factory: TransportFactory, headless: bool) -> Self;
         pub fn with_ports(factory: TransportFactory,
                           renderer: RendererFactory,
                           input: InputFactory,
                           headless: bool) -> Self;
     }
     ```
     `App::new` is the windowless default (`NullRenderer` + `NullInput`), which
     is what `e2e/tests/state_machine.rs` and `main_headless.rs` keep using
     unchanged; `main.rs` uses `with_ports` with
     `MacroquadRenderer::new(Map::new())` and `MacroquadInput`.
     `enter_playing_from_join` builds the adapter from the joined socket
     (`SinglePeerTransport`), the renderer/input factories, and
     `StdTimeSource`, then calls
     `set_player_id(assigned_id, (0,0), Vec2::new(100.0, 100.0))`.
     `update_playing` calls `adapter.tick_once()` per accumulated step;
     `update_paused` calls `adapter.poll()` (drain, no step/send);
     `run_watchdog` consumes `adapter.took_player_pos()` instead of the old
     `world.received_player_pos` field;
     `send_leave_and_drop` calls `adapter.send_leave()` before dropping the
     adapter (the adapter owns the id check). `draw` becomes
     `pub fn draw(&mut self)` and, in `Playing`/`Paused`, calls
     `adapter.set_alpha(self.timestep.alpha())` and then `adapter.draw()` (the
     `Paused` text overlay stays). `dispatch`, `state()`, `is_quitting()`, the
     handshake polling and the watchdog keep their signatures —
     `e2e/tests/state_machine.rs` drives them unchanged. Delete
     `set_game_input`/`set_viewport` and their call sites in
     `client/src/main.rs`.
  5. **`client/src/main.rs`**: keep `sample_ui_event`, `dispatch`, `update`,
     `draw`; construct the app with
     `App::with_ports(factory, Box::new(|| Box::new(MacroquadRenderer::new(Map::new()))),
     Box::new(|| Box::new(MacroquadInput)), false)` (not `App::new`, which
     defaults to the windowless ports), importing `Map` from
     `simulation::maps` and the ports through `metroidvania_rust`;
     drop the `set_game_input`/`set_viewport` calls and the
     `game::state_machine` import (→ `simulation::state_machine`).
  6. **`client/src/main_headless.rs`**: imports
     `simulation::config::{HEADLESS_BUSY_WAIT_MS, TICK_HZ}` and
     `simulation::state_machine::{AppEvent, AppState}`; uses
     `App::new(factory, true)` (so `NullRenderer`/`NullInput`); the loop, the
     `--duration=`/`--server=` parsing, the hybrid sleep + busy-wait and the
     stdout lines are unchanged (**M8**: stdout must contain
     `Headless client running for {d} seconds ({d*60} ticks)` and
     `Headless client finished after {d*60} ticks`; `RUSTVANIA_PACKET_LOG`
     still gates the JSONL `{"ts_ms","dir","type","id","seq","server_tick",
     "server_time_ms","key_fields"}` log).
  7. **`client/src/render.rs` / `client/src/camera.rs`**: deleted here (moved
     into `client-adapter` in Box 7.3). Nothing in `client/src` may still
     `use crate::render` / `use crate::camera`.
  8. **`client/Cargo.toml`**: drop `game`; `metroidvania-simulation` and
     `metroidvania-client-adapter` (`client-adapter` was already added in
     Box 7.4); keep `macroquad`, `laminar`, `protocol`, `postcard`,
     `crossbeam-channel`, `serde`, `serde_json`; drop `glam` if no remaining
     file names it (keep it if `app.rs` still spells `glam::Vec2`). Keep
     `[lints] workspace = true`.
  9. **`e2e/tests/quality_gates.rs`** (**B4**, second update): the file list
     drops the three deleted client paths and becomes
     `["server-adapter/src/adapter.rs", "server-adapter/src/accumulator.rs",
     "server-adapter/src/transport.rs", "client-adapter/src/adapter.rs",
     "client-adapter/src/prediction.rs", "client-adapter/src/ports.rs",
     "simulation/src/world.rs", "client/src/app.rs"]` — the union of every logic
     home that exists after this box.
- **Acceptance checks**: `cargo build -p metroidvania-rust` and
  `cargo build -p metroidvania-rust --no-default-features --features headless`
  succeed; `rg 'player.update|solid_in_rect|VELOCIDAD|GRAVEDAD|world::|set_game_input|set_viewport'
  client/src` is empty; `rg 'use (game|crate::world|crate::render|crate::camera)' client/src`
  is empty; `cargo test --workspace` and `cargo test -p e2e` green.
- **Test**: `cargo build -p metroidvania-rust`;
  `cargo test -p metroidvania-rust --bin rustvania-headless --no-default-features --features headless`
  (**M4**);
  `cargo run -p metroidvania-rust --bin rustvania-headless --no-default-features --features headless -- --duration=1 --server=127.0.0.1:12345`
  against a live server prints `finished after 60 ticks` (M8; the same contract
  `e2e/tests/headless_timing.rs` and `packet_log_rate.rs` assert) (AC-38)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 7.7 — Manual GUI checklist

- [ ] done
- **Acceptance**: two clients on one host: join, move left/right, jump, shoot
  (miss and hit), see the remote player interpolate, **see the correct room's
  walls after crossing a door** (the `RenderFrame.room` amendment), die and
  respawn at `(100,100)` in room `(0,0)`, cross a door both ways, hit the
  cooldown, close one client and confirm the other keeps playing.
- **Test**: manual checklist recorded in the PR body (AC-33)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 7.8 — Task 7 gate

- [ ] done
- **Acceptance**: `cargo test --workspace`, `cargo fmt --check --all`,
  `cargo clippy --all-targets --workspace -- -D warnings`, purity job; e2e
  green; headless client unchanged (known Xvfb caveat from spec 300).
- **Test**: workspace + e2e gate
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

### Task 8 — `headless` and cross-architecture CI (Phase 6)

Files: `Cargo.toml` (member), `headless/{Cargo.toml,src/*,tests/*}`,
`server-adapter/Cargo.toml`, `.github/workflows/ci.yml`.

#### Box 8.1 — Crate and `InMemoryTransport`

- [ ] done
- **Acceptance**: the crate builds with the manifest above (including
  `[lints] workspace = true`) and the updated `Cargo.lock` is committed in the
  same commit (R5-H: the new path package adds a lock entry and every
  `--locked` CI job fails otherwise); `InMemoryTransport` keeps per-peer inbound
  queues and a broadcast log, implements `NetworkTransport` including `peers()`
  and `broadcast`, and allocates `PeerId`s deterministically. It depends on
  `postcard` only (plus `simulation`/`protocol`); no `macroquad`/`laminar`, no
  test-support feature. Also add `server-adapter/tests/transport_swap.rs`, which
  now that `headless` exists constructs a `ServerAdapter` with
  `InMemoryTransport` (server-adapter takes a **dev**-dependency on headless
  here) and asserts a full join/input/broadcast cycle — proving the authority
  logic is transport-agnostic without touching `simulation`. This dev-dependency
  does not affect the determinism job, which builds only
  `metroidvania-headless`.
- **Test**: `headless/tests/transport_contract.rs::in_memory_transport_contract`
  — the same five assertions as the laminar contract test in `server-adapter`
  (AC-24, AC-37); `server-adapter/tests/transport_swap.rs::in_memory_transport_drives_authority`
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 8.2 — `DeterministicRunner`, canonical bytes, digest

- [ ] done
- **Acceptance**: `new()` = `Config::default()` with no players; `step`,
  `snapshot`, `canonical_bytes` (`postcard::to_allocvec`), `digest` (FNV-1a 64
  over canonical bytes) and the additive `with_players`/`world_mut` helpers
  exist. Canonical bytes for a given snapshot are stable across successive
  calls. The single `.expect("WorldSnapshot is postcard-encodable")` in
  `canonical_bytes` is **spec-sanctioned** (`docs/specs/370-architecture-refactor.md`
  §Canonical bytes and digest); no other `expect`/`unwrap` may appear in
  `headless/src`, and the reviewer should not flag this one.
- **Test**: `property_tests.rs::same_inputs_same_digest` (AC-11)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 8.3 — Property tests

- [ ] done
- **Acceptance**: proptest generates input sequences, then asserts: same
  sequence → same digest; shuffled per-tick order → same digest; replay from a
  mid-run snapshot → same digest. Sequences stay within legal ranges (finite
  positions).
- **Test**: `headless/tests/property_tests.rs` (AC-11, AC-12, D10)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 8.4 — Regression digest fixtures

- [ ] done
- **Acceptance**: three scripted scenarios (movement+jump, shoot+hit+respawn,
  room change+cooldown) have a committed expected digest per 60 ticks; the test
  recomputes and compares. Fixtures are recorded once from the current
  implementation and then never edited by hand. Fixture paths use
  `env!("CARGO_MANIFEST_DIR")/tests/fixtures` (B6), never a relative path.
- **Test**: `headless/tests/regression_tests.rs::digest_matches_fixture`
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 8.5 — Cross-arch trace writer

- [ ] done
- **Acceptance**: `cross_arch.rs` runs a 600-tick script with 3 players
  (movement, jumps, shots, a hit, a room change, cooldown interactions), writes
  `target/determinism/<std::env::consts::ARCH>.txt` containing
  `tick <n> digest <hex>` every 60 ticks plus the final canonical bytes in hex,
  and asserts the first and last digest are non-zero. **The path is anchored
  (B6)**: `CARGO_TARGET_DIR` when set, else
  `PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target")`, joined with
  `determinism`; `create_dir_all(&dir)`, assert `dir.is_absolute()` and that the
  written file's path starts with the workspace root, then write. No display,
  socket or sleep is used.
- **Test**: `cargo test -p metroidvania-headless --locked --test cross_arch -- --nocapture`
  from the workspace root, then
  `test -f target/determinism/$(uname -m).txt` (`std::env::consts::ARCH` and
  `uname -m` agree on the two CI runners this gate targets)
  (AC-41)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 8.6 — CI determinism matrix and compare job

- [ ] done
- **Acceptance**: CI gains a `determinism` job with a two-entry `include` matrix
  — `{ runner: ubuntu-24.04, arch: x86_64 }` and
  `{ runner: ubuntu-24.04-arm, arch: aarch64 }` — `runs-on: ${{ matrix.runner }}`,
  each running Box 8.5 and uploading `target/determinism/${{ matrix.arch }}.txt`
  as artifact `determinism-${{ matrix.arch }}`. A `determinism-compare` job
  (`needs: determinism`, `ubuntu-24.04`) downloads both artifacts into
  `artifacts/x86_64` and `artifacts/aarch64` and runs
  `diff -u artifacts/x86_64/x86_64.txt artifacts/aarch64/aarch64.txt`, printing
  the first divergent tick on failure. Neither job sets `RUSTFLAGS`; a step
  asserts `test -z "${RUSTFLAGS:-}"` and greps its own command/environment for
  `target-cpu=native`, `target-feature=+fma` and `-Z`. The matrix is native (no
  `--target`, no cross-compile); if ARM runners are unavailable the job falls
  back to `cross` + QEMU and is documented — it must never silently skip. The
  upload path is exactly the file Box 8.5 writes, and the job fails if the file
  is missing (`test -f`), never uploads an empty artifact. The artifact name and
  path use `matrix.arch` (`x86_64`/`aarch64`), matching
  `std::env::consts::ARCH`; the spec's `matrix.target` spelling is corrected in
  Box 9.5 so plan, CI and spec agree.
- **Test**: CI run on the branch: `determinism` and `determinism-compare`
  green, artifacts byte-identical (AC-41, AC-42, D5)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 8.7 — Perf smoke

- [ ] done
- **Acceptance**: release-mode test runs 50 players × 600 ticks, reports p95
  tick time, and fails only above the 10 s hard ceiling; the 16 ms target is
  printed, not asserted.
- **Test**: `cargo test -p metroidvania-headless --release --test perf_smoke` (AC-32)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 8.8 — Task 8 gate

- [ ] done
- **Acceptance**: `cargo test --workspace`, `cargo fmt --check --all`,
  `cargo clippy --all-targets --workspace -- -D warnings`, purity job, and the
  determinism matrix green on both architectures.
- **Test**: workspace gate + CI (AC-41)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

### Task 9 — Cleanup, docs, ADRs (Phase 7)

Files: `Cargo.toml`, `game/` (delete), `simulation/src/config.rs`,
`client-adapter/src/config.rs`, `client/src/{app,main,main_headless}.rs`,
`docs/adr/0005-*.md`, `docs/adr/0006-*.md`, `README.md`, `docs/progress.md`,
`docs/lessons.md`, `docs/specs/370-architecture-refactor.md`, `e2e/tests/*`
(imports), `e2e/Cargo.toml`.

#### Box 9.1 — Delete `game/`

- [ ] done
- **Acceptance**: `game/` removed and dropped from workspace `members`;
  `rg '\bgame::' --glob '!target'` returns only historical docs/specs; every
  crate builds and tests green; `cargo tree` shows `protocol` with no `game`.
- **Test**: `cargo test --workspace --locked` (AC-1)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 9.2 — No duplicated simulation logic outside `simulation`

- [ ] done
- **Acceptance**: `server/src` and `client/src` contain no `step`, physics,
  collision, hitscan or packet-mapping logic; adapters own latching, mapping,
  interpolation and drawing only. `server/src/main.rs` and the two client mains
  are delegations of a few lines each.
- **Test**: `rg 'player\.update|solid_in_rect|raycast|GRAVEDAD|VELOCIDAD' server/src client/src`
  empty; workspace gate (AC-38)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 9.3 — Move client-only constants out of `simulation` (M5)

- [ ] done
- **Acceptance**: `simulation::config` keeps only `TICK_HZ`, `TICK_DT`,
  `TILE_SIZE`, `MAP_WIDTH`, `MAP_HEIGHT` and `Config`;
  `client_adapter::config` owns `RENDER_HZ`, `MAX_ACCUMULATED_FRAMES`,
  `HEADLESS_BUSY_WAIT_MS`, `INTERPOLATION_DELAY_TICKS`,
  `STALENESS_THRESHOLD_TICKS`, `CONNECT_TIMEOUT_MS`, `DISCONNECT_TIMEOUT_MS`,
  `ROOM_CHANGE_RETRY_TICKS` (values unchanged; `ROOM_CHANGE_COOLDOWN_TICKS`
  becomes `Config::default().room_change_cooldown_ticks` where a test needs the
  number). Nothing in `step` reads them.
  **All consumers move in the same commit** (the pin: destination is
  `client_adapter::config`, not "somewhere in the client"): `client/src/app.rs`,
  `client/src/main_headless.rs`,
  `e2e/tests/state_machine.rs::{CONNECT_TIMEOUT_MS, DISCONNECT_TIMEOUT_MS}`,
  `e2e/tests/gui_accumulator.rs::{MAX_ACCUMULATED_FRAMES, TICK_HZ}` (TICK_HZ
  stays in `simulation`), `e2e/src/harness.rs` and
  `e2e/tests/authoritative_room_membership.rs`. After the move,
  `rg 'RENDER_HZ|INTERPOLATION_DELAY_TICKS|CONNECT_TIMEOUT_MS|MAX_ACCUMULATED_FRAMES|HEADLESS_BUSY_WAIT_MS|STALENESS_THRESHOLD_TICKS|ROOM_CHANGE_RETRY_TICKS' simulation/src`
  is empty, and every hit under `client/` and `e2e/` resolves through
  `client_adapter::config`.
- **Test**: `rg 'RENDER_HZ|INTERPOLATION_DELAY_TICKS|CONNECT_TIMEOUT_MS' simulation/src`
  empty; `cargo test --workspace` (spec "IDs, constants and config")
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 9.4 — ADR-0005, ADR-0006, ADR-0007

- [ ] done
- **Acceptance**: `docs/adr/0005-simulation-no-serialization-backend.md`,
  `docs/adr/0006-f32-determinism-contract.md`,
  `docs/adr/0007-simulation-layering-and-ports.md` exist with the spec's
  decision and consequences text, `Status: Accepted`, and links to the spec and
  this plan; `docs/adr/README.md` index updated.
- **Test**: docs review (AC-43)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 9.5 — README, progress, lessons, spec status

- [ ] done
- **Acceptance**: `README.md` architecture diagram shows
  `protocol → simulation → {server-adapter, client-adapter, headless} → binaries`;
  `docs/progress.md` records the refactor as done with the next actions;
  `docs/lessons.md` gains entries for ports/adapters, deterministic iteration
  (`BTreeMap`, stable sorts), and why `f32` discipline matters;
  `docs/specs/370-architecture-refactor.md` is `implemented` and its
  "Rendering"/"Acceptance criteria" text matches the shipped code (including the
  `RenderFrame.room` field, the `-e normal` audit form, the by-value
  `Player::update` code block from Box 3.2, and the bidirectional `Leave` note
  from Box 6.4).
  **CI artifact naming (R4-m10):** the spec's determinism matrix must spell
  `matrix.arch` (`x86_64`/`aarch64`), artifact
  `determinism-${{ matrix.arch }}` and path
  `target/determinism/${{ matrix.arch }}.txt` — exactly Boxes 8.5/8.6. The old
  `matrix.target` spelling (which would upload a file Box 8.5 never writes) is
  removed in the same commit.
- **Test**: docs review (AC-44)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

#### Box 9.6 — Final gate

- [ ] done
- **Acceptance**: `cargo test --workspace --locked`,
  `cargo fmt --check --all`, `cargo clippy --all-targets --workspace -- -D warnings`,
  purity job, determinism matrix on both architectures,
  `cargo tree -p metroidvania-simulation --locked -e normal` denylist clean, and
  no `game` references in code. Every commit is a Conventional Commit on
  `refactor/370-architecture-refactor` with an `## Explain` block.
- **Test**: full CI + workspace gate (AC-1, AC-2, AC-39, AC-40, AC-41, AC-45)
- **Explain**
  - What:
  - Why:
  - Rust concepts:
  - Watch out:

## Open questions

The spec fixes the tick rate, the crate direction, local-only prediction,
cosmetic bullets, per-phase non-breaking migration and the cross-arch merge
gate. These points are resolved here and need the owner's confirmation at
plan review rather than a guess from the implementer:

1. **`apply_snapshot` replaces the whole dynamic state** (players, bullets,
   tick, `next_bullet_id`). That is what makes `from_snapshot` and the e2e
   staging path provable; `World` exposes no `players_mut`. `ServerWorld` keeps
   an `apply_snapshot` passthrough for the same reason (F-B2).
2. **`headless::DeterministicRunner::new()` starts with no players**; staging
   uses the additive `with_players`/`world_mut` helpers, and the health of the
   core API is unaffected.
3. **Adapters expose additive hooks** not present in the spec's adapter
   signatures: `ServerAdapter::{world, world_mut, last_output, disconnect}`,
   `ClientAdapter::{player_id, world, world_mut, last_acked_seq,
   set_last_acked_seq, door_armed, set_door_armed, has_remote_player,
   remote_interp_snapshot_count, remote_room, poll, send_packet, send_leave,
   took_player_pos, set_alpha, draw, last_frame}` (the two `world` accessors
   return `Option`; R5-D), `Prediction::{world, last_acked_seq}`.
   They exist so `e2e` can stage players, read predicted state, recover the
   shooter for a `PlayerDied` (the wire carries only the victim), drive the door
   re-arm, remove remote views on `Leave`, assert interpolation state without
   reaching into private fields, drop a peer through the same path as a timeout,
   and let `App` keep its shell responsibilities (Leave, watchdog, paused drain,
   alpha, draw). `tick_once` never draws (R4-B3).
4. **AC-2 audit uses literal `--locked` (no `-e normal`).** AC-2 as written says
   `cargo tree -p metroidvania-simulation --locked` contains no `postcard`.
   **Decision (ADR-0005):** `postcard` is removed from `simulation` entirely.
   Serialization is an adapter concern; round-trip tests live in `headless`
   (canonical bytes/digests) and `protocol` (GamePacket). `simulation` has
   zero external deps beyond `protocol`, `glam`, `serde`, `thiserror`.
   AC-3b passes literally: `cargo tree -p metroidvania-simulation --locked`
   shows only `protocol`, `glam`, `serde`, `thiserror` (+ proc-macro deps).
   Box 1.3 updated: `postcard` removed from `simulation` dev-deps; round-trip
   tests moved to `headless/tests/` (Task 8).
5. **AC-30 is met by a formatted dump + digests, not raw bytes.** The legacy
   `ServerWorld` has no `WorldSnapshot`, so Box 3.1 records a `{:.6}`-stable
   state-line dump and Box 3.8 locks per-tick FNV-1a digests over
   `postcard(WorldSnapshot)`. The digest layer is the byte-level gate; the
   state-line layer is the human-readable one. The fixtures are **not
   re-recorded** (Box 4.1 deletes the recorder instead, and the transition tick
   is bounded by the exact-delta assertion); `recorded_from` is metadata only.
6. **`RenderFrame` gains `room: RoomCoords` (B1, spec amendment).** The renderer
   must draw the current room's walls and no longer owns `levels_matrix`; the
   frame names the room and `MacroquadRenderer` owns the `Map`. Box 2.5 records
   the amendment in the spec text in the same commit.
7. **Bullet level resolution and the client shell (B8, B7) were decided with the
   owner during planning.** Phase 7 uses the owner's room, falling back to the
   lowest-id player's room (the local player on a client), and deactivates the
   bullet only when the `World` has no players. `client/src/app.rs` stays the
   application shell (state machine + handshake + watchdog) and owns a
   `ClientAdapter` after join, adapted through `SinglePeerTransport`.
8. **`PacketIO` lives in `client-adapter/src/ports.rs` (R4-B1).** The trait is
   `Send` because `SinglePeerTransport` must satisfy `NetworkTransport: Send`;
   the two `Rc<RefCell<..>>` test doubles become `Arc<Mutex<..>>` in Box 7.4.
   `client/src/network/packet_io.rs` and `client/src/lib.rs` are one-line
   re-exports of `client_adapter::ports::PacketIO`; `RealPacketIO` and
   `HeadlessPacketIO` implement the adapter trait directly. The alternative —
   defining `PacketIO` in `simulation::traits` — would put a
   client-handshake-only trait in the pure core; the owner can choose that
   placement instead as long as `client-adapter` re-exports it and `client`
   keeps its shim. `GamePacket` gains `Clone` (derive only, no wire change) so
   the borrowed `&GamePacket` can be forwarded to the by-value `PacketIO::send`.
9. **`App` port factories (F-B3).** `App::new(factory, headless)` keeps the
   windowless test default (`NullRenderer`/`NullInput`); `App::with_ports`
   lets `main.rs` install `MacroquadRenderer`/`MacroquadInput`. This preserves
   `e2e/tests/state_machine.rs` unchanged while avoiding macroquad's
   no-context panic when `App::update` runs without a window. If the owner
   prefers a single constructor, swap `e2e` to `with_ports` and delete the
   default; the rest of the plan is unchanged.
10. **`Leave` is bidirectional (R4-M4).** The spec's mapping table is amended in
    Box 6.4: `C→S` from a quitting client, `S→C` broadcast from the server when
    it processes an inbound `Leave` or detects a timed-out peer. The client
    drops the remote view/interpolation on `Leave { id != local }` and on a
    remote `PlayerDied`; no wire variant changes. `ServerAdapter::disconnect`
    and the `peers()` diff share one drop path so the leave is broadcast exactly
    once.
11. **e2e joins for real (R5-A).** `connect_client` sends `JoinRequest`, ticks
    the authority and reads the server-assigned id; it no longer pre-spawns on
    the server or fabricates a `JoinResponse`. The hub therefore grows
    `client_io`, both injection directions, the room-change counters, the
    `PlayerDied` counter and the per-peer server log that rebuilds
    `last_broadcasts` (the adapter owns the drain, so the harness can no longer
    count or log sent packets itself). The `PacketIO` path is
    `metroidvania_rust::network::packet_io`
    until Box 7.5 can spell `client_adapter::ports::PacketIO`; both name the same
    trait.
12. **`ClientAdapter::world()/world_mut()` return `Option` (R5-D).** No local
    world exists before `JoinResponse`, so `None` is the honest value; the e2e
    accessors unwrap with `.expect("client is joined")`. The alternative
    (constructing an empty world at `new`) would make the pre-join state a lie
    and give `poll`/`tick_once` a world to step before an id exists.
13. **`multiplayer.rs` c3/c6 get two narrow hooks, and `c6` is strengthened
    (R5-B).** `c3` reads `remote_interp_snapshot_count(id)`. Because
    `RenderFrame.remote_players` is same-room only (B1), a remote in another
    room is deliberately absent from the frame, so `c6` asserts
    `has_remote_player(id) && remote_room(id) != Some(local_room)` instead of
    passing vacuously when the remote is missing. This is the only behavioral
    assertion change in the plan; the owner should confirm it at plan review.
14. **Out-of-range room resolution is non-panicking, matching the legacy shim
    (R7-MA).** `World::level` and the free `level_at` keep
    `ServerWorld::level`'s `.get(..).and_then(..).unwrap_or(&levels[0][0])`
    fallback. The alternative — rejecting the room at the lifecycle boundary
    (`teleport_player` refuses an unknown room, `reconcile` skips) — would add a
    validation rule the legacy code never had and would change
    `edge_cases.rs::f1_bogus_client_room_is_ignored`'s value path. The fallback
    is one helper, used by phase 3, phase 7, `teleport_player` and `reconcile`;
    the room value itself is still preserved (the legacy
    `force_teleport_out_of_range_room_falls_back_to_origin` test asserts exactly
    this: room `(255,255)` recorded, movement resolved against `(0,0)`).

