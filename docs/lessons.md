# Rust lessons

Running journal of Rust concepts encountered while building Rustvania.
**Add an entry whenever a new concept appears or clicks.**

## Template

### <concept> (<date>)

- **Where**: file / feature.
- **What it is**: 2-3 sentences.
- **Gotcha / insight**:

## Concepts already in the codebase (to review)

- **crossbeam channels** — `Sender`/`Receiver` for cross-thread message passing
  (network thread → game loop). Used in both server and client.
- **laminar** — UDP socket with reliable/unreliable + ordered channels
  (`Packet::reliable_ordered` vs `Packet::unreliable`).
- **postcard** — `serde`-based binary serialization (`to_allocvec` / `from_bytes`).
- **Trait** (`Colisionable`) — shared collision shape across player/enemy/bullet.
  (The old `Entity` trait was removed in Phase 2a — its `update`/`draw` halves
  split into `game` physics and a client `Drawable`.)
- **`From<u8>` impls** — converting raw map bytes into typed enums
  (`TileType`, `EntityType`).
- **`HashMap`** keyed by `SocketAddr` (server) and player id (client).
- **`Option<u8>`** for a "not yet assigned" player id.
- **`std::thread::spawn`** for the network polling loop.
- **macroquad prelude** — `Vec2`, `Rect`, `draw_rectangle`, `is_key_down`, etc.

## Phase 1 (2026-11-23)

- **`PartialEq` vs `Eq`** — `GamePacket` derives `PartialEq` but not `Eq`, because
  `f32` implements `PartialEq` (NaN != NaN) but not `Eq`. `assert_eq!` needs
  `PartialEq`; `Eq` requires total equality.
- **`#[cfg(test)] mod tests` vs `tests/` integration tests** — inline `#[cfg(test)]`
  unit tests can reach private items; `tests/` integration tests use only the
  public library API. A binary crate (no `lib.rs`) can only use inline tests.
- **`[dev-dependencies]` + feature flags** — `postcard` (with the `alloc` feature)
  is a dev-dependency of `protocol`, so the normal build stays lean (only `serde`).
- **`pub(crate)` visibility** — lets a sibling module (`world::game`) call a
  function in `world::lib` without exposing it publicly.
- **borrow-before-move** *(historical — example removed with the PvE `Enemy`
  machinery)* — compute a borrow of a value into an owned result BEFORE moving the
  borrowed value into a struct literal, so the borrow ends before the move. (The
  original example was `enemies_from_data(&levels[0][0].data)` into an owned
  `Vec<Enemy>` before moving `levels`; that enemy-spawn call no longer exists.)

## Phase 2a (2026-11-23) — extract the `game` core crate

- **Orphan rule + local `Drawable` trait** — you can't implement a foreign trait
  (`macroquad`'s `draw`) for a foreign type (`game::Player`), but you *can* define
  a trait in your own crate (`client::render::Drawable`) and implement it for a
  foreign type. That's how rendering moved out of the `game` crate while the
  `game` types stayed rendering-free.
- **Input-driven physics (`PlayerInput`)** — instead of `Player::update` reading
  `is_key_down` directly, the client builds a `PlayerInput` struct (held
  `move_left`/`move_right`, edge-triggered `jump`/`shoot`) and passes it in. The
  simulation crate then has no idea where inputs come from — essential for 2b,
  where the *server* will feed it inputs from the network.
- **Injected randomness** *(historical — `Enemy` removed in the PvE-enemy refactor)* — a
  sim function takes the random draw as a parameter rather than calling
  `macroquad::rand` itself, keeping the simulation deterministic and macroquad-free;
  the caller supplies the draw. (The example was `Enemy::update(dt, level, random:
  u32)`, since deleted.)
- **Cross-crate type identity** — `macroquad::Vec2` *is* `glam::Vec2` (macroquad
  re-exports it). So a `game` struct field of type `glam::Vec2` interoperates with
  the client's `vec2(...)` calls with **no conversion** — no `into()`, no
  `Vec2::from`. Worth checking the re-export before writing shims.
- **Workspace crate extraction** — moving pure logic from a binary crate
  (`client`) into a library crate (`game`) makes it unit-testable headlessly and
  shareable with the server. The `Entity` trait's `update`/`draw` split across
  crates is the key structural move.

## Phase 2b (2026-11-24) — server-authoritative movement

- **`Instant`-based fixed-step game loop** (`server/src/main.rs`) — instead of
  blocking on `recv()` and processing one event at a time, the server drains
  `try_recv()` (non-blocking) and runs simulation ticks at a fixed interval via
  `Instant::now() >= next_tick`. Each tick advances `next_tick += tick_interval`,
  and a catch-up loop handles overruns. This decouples network I/O cadence from
  simulation cadence — the server ticks at exactly `TICK_HZ` regardless of how
  many packets arrive between ticks.
  - **Gotcha**: `Instant::duration_since` panics if `now < next_tick` (time
    monotonicity), so use `next_tick.checked_duration_since(Instant::now())`
    instead when computing the idle sleep.

- **`Duration::from_secs_f64`** (`server/src/main.rs`) — converts a fractional
  second (`1.0 / TICK_HZ as f64`) into a `Duration`. The `_f64` variant accepts
  sub-millisecond precision; `from_secs_f32` exists too. Use this to derive tick
  intervals from a const Hz value without hardcoding milliseconds.

- **`HashMap::entry().or_default()`** (`server/src/world.rs`) — a lazy-init
  pattern: `map.entry(key).or_default()` returns a `&mut V` to either the
  existing value or a freshly-inserted `Default::default()`. More concise than
  `if !map.contains_key(&k) { map.insert(k, Default::default()); } map.get_mut(&k)`.
  Used in `ServerWorld::apply_input` to initialize per-player accumulators on
  first sight.
  - **Gotcha**: `or_default()` requires `V: Default`. `PlayerInput` derives
    `Default` (all fields `false`), so it works — but if `V` doesn't implement
    `Default`, use `or_insert_with(|| ...)` instead.

- **`.get().and_then()` for safe nested `Vec` lookup with fallback**
  (`server/src/world.rs`) — `levels.get(y).and_then(|row| row.get(x))` returns
  `Option<&Level>`, safely handling out-of-bounds indices for BOTH dimensions in
  one chain. Combined with `.unwrap_or(&levels[0][0])`, it provides a graceful
  fallback for client-trusted coordinates that might be bogus (e.g. `(255,255)`).
  - **Gotcha**: the chained `Option` only short-circuits on `None` from `.get()`.
    If `row.get(x)` returns `Some`, the `and_then` closure fires. This pattern beats
    nested `if y < levels.len() && x < levels[y].len()` bounds checks.

- **Match-arm flow inversion** (`client/src/network/world.rs`) — the old
  `handle_packet` tested `if Some(id) != world.id` (remote player branch first,
  own player branch absent/silent). The new code tests `if Some(id) == world.id`
  (own player branch first: apply authoritative pos/dir from server), with the
  else branch handling remote `Nemesis` mirroring unchanged. A small but critical
  inversion: the own player now *receives* its state from the network instead of
  *sending* it.
  - **Insight**: this is the code-level manifestation of the architectural shift
    from "client broadcasts position" to "server broadcasts position, client
    applies it."

- **`Vec<T>` field relocation between structs** (`client/src/world/game.rs`) —
  moving `bullets: Vec<Bullet>` from `Player` into `World` is a mechanical
  refactor: every `self.player.bullets.push(...)`/`.retain(...)`/`.iter()` becomes
  `self.bullets.push(...)`/etc. The field's ownership moves up one level in the
  struct hierarchy because the code that populates and drains it (bullet
  spawn/update/collide) moved from `Player::update` into `World::update`.
  - **Gotcha**: any other code that referenced `player.bullets` must be updated
    too — in this case `load_current_level` (which cleared on death/room change)
    and `draw` (which rendered). A `grep` for the old path catches leftovers.

- **`|=` boolean OR-assignment for edge accumulation**
  (`server/src/world.rs`) — `pending.jump |= input.jump` accumulates edge flags
  across multiple input packets between ticks. If the client sends `jump: true`
  twice, the accumulator stays `true` (OR is idempotent). This is the complement
  of the held-flag pattern (`pending.move_left = input.move_left`, which
  overwrites). Together they implement "latest held wins, edges latch."
  - **Insight**: `|=` on a `bool` is just a logical OR — `a |= b` is `a = a || b`.
    Rust's `|=` is defined for `bool` via `std::ops::BitOrAssign`.

- **`#[derive(Default)]` on `PlayerInput`** — the `Default` derive generates
  `PlayerInput { move_left: false, move_right: false, jump: false, shoot: false }`,
  which is exactly the "no input" state. Used in test fixtures
  (`PlayerInput { move_right: true, ..Default::default() }`) and when inserting
  a fresh accumulator entry via `or_default()`.

## Phase 2c (2026-11-24) — client prediction + reconciliation

- **`u16::wrapping_sub` for sequence-number comparison** (`game/src/lib.rs`) —
  network sequence numbers wrap around (u16 goes 65535 → 0). Simple `a > b`
  breaks at the boundary. `u16::wrapping_sub(a, b)` computes the difference
  in modular arithmetic, and comparing that difference against a threshold
  (32767 = u16::MAX/2) determines which value is "newer" without runtime
  overflow. This is the standard technique for TCP-like sequence comparison.
  - **Gotcha**: the threshold must be ≤ u16::MAX/2, or two values half the
    space apart become ambiguous. 32767 is safe; any value ≤ 32767 works.

- **`impl Iterator` with closure capture** (`client/src/network/prediction.rs`) —
  `InputRingBuffer::replay_order()` returns `impl Iterator<Item = &InputEntry>`
  instead of a concrete type. This hides the internal `filter_map` + `move`
  closure from the public API. Callers get a standard `.collect()`/`.for_each()`
  interface without knowing the ring buffer's internal layout.
  - **Gotcha**: the `move` keyword on the closure captures `self.head` and
    `self.len` by value (they're `Copy: usize`), so the closure outlives the
    borrow. Without `move`, the closure would borrow `self` and the return
    type would need a lifetime tied to `&self`.

- **`std::array::from_fn(|_| None)` for fixed-size array init**
  (`client/src/network/prediction.rs`) — Rust doesn't have a `Default` impl
  for `[Option<T>; 64]` (arrays only derive traits up to 32 elements).
  `from_fn` calls a closure once per index to populate the array, bypassing
  the 32-element trait limitation.
  - **Insight**: `[None; 64]` *does* work because `Option<T>` is `Copy`
    when `T: Copy`. But for non-`Copy` types like `Option<InputEntry>`
    (which contains `u16` + `bool` — `Copy` in this case, but the pattern
    generalizes), `from_fn` is the escape hatch.

- **`Instant::checked_duration_since` + `is_some_and` for safe elapsed-time math**
  (`client/src/network/interpolation.rs`) — `checked_duration_since` returns
  `Option<Duration>` (handles the case where `now < timestamp`, unlike
  `duration_since` which panics). Chained with `is_some_and(|d| d.as_millis() > 200)`,
  it expresses "is this timestamp more than 200ms old?" in a single expression
  without unwrap/expect. This replaces the older `.map_or(false, |d| ...)` pattern —
  `is_some_and` is more readable and was stabilized in Rust 1.70.
  - **Gotcha**: `checked_duration_since` is the safe cousin of `duration_since`.
    In game timers, `now < timestamp` can happen (clock adjustments, first frame),
    so always prefer the checked variant.

- **`f32::clamp(0.0, 1.0)` for lerp factor bounding**
  (`client/src/network/interpolation.rs`) — the lerp factor `t = elapsed / interval`
  can exceed 1.0 when the client is behind (elapsed > interval). `clamp(0.0, 1.0)`
  prevents extrapolation (the player would "run ahead" of the latest snapshot).
  Clamping to 1.0 means the interpolated position snaps to the newest snapshot
  when the interval has fully elapsed — exactly the desired behavior for
  game state interpolation.
  - **Insight**: `clamp` is a method on `f32` (and all float types), stabilized
    in Rust 1.50. It's `(value).clamp(min, max)` — not a free function.

- **`#[allow(clippy::too_many_arguments)]` for targeted lint suppression**
  (`client/src/network/prediction.rs`) — `reconcile` takes 8 parameters
  (player, buffer, last_acked_seq, server_x, server_y, server_dir,
  server_last_seq, level). The clippy default is 7. Rather than refactoring
  into a struct (which would add ceremony for a single call site), the function
  suppresses the lint with `#[allow(clippy::too_many_arguments)]`. This is a
  deliberate trade-off: the flat parameter list is easier to read at the call
  site in `handle_packet` than constructing a `ReconcileParams` struct.
  - **Insight**: `#[allow]` silences the lint unconditionally. `#[expect]`
    (newer) warns if the lint *doesn't* fire, acting as a self-cleaning
    annotation. Use `#[allow]` when you're sure the lint will persist.

- **`#[expect(dead_code)]` vs `#[allow(dead_code)]` — semantic difference**
  (`client/src/network/prediction.rs`) — `#[expect(dead_code)]` on
  `InputEntry::from_game_input` fires a warning if the function becomes
  *used* (the expectation is unfulfilled), prompting removal of the attribute.
  `#[allow(dead_code)]` on `is_empty`/`len` stays silent regardless. The
  difference matters: `from_game_input` is genuinely unused in production
  (only tests), while `is_empty`/`len` are used by tests in the same target
  but not in the binary target — the lint fires in one target but not the
  other, making `#[expect]` unreliable (it would warn in the binary build).
  - **Gotcha**: `#[expect]` is per-target. If a function is used in `#[test]`
    but not in production, `#[expect(dead_code)]` will warn in the test build.
    Use `#[allow]` when the usage depends on the compilation target.

- **Split-data interpolation pattern** (`client/src/network/interpolation.rs`
  + `game/src/entities/nemesis.rs`) — `Nemesis` (in `game`) holds the raw
  position snapshots; `RemoteInterp` (in `client`) holds the arrival timestamps.
  Keeping timestamps out of `game` prevents the simulation crate from depending
  on `std::time`, and the split means `game` stays headless/pure. The two
  structures synchronize through the `push` call which writes to both.
  - **Gotcha**: the synchronization is implicit — `RemoteInterp::push` relies
    on `Nemesis::push_interp_snapshot`'s shift-on-third-push behavior. If
    `push_interp_snapshot` changed its eviction order, the timestamp ring
    would silently desync from the position ring.

## Phase 2d (2026-11-24) — e2e testing infrastructure

### Trait objects (`Box<dyn Trait>`) for swappable transport (2026-11-24)

- **Where**: `client/src/network/packet_io.rs`, `client/src/world/game.rs`, `e2e/src/transport.rs`.
- **What it is**: `Box<dyn PacketIO>` stores a heap-allocated value whose concrete
  type is erased behind a trait. At runtime, method calls go through a vtable
  (dynamic dispatch). The real binary wraps a `RealPacketIO` (laminar); the
  e2e crate wraps a `LoopbackTransport` (mpsc channels). The `Box` is needed
  because `dyn Trait` is unsized — it can't live on the stack.
- **Gotcha / insight**: You don't need the trait in scope (`use PacketIO`) to
  call trait methods on a `Box<dyn Trait>` — Rust resolves them through the
  vtable automatically. This is different from generic dispatch where the
  trait bounds must be in scope.

### Cargo lib/bin split in a single crate (2026-11-24)

- **Where**: `client/Cargo.toml`, `client/src/lib.rs`, `client/src/main.rs`.
- **What it is**: By adding `[lib]` with a `path` to `src/lib.rs`, the same
  `Cargo.toml` produces TWO targets — a library (`metroidvania_rust.rlib`) and
  a binary (`metroidvania-rust`). `main.rs` uses `use metroidvania_rust::...`
  (the lib name is the Cargo lib target name, not the package name with hyphens).
  Bin-only modules (`hud`) stay as `mod hud;` in `main.rs`; shared modules
  (`network`, `world`, `camera`, `render`) go in `lib.rs`.
- **Gotcha / insight**: The lib target name replaces hyphens with underscores.
  So `metroidvania-rust` (package) becomes `metroidvania_rust` (lib). The
  `[lib] name` field controls this; without it, Cargo derives the lib name from
  the package name by replacing `-` with `_`.

### `std::sync::mpsc` channels for in-process messaging (2026-11-24)

- **Where**: `e2e/src/transport.rs`, `e2e/src/harness.rs`.
- **What it is**: `mpsc::channel()` creates a `(Sender<T>, Receiver<T>)` pair.
  The sender can be cloned and shared; the receiver is single-consumer.
  `rx.try_recv()` returns `Ok(value)` if data is available, `Err(Empty)` if not,
  and `Err(Disconnected)` if all senders have been dropped. This is the
  building block for the `LoopbackTransport` — a crossed pair of channels
  (`(tx_a → rx_b, tx_b → rx_a)`) that simulates a network with zero latency.
- **Gotcha / insight**: `mpsc::Sender` implements `Clone`, so you can have
  multiple producers feeding a single consumer. `Receiver` is NOT `Clone` —
  it's move-only, enforcing the single-consumer guarantee.

### In-memory integration test harness pattern (2026-11-24)

- **Where**: `e2e/src/harness.rs`.
- **What it is**: The `TestHarness` replaces UDP with mpsc channels: each
  connected `TestClient` has a `LoopbackTransport` (PacketIO over channels),
  and the harness simulates the full tick loop — client sends PlayerInput →
  server processes → server broadcasts PlayerPos/Action → client receives →
  client runs prediction. All in-process, deterministic, with no timing races.
  The `tick()` method is a 8-step simulation that mirrors the real server's
  `main()` loop exactly.
- **Gotcha / insight**: The borrow checker requires careful scope management
  when both client physics (needs `&Level`) and room transitions (needs
  `&mut World`) run in the same tick. Solution: scope-block the level borrow
  so it drops before `check_level_transitions(&mut client.world)`.

### `#[derive(Default)]` and clippy's `new_without_default` (2026-11-24)

- **Where**: Multiple structs (`GameCamera`, `RemoteInterp`, `InputRingBuffer`,
  `ServerWorld`, `VirtualClock`, `TestHarness`).
- **What it is**: Clippy's `new_without_default` lint fires when a type has a
  `pub fn new() -> Self` but no `impl Default`. The fix is either `#[derive(Default)]`
  (when all fields have Default impls) or a manual `impl Default for T { fn default()
  -> Self { Self::new() } }`. Adding `Default` makes the type usable in
  `HashMap::entry().or_default()`, `Option::unwrap_or_default()`, and other
  standard library APIs.
- **Gotcha / insight**: Derive `Default` only works when every field type implements
  `Default`. `VirtualClock` can't derive it because `Instant` doesn't implement
  `Default` (it depends on the system clock), so a manual impl calling `Self::new()`
  is the fix.

### `Option::and_then()` chaining for safe indexing (2026-11-24)

- **Where**: `client/src/network/world.rs` (handle_packet), `client/src/world/lib.rs`
  (check_level_transitions), `e2e/src/harness.rs` (tick step 7).
- **What it is**: `Vec::get(idx)` returns `Option<&T>`, avoiding panics on
  out-of-range access. `Option::and_then(|x| ...)` chains lookups so you can
  do `levels_matrix.get(cy).and_then(|row| row.get(cx))` to get
  `Option<&Level>` from a 2D `Vec<Vec<Level>>` without nested indices that
  could panic.
- **Gotcha / insight**: Direct `vec[row][col]` indexing panics at runtime with
  "index out of bounds". The `.get().and_then()` pattern returns `None` for any
  missing dimension, and `let Some(x) = opt else { return; }` provides a clean
  early-return for the fail-fast case.

### `colision` vs `solid_in_rect` — OOB asymmetry (2026-11-24)

- **Where**: `game/src/level.rs` (`colision` / `solid_in_rect`), used in
  reconciliation guard at `client/src/network/world.rs`.
- **What it is**: `colision` samples 6 points of a rect against `solid_point`,
  which returns `true` for any coordinate outside the grid — treating OOB as
  solid. `solid_in_rect` checks tile mappings with bounds guards and treats OOB
  as non-solid. This asymmetry means `colision` at a room boundary (where part
  of the player rect extends beyond the level) falsely reports a wall hit,
  blocking reconciliation. The fix in the `not_in_wall` guard uses
  `solid_in_rect` instead of `colision` so edge positions are reconciliable.
- **Gotcha / insight**: When two functions on the same type have opposite OOB
  semantics, always check which one the calling code expects. The original
  guard used `colision` and silently skipped reconciliation for all room-edge
  positions, making room-transition tests impossible until this was fixed.

### Cumulative vs per-tick collection in test harness (2026-11-24)

- **Where**: `e2e/src/harness.rs` (`last_shots`, `last_actions`).
- **What it is**: Originally `last_shots` was reassigned each tick (`self.last_shots
  = self.server.update(...)`), so assertions after a `tick_n(5)` only saw the
  last tick's results. The fix: store the per-tick return value in a local,
  then `.push()` into `last_shots` and `last_actions` so they accumulate across
  ticks.
- **Gotcha / insight**: Integration tests that call `tick_n()` and then inspect
  harness fields need those fields to be cumulative unless explicitly cleared.
  Per-tick snapshots (re-assign) are only useful for single-tick assertions.

### Assertion tolerance for deterministic-but-tick-aligned values (2026-11-24)

- **Where**: `e2e/tests/movement.rs` (A7), `e2e/tests/reconciliation.rs` (E6).
- **What it is**: When the test harness uses `reconcile → predict` order but
  production uses `predict → reconcile`, the client's predicted position leads
  the server by exactly one tick of movement (~6.67 px at VELOCIDAD/60).
  Assertions must account for this constant offset rather than expecting exact
  equality.
- **Gotcha / insight**: Frame-alignment differences between test and production
  are a systemic source of "flaky" assertions. The fix is to compute the
  expected offset analytically (1 frame × VELOCIDAD × dt) and set the
  tolerance just above it, rather than using a magic number.

## Phase 2f (2026-11-25) — Netcode Synchronization & Frame Alignment

### NTP-style clock synchronization with wall-clock time (2026-11-25)

- **Where**: `server/src/world.rs` (`wall_time_ms`), `client/src/network/world.rs` (`handle_packet`).
- **What it is**: Server broadcasts `server_tick` (monotonic tick counter) and `server_time_ms` (wall-clock `SystemTime::now()`) in every `PlayerPos`. Client computes `clock_offset_ms = server_time_ms - local_time_ms` and `server_tick_offset = server_tick - client_tick`. This enables the client to estimate the current server tick (`client_tick + server_tick_offset`) for interpolation targeting.
- **Gotcha / insight**: Must use `SystemTime` (wall-clock) on BOTH sides, not `Instant` (monotonic). `Instant` subtraction is meaningless across processes/machines. `SystemTime` allows meaningful `server_time_ms - local_time_ms` arithmetic. Server must run NTP for accuracy; no smoothing/filtering in this phase.

### Tick-based interpolation domain (avoid mixing time domains) (2026-11-25)

- **Where**: `client/src/network/interpolation.rs` (`interpolate_at_tick`), `client/src/world/game.rs` (`draw`).
- **What it is**: Instead of interpolating based on wall-clock `now` (which mixes `Instant` and `SystemTime` domains), the client computes a `target_tick = server_tick_estimate - INTERPOLATION_DELAY_TICKS` and converts it to an expected arrival `Instant` using the most recent packet's `(server_tick, arrival_time)` as anchor. Finds two snapshots bracketing that arrival time and lerps.
- **Gotcha / insight**: Never mix `SystemTime` (wall-clock) and `Instant` (monotonic) in arithmetic. They have different epochs and semantics. Tick-based interpolation keeps everything in the monotonic `Instant` domain for interpolation, using server ticks only as a conversion factor (`target_tick - last_known_server_tick`) × tick_duration.

### Ring buffer eviction for N=5 jitter buffer (2026-11-25)

- **Where**: `game/src/entities/nemesis.rs` (`push_interp_snapshot`), `client/src/network/interpolation.rs` (`RemoteInterp::push`).
- **What it is**: Both structures use a 5-entry ring buffer. On the 6th push, shift entries `[1]→[0]`, `[2]→[1]`, `[3]→[2]`, `[4]→[3]`, new at `[4]`. `interp_len` tracks valid count (0..5). `RemoteInterp::timestamps` mirrors the exact same eviction to stay in sync with `Nemesis::interp_snapshots`.
- **Gotcha / insight**: The two structures' eviction logic MUST stay perfectly in sync. If `push_interp_snapshot` changes its shift order, `RemoteInterp::push` must be updated identically. This implicit coupling is a maintenance risk; consider a shared buffer struct in future.

### `INTERPOLATION_DELAY_TICKS` vs `INTERPOLATION_DELAY_MS` (2026-11-25)

- **Where**: `game/src/config.rs`, `client/src/network/interpolation.rs`, `client/src/world/game.rs`.
- **What it is**: Replaced `INTERPOLATION_DELAY_MS` (milliseconds) with `INTERPOLATION_DELAY_TICKS` (server ticks). At 60Hz, 5 ticks = 83ms. The delay is now expressed in the server's tick domain, matching the interpolation target calculation (`target_tick = server_tick_estimate - INTERPOLATION_DELAY_TICKS`).
- **Gotcha / insight**: Constants should live in the domain where they're used. Milliseconds belong to wall-clock; ticks belong to the simulation timeline. Using ticks avoids conversion errors and makes the headroom calculation explicit (N=5 snapshots = 4 intervals = 67ms span, 5 tick delay = 83ms, ~17ms headroom).

### `STALENESS_THRESHOLD_TICKS` for force-reconcile heuristic (2026-11-25)

- **Where**: `game/src/config.rs`, `client/src/network/world.rs` (`update_network`).
- **What it is**: If `estimated_server_tick - last_acked_server_tick > STALENESS_THRESHOLD_TICKS` (5), the client detects that server updates have stalled and could trigger force-reconciliation (input re-send, position query). Currently logs the condition; full force-reconcile needs a server position to reconcile against.
- **Gotcha / insight**: Staleness detection supplements (not replaces) `last_seq` based reconciliation. `last_seq` is input-sequence precise; `server_tick` adds wall-clock context. The threshold must account for normal jitter (5 ticks = 83ms at 60Hz).

### Packet logging with JSONL and `RUSTVANIA_PACKET_LOG` (2026-11-25)

- **Where**: `client/src/network/logging.rs`, `server/src/main.rs`, `client/src/main.rs`.
- **What it is**: `log_packet(dir, packet)` emits one JSON object per line to stdout when `RUSTVANIA_PACKET_LOG=1` is set. Includes `ts_ms`, `dir` (sent/recv), `type`, `id`, `seq`, `server_tick`, `server_time_ms`, and `key_fields` (abbreviated summary per variant). Zero cost when disabled (early return on env var check).
- **Gotcha / insight**: JSONL streams are parseable with `jq`, work in CI logs, and don't require external dependencies. The env var gating is essential — PlayerPos at 60Hz per player generates massive output. Server logging is inlined in `main.rs` to avoid a new crate dependency; client uses the shared `logging` module.

### Single binary with `--headless` flag (2026-11-25)

- **Where**: `client/src/main.rs` (`run_headless`, `HeadlessPacketIO`).
- **What it is**: The same `main.rs` entry point checks `std::env::args().any(|a| a == "--headless")`. If true, runs `run_headless()` with a fixed tick loop (`game_world.update(tick_dt)` + `std::thread::sleep`), no macroquad window init, no `draw()` or `next_frame().await`. Supports `--duration=N` (seconds) and `--server=ADDR` flags.
- **Gotcha / insight**: `#[macroquad::main]` still creates the async runtime, but we return early before any window calls. Single binary avoids code duplication between GUI and headless modes. For pure in-memory CI testing, the e2e harness uses `LoopbackTransport` (not this headless mode).

### Clock sync reset triggers (Join, Hit, Room Transition, F11) (2026-11-25)

- **Where**: `client/src/network/world.rs` (JoinResponse, `PlayerDied`), `client/src/world/lib.rs` (`load_current_level` / `respawn_local`), `client/src/world/game.rs` (`update` F11 — removed in Phase 2h).
- **What it is**: Clock sync fields (`client_tick`, `server_tick_offset`, `clock_offset_ms`, `last_server_tick`, `last_server_time_ms`, `last_acked_server_tick`) are zeroed on: (1) `JoinResponse` (new session), (2) `PlayerDied` for own player (death/respawn teleport — server-authoritative since spec 2), (3) `load_current_level` (room transition teleport), (4) `KeyCode::F11` (manual debug reset — removed in Phase 2h when `main.rs` was rewritten as a thin loop; the remaining triggers are JoinResponse, PlayerDied, and room transition).
- **Gotcha / insight**: These are exactly the discontinuities where the server's time reference or player position teleports. Forgetting any one causes stale offsets that corrupt interpolation. Since spec 2, death is server-authoritative only — the client respawns on receiving `PlayerDied` for its own id via `respawn_local`; there is no client-initiated death path to keep in sync.

### Phase 2f: Netcode Synchronization & Frame Alignment (2026-11-25)

#### SystemTime vs Instant — never mix wall-clock and monotonic
- **Where**: `server/src/world.rs` (`wall_time_ms`), `client/src/network/world.rs` (`handle_packet` clock sync), `client/src/network/interpolation.rs` (`interpolate_at_tick`).
- **What it is**: `SystemTime` is wall-clock (can jump via NTP/leap seconds), `Instant` is monotonic (never goes backward, only measures duration since arbitrary epoch). Clock sync uses `SystemTime` on both sides (NTP-style offset). Interpolation uses `Instant` for arrival timestamps and converts target ticks to expected arrival using `last_known_arrival` as anchor.
- **Gotcha / insight**: The original prototype sent server `Instant`-based uptime as `server_time_ms` but client used `SystemTime::now()` — subtracting them is meaningless (different epochs). Fix: server must send `SystemTime` wall-clock. Also, `interpolate_at_tick` converts server ticks to monotonic `Instant` using the anchor (`last_known_arrival`), never mixing domains.

#### Ring buffer eviction — keep latest N, shift on (N+1)th push
- **Where**: `game/src/entities/nemesis.rs` (`push_interp_snapshot`), `client/src/network/interpolation.rs` (`RemoteInterp::push`).
- **What it is**: 5-entry ring buffer. On 6th push: shift `[1]→[0]`, `[2]→[1]`, `[3]→[2]`, `[4]→[3]`, new at `[4]`. `RemoteInterp.timestamps` mirrors this exactly. Both use `interp_len` to track valid count (0..5).
- **Gotcha / insight**: Eviction order must be identical in both structures. If `Nemesis` shifts 4 entries but `RemoteInterp` shifts 3, timestamps desync and interpolation produces garbage. Test `interpolate_evicts_old_snapshots` verifies this.

#### Tick-based interpolation — convert server ticks to Instant using anchor
- **Where**: `client/src/network/interpolation.rs` (`interpolate_at_tick`).
- **What it is**: Target render tick = `server_tick_estimate - INTERPOLATION_DELAY_TICKS`. Convert to expected arrival: `target_arrival = last_known_arrival + (target_tick - last_known_server_tick) * TICK_MS`. Find two snapshots whose arrival times bracket `target_arrival`, lerp position, snap direction to newer.
- **Gotcha / insight**: This avoids `SystemTime` entirely for interpolation. The server tick is the authoritative timeline; client renders at a fixed delay behind it. Stale guard uses `target_arrival` vs newest timestamp (not wall-clock `now`).

#### Feature-gated binaries — headless without macroquad window
- **Where**: `client/Cargo.toml` (`[[bin]]` with `required-features`), `client/src/main.rs` (GUI), `client/src/main_headless.rs` (headless).
- **What it is**: Two binaries: `metroidvania-rust` (requires `gui` feature, uses `#[macroquad::main]`), `rustvania-headless` (requires `headless` feature, plain `fn main()`). CI runs `cargo run --bin rustvania-headless --features headless`.
- **Gotcha / insight**: `#[macroquad::main]` creates the window BEFORE calling your async function — you cannot check a flag and skip window creation. Separate binaries with feature gates are the clean solution.

#### Staleness threshold constant — STALENESS_THRESHOLD_TICKS in game::config
- **Where**: `game/src/config.rs` (`STALENESS_THRESHOLD_TICKS = 5`), `client/src/network/world.rs` (staleness check).
- **What it is**: If `server_tick_estimate - last_acked_server_tick > STALENESS_THRESHOLD_TICKS`, network may be stalled. Force reconciliation or log warning.
- **Gotcha / insight**: `server_tick_estimate` is `client_tick + server_tick_offset` (both can be negative early on). Use `saturating_sub` and check `> 0` before comparing to threshold.

## Phase 2g (2026-11-25) — Fixed Timestep & Accumulator Pattern

### Accumulator pattern (fixed timestep) — `get_time()` vs `get_frame_time()` (2026-11-25)

- **Where**: `client/src/main.rs` (GUI loop).
- **What it is**: Each render frame, accumulate the real elapsed `frame_dt = get_time() - last_time`, clamp it to `MAX_ACCUMULATED_FRAMES * tick_dt` (spiral-of-death protection), then run 0..=5 fixed `update(TICK_DT)` steps and render with `alpha = accumulator / tick_dt`. Simulation runs at a fixed 60Hz regardless of render rate; only the *render* is interpolated.
- **Gotcha / insight**: `get_time()` returns `f64` (seconds since start), while the old `get_frame_time()` returns `f32` (the last frame's delta). Mixing them in the same `accumulator += frame_dt` expression is a type error — keep the accumulator in `f64` and cast to `f32` only at the `update(tick_dt as f32)` / `draw(alpha as f32)` boundary. The clamp is a *safety* bound (prevents runaway catch-up), not a render-floor guarantee.

### `std::hint::spin_loop()` — hybrid sleep + busy-wait (2026-11-25)

- **Where**: `client/src/main.rs` (`run_headless`).
- **What it is**: To hit true 60Hz without drift, the loop advances `next_tick += tick_interval` (a monotonic `Instant`), sleeps for `remaining - HEADLESS_BUSY_WAIT_MS` (most of the interval), then busy-waits the last ~1ms with `while Instant::now() < next_tick { std::hint::spin_loop() }`. `spin_loop` is a hint to the CPU (like `PAUSE`) that keeps the thread alive without a full context switch, giving sub-millisecond precision.
- **Gotcha / insight**: `std::thread::sleep` has ~1ms precision on Linux and ~15ms on Windows, so a plain `sleep(16)` drifts (~62.5Hz). Sleeping for the bulk and busy-waiting only the final ~1ms costs ~6% CPU at 60Hz — the owner-approved tradeoff. Advance `next_tick += interval` (not `next_tick = now + interval`) to avoid accumulating drift.

### `glam::Vec2::lerp` for render interpolation (2026-11-25)

- **Where**: `client/src/world/game.rs` (`interpolated_player_pos`).
- **What it is**: `self.prev_player_pos.lerp(self.player.pos, a)` returns `prev + (curr - prev) * a`, the standard linear interpolation. Combined with `alpha.clamp(0.0, 1.0)` it interpolates the local player between the previous and current sim-tick positions for smooth motion.
- **Gotcha / insight**: `Vec2` is `Copy`, so `player.pos` can be copied into a local before `player` is moved into the struct literal. For the *direction* (`interpolated_player_dir`), simple linear lerp misbehaves across the -π/π boundary; it's accepted here because per-tick angle changes are small (documented in the plan's Box 4 Watch out).

### Decoupling input sampling from simulation (dependency injection for testability) (2026-11-25)

- **Where**: `client/src/world/game.rs` (`World::update`), `client/src/main.rs` (GUI loop).
- **What it is**: `World::update` stopped calling `is_key_pressed`/`is_key_down` and instead reads injected `move_left`/`move_right`/`pressed_jump`/`pressed_shoot` fields. The GUI loop samples the keyboard once per render frame and writes those fields before calling `update`. The simulation crate therefore has no macroquad *input* dependency and can run headlessly under `#[cfg(test)]` and in the e2e harness.
- **Gotcha / insight**: macroquad *input* functions (`is_key_pressed`, `is_key_down`) panic when no window exists, but `macroquad::rand::gen_range` is context-free (it's a thread-local PRNG, `quad_rand`). So only the input calls had to move out — the enemy RNG call could stay. This is the same idea as Phase 2a's `PlayerInput`, taken one step further: even *sampling* the input is now outside the simulation.

### Decoupling the camera from screen dimensions (a second macroquad dependency) (2026-11-25)

- **Where**: `client/src/camera.rs` (`GameCamera`), `client/src/world/game.rs` (`World::update`), `client/src/main.rs`.
- **What it is**: `GameCamera::update` originally called `screen_width()`/`screen_height()`, which — like the input functions — panic outside a macroquad window (`get_context` → `assert!(THREAD_ID.is_some())`). This was a *second* macroquad-context dependency that Box 2a's input-decoupling description did not call out, and it broke every unit/e2e test that ran `World::update` headlessly. The fix: `GameCamera` stores injected `view_width`/`view_height` fields (default 1280×720), updated each frame in the GUI loop via `set_viewport(screen_width(), screen_height())`.
- **Gotcha / insight**: `screen_width`/`screen_height` are *context* queries, not *input* — grepping for `is_key_pressed`/`is_key_down` missed them. When decoupling a simulation from a windowing library, audit for **all** context-requiring calls (`screen_width`, `get_time`, `get_frame_time`, `get_mouse_position`, …), not just input.

### Edition 2024 / toolchain gotchas surfaced by the RED tests (2026-11-25)

- **Where**: `e2e/tests/packet_log_rate.rs`.
- **What it is**: Two changes tripped up tests that were written but never executed (the tester's shell was denied): (1) `std::env::set_var`/`remove_var` are `unsafe` in edition 2024 (concurrent reads of the same var while another thread calls `set_var` are UB); (2) `clippy::collapsible_if` fires on a nested `if { if let Some(..) { .. } }`, which collapses into a *let-chain*: `if cond && let Some(x) = expr { .. }`.
- **Gotcha / insight**: these have *different* gates — `unsafe set_var` is edition-2024-gated, while let-chains (`&& let`) were stabilized in **Rust 1.88** (a compiler-version event, not an edition). The best fix for a per-subprocess env var is `Command::env(...)` on the child (scopes the var, no `unsafe`), not a process-wide `set_var` — the latter leaks the flag into *every* spawned child. A RED test that was never compiled/run can hide all of this — the subagent shell-denial meant the orchestrator had to be the first to actually execute them.

### Shared helper in the core crate — one impl for binary + integration test (2026-11-25)

- **Where**: `game/src/fixed_timestep.rs` (new), `client/src/main.rs`, `e2e/tests/gui_accumulator.rs`.
- **What it is**: QA m2 asked to kill a copy-paste of the accumulator loop. The fix is to put the stateful `accumulate → clamp → step → alpha` logic in a small `pub struct FixedTimestep` in the `game` crate (already the pure-logic core shared by server, client, and e2e), re-export it from `game/src/lib.rs`, and have **both** the production GUI loop and the e2e integration test call `advance(frame_dt)` / `alpha()` instead of re-implementing the loop.
- **Gotcha / insight**: This only works because the crate is a *library* (`game` has `src/lib.rs`), so `pub` items are reachable from the binary (`client`) and the integration-test crate (`e2e`) alike. If the helper had been a `#[cfg(test)]` unit, the e2e crate (a separate compilation) could not see it. `advance` returns a *step count* rather than calling `World::update` itself — keeping the helper free of any game-world dependency is what lets it stay in the pure `game` crate.

### Decoupling two invariants to make a dead guard testable (2026-11-25)

- **Where**: `game/src/fixed_timestep.rs` (`new` vs `with_max_accumulator`), the `advance_max_frames_guard_caps_steps` test.
- **What it is**: The spiral-of-death guard `while accumulator >= tick_dt && steps < max_frames` was dead in production because `new` ties `max_accumulator = max_frames * tick_dt`, so the clamp already bounds the accumulator to `max_frames` ticks and the guard can never be the binding constraint. To test the guard *at all*, you must break the coupling: a second constructor (`with_max_accumulator`) lets a test set `max_accumulator` much larger than `max_frames * tick_dt`, so a 1s frame against a 10s cap would drain ~60 ticks without the guard — and `assert_eq!(advance(1.0), 2)` only passes because the guard caps it.
- **Gotcha / insight**: A guard that is *redundant* under the normal constructor is invisible to tests that only use `new`. The general pattern: when a defensive branch is provably unreachable through the public happy path, add a narrow, clearly-documented seam (an alternate constructor or a `#[cfg(test)]` field setter) that re-creates the edge case, then assert the branch. Otherwise the guard rots silently — exactly QA m2's complaint.

## Phase 2h (2026-11-25) — Game State Machine

### Flat total state machine as a pure enum transition function (2026-11-25)

- **Where**: `game/src/state_machine.rs` (`AppState`, `AppEvent`, `transition`).
- **What it is**: The whole client lifecycle is a flat `enum AppState` (6 variants) driven by an `enum AppEvent` (11 variants) through one `transition(state, event) -> AppState` function. A single `match (state, event)` lists the 16 valid edges and a wildcard `_ => state` turns every other pair into a no-op, so the 6×11 = 66 grid is *total* — no `Option`, no sentinel, no panic. `Quitting` is terminal (an explicit arm returns `Quitting` for every event).
- **Gotcha / insight**: Keeping `transition` side-effect free is what makes it exhaustively unit-testable (16 edges + 50 no-ops + terminal state, all in a programmatic loop). All *side effects* (bind socket, send `JoinRequest`, construct `World`, send `Leave`, drop socket) live in the runner's `dispatch`, keyed off the same `(state, event)` pairs — the pure function says *what* changed, the runner says *how*.

### `Box<dyn Fn() -> Box<dyn PacketIO>>` — a boxed closure as a DI seam (2026-11-25)

- **Where**: `client/src/app.rs` (`TransportFactory`), `client/src/main.rs`.
- **What it is**: `pub type TransportFactory = Box<dyn Fn() -> Box<dyn PacketIO>>` is a factory held as a trait-object closure. Production passes a closure that binds a laminar socket on `0.0.0.0:0`; the e2e tests pass one that hands out `LoopbackTransport`s. Each `StartJoin`/`Retry` calls `(self.factory)()` to get a *fresh* socket, enforcing the bind-per-join lifecycle without the `App` knowing how sockets are made.
- **Gotcha / insight**: A `Box<dyn Fn>` (not `FnMut`) can still mutate through an interior-mutability capture — the e2e factory pushes into an `Rc<RefCell<Vec<_>>>` from inside a `move ||` closure. The double indirection (`Box` for the unsized `dyn Fn`, `Box` for the unsized `dyn PacketIO` return) is the price of erasing two concrete types at once.

### Receive/send split for pause semantics (2026-11-25)

- **Where**: `client/src/network/world.rs` (`recv_and_process` + `send_input` + `update_network`).
- **What it is**: `update_network` was one function (drain → staleness → send). Splitting it into `recv_and_process` (drain + handle_packet + the inert staleness check) and `send_input` (emit one `PlayerInput` when an id is assigned) lets `Paused` call `recv_and_process` alone — it keeps receiving and reconciling server state while sending nothing and stepping nothing. `update_network` stays `{ recv_and_process; send_input; }` so `Playing` is byte-for-byte unchanged.
- **Gotcha / insight**: The staleness check is a *receive-side* concern and must move with the drain (into `recv_and_process`), not into `send_input` — otherwise `update_network`'s order of operations (drain → staleness → send) would change and the reconciliation regression tests would catch it.

### `static Mutex<()>` + `Drop` guard to serialize port-bound subprocess tests (2026-11-25)

- **Where**: `e2e/src/process.rs` (`SERVER_PORT_LOCK`, `ServerGuard`).
- **What it is**: The server binary hardcodes `127.0.0.1:12345`, so two e2e tests that each spawn a live server would race on the port (`AddrInUse`). A `static Mutex<()>` is locked for the duration of each server-spawning test (serializing them), and a `ServerGuard` wrapping `Child` kills + reaps the server in its `Drop` impl so the port is released on teardown. `cargo` is invoked with `.current_dir(env!("CARGO_MANIFEST_DIR"))` so `-p metroidvania-server` resolves the workspace regardless of CWD.
- **Gotcha / insight**: Drop order matters: locals drop in *reverse* declaration order, so declaring `_server` after `_guard` makes the server die before the lock is released. UDP has no TIME_WAIT, so a killed process frees the port immediately — the lock only needs to prevent two *live* servers overlapping, not to wait out a lingering socket.

### `Instant::saturating_duration_since` for safe frame deltas (2026-11-25)

- **Where**: `client/src/app.rs` (`update_playing`).
- **What it is**: `now.saturating_duration_since(self.last_time)` returns `Duration::ZERO` when `now < self.last_time` instead of panicking like `duration_since`. The accumulator's `frame_dt` is therefore robust to the first frame after a state entry (where `last_time` is seeded to the entry instant) and to any non-monotonic clock wobble.
- **Gotcha / insight**: It's the monotonic cousin of `checked_duration_since` (which returns `Option`). Prefer `saturating_` when you want a `Duration` to flow straight into arithmetic (`.as_secs_f64()`) without an `unwrap_or_default` step; prefer `checked_` when the "no valid duration" case needs a distinct branch.

### `Option::take` — moving owned state out of an `Option` during a handoff (2026-11-25)

- **Where**: `client/src/app.rs` (`enter_playing_from_join`).
- **What it is**: `self.io.take()` moves the `Box<dyn PacketIO>` out of the `Option` field (replacing it with `None`) so it can be passed by value into `World::new(Map::new(), io)`. This is the ownership handoff that realizes the "lazy `World` + bind-per-join" design: the socket lives standalone in `self.io` during `Connecting`, then is *moved* (not cloned, not borrowed) into `World` on `Joined`.
- **Gotcha / insight**: `Option::take()` needs `&mut self` (it mutates the `Option` to `None`) and returns `Option<T>`, so the caller still unwraps it (`.expect("a standalone socket must exist while Connecting")`). You cannot move a field out of a struct through `&self`; `take()` (or `mem::replace(&mut self.io, None)`) is the idiom for taking ownership out of a struct field.

### Trait-object deref-coercion: `&mut Box<dyn T>` is not `&mut dyn T` (2026-11-25)

- **Where**: `client/src/app.rs` (`update_connecting`).
- **What it is**: `poll_join_response` takes `&mut dyn PacketIO`, but `match &mut self.io { Some(io) => ... }` binds `io: &mut Box<dyn PacketIO>`. `Box<dyn PacketIO>` does **not** implement `PacketIO` itself, so passing `io` directly fails to compile (`the trait PacketIO is not implemented for Box<dyn PacketIO>`). The fix is the explicit `io.as_mut()` (or `&mut **io`) to reach the `dyn PacketIO` inside the `Box`.
- **Gotcha / insight**: Auto-deref applies to method *receivers* (`io.method()`) but not to *argument* position — a `&mut Box<dyn T>` passed to a `&mut dyn T` parameter needs an explicit `.as_mut()`/reborrow. The orchestrator caught this one by compiling code the shell-denied implementer could not; it is exactly the kind of error a working RED/GREEN loop is meant to surface early.

## Refactor: windowless headless binary (2026-11-25)

### Cargo feature-gated binaries with `required-features` (2026-11-25)

- **Where**: `client/Cargo.toml` (`[features]`, two `[[bin]]` entries), `client/src/main_headless.rs`.
- **What it is**: `[features] gui = [] / headless = [] / default = ["gui"]` are *pure markers* — they gate no dependency and no lib item, they only feed each `[[bin]]`'s `required-features`. Two explicit `[[bin]]` entries (`metroidvania-rust` → `src/main.rs`, `rustvania-headless` → `src/main_headless.rs`) replace Cargo's implicit auto-detection of `src/main.rs`.
- **Gotcha / insight**: with two bins and no `default-run`, a bare `cargo run` now fails with "could not determine which binary to run" — you must pass `--bin`. Also, `cargo clippy --all-targets` (default features) silently *skips* the `headless`-gated binary, so the CI lint step needs `--all-features` to lint both.

### Plain `fn main()` as an alternative entry point — why headless can't be a flag (2026-11-25)

- **Where**: `client/src/main_headless.rs` vs `client/src/main.rs`.
- **What it is**: `#[macroquad::main]` is a proc-macro that *wraps* your function in the macroquad event loop and **opens the window before your code runs** — so a `--headless` flag checked *inside* `main()` is too late: the window already exists. The fix is a separate binary whose entry point is an ordinary synchronous `fn main()` with no `#[macroquad::main]`, no `macroquad` import, and no `async`.
- **Gotcha / insight**: the macroquad *entry point* and the macroquad *API* are separable. The lib still depends on macroquad unconditionally and the headless binary links it (linking alone opens no window); what matters is never *initializing* it — i.e. never calling `app.draw()`, `clear_background`, `next_frame`, `screen_width`, or `screen_height`.

### Module privacy + `pub use` re-export for shared transport (2026-11-25)

- **Where**: `client/src/network/transport.rs`, `client/src/network/mod.rs`, `client/src/lib.rs`.
- **What it is**: Moving the transport out of `main.rs` into the lib means the code is now *inside* the crate, so the external path `metroidvania_rust::network::logging::log_packet` becomes the crate-relative `crate::network::logging::log_packet`. The two `PacketIO` structs stay module-private; only `pub fn make_transport_factory` is exposed, and `lib.rs` re-exports it with `pub use network::transport::make_transport_factory;` so both binaries import the same symbol.
- **Gotcha / insight**: a `use` line and a fully-qualified call path are mutually exclusive — if you both `use crate::network::logging::log_packet;` *and* call `crate::network::logging::log_packet(...)`, the import is unused and `clippy::unused_imports` (under `-D warnings`) fails the build. Pick one (import the short name and call `log_packet(...)`), or drop the import and keep the full path.

### Import hygiene after trimming a binary (2026-11-25)

- **Where**: `client/src/main.rs`.
- **What it is**: After removing the `--headless` branch, `main.rs` no longer *names* `TransportFactory` (it only writes `let factory = make_transport_factory(...)` and `App::new(factory, ...)`), nor `PacketIO`, `game::config::*`, or `Duration`. Keeping those imports is a `clippy::unused_imports` error under `-D warnings`, so they must be deleted alongside the code they served.
- **Gotcha / insight**: a re-exported function (`make_transport_factory`) is used by its *call*, so the import stays; a *type* like `TransportFactory` is only "used" if you write its name in a signature or annotation. Type inference through `let factory = ...` means the type never appears in the source, so importing it is always a lint failure.

## Refactor: remove PvE enemies (2026-11-26)

### Deleting an enum variant forces every `match` to shrink (2026-11-26)

- **Where**: `protocol/src/lib.rs` (`GamePacket`), `server/src/main.rs` + `client/src/network/logging.rs` (`packet_type_name`/`packet_id`/`packet_key_fields`), `client/src/network/world.rs` (`handle_packet`).
- **What it is**: Removing `GamePacket::{EnemyDied, EnemyStateRequest, EnemyStateResponse}` makes every exhaustive `match` on `GamePacket` a compile error until its stale arms are deleted. The compiler is the checklist: if any arm (or `#[cfg(test)]` fixture) still constructs a removed variant, the build fails at exactly that line.
- **Gotcha / insight**: non-exhaustive helpers with a `_ => None` catch-all (like `packet_id`) have *no* arm to delete for most variants — only the variants that had a specific arm (`EnemyDied`) need removing. "Grep for the token" and "let the compiler fail" are complementary: grep finds the dead references the compiler can't (comments, doc text), the compiler finds the dead code grep can't (a variant name reconstructed across a match).

### A `pub mod` line is the compile boundary, not the file (2026-11-26)

- **Where**: `game/src/entities/mod.rs` (`pub mod enemy;`), `game/src/entities/enemy.rs`.
- **What it is**: Rust only compiles files reachable from the module tree. Deleting `pub mod enemy;` from `mod.rs` orphans `enemy.rs` — the file still exists on disk but is never compiled, so its contents can be emptied (or left) without breaking the build. Actual deletion is a filesystem op, orthogonal to compilation.
- **Gotcha / insight**: integration-test files (`tests/*.rs`) are the opposite — Cargo auto-discovers every `.rs` in `tests/`, so they *are* compiled regardless of any `mod`. Emptying an integration test file's contents (rather than deleting it) is what keeps the build green when `rm` isn't available.

### Changing a return type from a tuple to a single value surfaces every call site (2026-11-26)

- **Where**: `server/src/world.rs` (`ServerWorld::update`), callers in `server/src/main.rs`, `e2e/src/harness.rs`, and 6 `#[test]` sites.
- **What it is**: `update` went from `-> (Vec<BulletSpawnInfo>, Vec<EnemyDiedInfo>)` to `-> Vec<BulletSpawnInfo>`. Every `let (shots, deaths) = world.update(...)` destructuring is now a type error, so the compiler enumerates every consumer that must change — including the `mod tests` block and the *second*, top-level `#[test]` region the editor might miss by eye.
- **Gotcha / insight**: a signature change is a cheap, precise "find all callers". Prefer it over grep when the thing you're removing flows through a return value — the type system won't let you forget a call site.

## feat: authoritative player death (2026-11-26)

### `sort_by_key` turns HashMap iteration order into a deterministic result (2026-11-26)

- **Where**: `server/src/world.rs` (`update` second pass, `raycast_player`).
- **What it is**: `self.players` is a `HashMap`, whose iteration order is unspecified (random per process, keyed by the random `RandomState`). Bullet-id assignment and multi-victim "closest hit" resolution would therefore be nondeterministic across runs. Sorting `shoot_requests` by `player_id` (and iterating victims in ascending `id`) before the second pass makes both bullet ids and the hit-selection deterministic — reproducible in tests and identical across two servers.
- **Gotcha / insight**: determinism is not a HashMap property; it is a property you *add* with an explicit `sort_by_key` (or `BTreeMap`) at the point of consumption. Closest-hit-wins uses a strict `<` on `distance` while iterating ascending ids, so an exact distance tie resolves to the lower id without an extra sort.

### `&self` raycast, then `&mut self` respawn — the borrow split in one tick (2026-11-26)

- **Where**: `server/src/world.rs` (`update` second pass → `raycast_player` / `respawn`).
- **What it is**: the hit-detection pass reads every player's position through `&self` (`raycast_player` takes `&self` and returns `Option<(u8, f32)>`), collecting victims into a `Vec`. Only *after* the read-only loop does the method mutate (`respawn(&mut self, id)`), so the immutable borrows end before the mutable one begins. A single `update` call is split into a pure read phase and a write phase precisely so Rust's borrow checker can prove there is no aliasing.
- **Gotcha / insight**: this is the canonical "collect-then-mutate" pattern for iterating a collection while deleting/resetting from it. If `respawn` were called inside the loop, the `&self` borrow from the raycast (or the iteration over `self.players`) would conflict with `&mut self` — the compiler forces the ordering, which also happens to be the *correct* ordering (a victim can't be teleported mid-pass and hit twice in one tick).

### `dir.signum()` vs "only the sign matters" — an implicit invariant (2026-11-26)

- **Where**: `server/src/world.rs` (`raycast_player`).
- **What it is**: the ray math is `d_near = (near_edge - spawn_x) * dir` and `hit_x = spawn_x + dir * distance`. The spec says "only the sign of `dir` matters", which is true only while `dir ∈ {−1.0, 1.0}`. Today `Player.dir` is ±1.0, so it holds; but the invariant is implicit, and a `dir` with `|dir| ≠ 1` would silently scale both the hit point and the closest-hit ordering.
- **Gotcha / insight**: when a function's contract is "only the sign matters", make the code say so — normalize `let dir = dir.signum()` at the top — rather than trusting the caller. This is the flagged (MINOR) hardening from QA; the lesson is to encode the invariant instead of documenting it.

## feat: authoritative room membership (2026-11-26)

### Enum variant order as wire format — `serde` derive across crates (2026-11-26)

- **Where**: `game/src/room_graph.rs` (`Direction`), `protocol/src/lib.rs` (`GamePacket::RequestRoomChange`), `game/Cargo.toml`.
- **What it is**: postcard does not encode variant *names*; it encodes the **variant index**. `Direction { North, South, East, West }` therefore has a documented ABI: reordering or inserting a variant silently reinterprets bytes produced by an older peer. `game` derives `serde::Serialize`/`Deserialize` on `Direction`, and `protocol` merely *imports* the type — one shared enum, not a protocol-local duplicate. `GamePacket`'s new variants are appended after `BulletSpawn` for the same reason (existing indices stay stable).
- **Gotcha / insight**: append-only is the safe change; insertion in the middle is a wire break that the compiler cannot catch. Single-workspace rebuilds make the `PlayerInput` payload change acceptable, but a released protocol would need versioning (explicitly out of scope). `cargo tree -p protocol --depth 1` is also load-bearing in the dependency test: `glam` is now transitive through `game`, so a full-tree check would always see it.

### An inherent method on a `Copy` struct returning derived geometry (2026-11-26)

- **Where**: `game/src/room_graph.rs` (`Door::server_trigger`), `RoomGraph::{door, door_at, can_enter}`.
- **What it is**: `Door` is plain data (`Copy`), and `server_trigger(&self) -> Rect` builds a new `Rect` from `self.trigger` with one edge grown by `DOOR_LEAD_TOLERANCE_PX`; `&self` is enough because `Rect` and `Door` are both `Copy` and the method never mutates. `door()`/`door_at()` use `Iterator::find(...).copied()` to return `Option<Door>` by value, so callers get a snapshot and the borrow of `doors` ends with the scan. `can_enter` composes `door(...).map(|d| d.server_trigger().overlaps(&rect)).unwrap_or(false)` — "door exists AND body overlaps", with no `unwrap`.
- **Gotcha / insight**: the *asymmetry* is deliberate and must not be "simplified": client detection uses the raw geometric `trigger`; only the server uses the lead-expanded `server_trigger`. Sharing the expander with the client would let `door_at` fire ~8 px early and the reverse door could bounce an honest player at the entry. Also note `Rect::overlaps` is strict (`<`), so entry positions can sit exactly inside the reverse band — that is why disarm + cooldown exist.

### `Option<T>` as a domain outcome, not an error — `let-else` for the invariant (2026-11-26)

- **Where**: `server/src/world.rs` (`apply_room_change -> Option<RoomChangeInfo>`), `client/src/world/lib.rs` (`pending_room_change: Option<Direction>`).
- **What it is**: `apply_room_change` has three outcomes: unknown player (no response), rejected (a normal protocol event carrying the unchanged state), and accepted. `Option<RoomChangeInfo>` expresses "is there a reply?" while `RoomChangeInfo.accepted` expresses accept/reject. A `Result` would misuse the error channel for a legitimate game event and force the caller to choose an error type with no meaning. The guaranteed door after `can_enter` is extracted with `let Some(door) = ... else { return Some(rejection(...)) };` — no `unwrap`, and the impossible branch still returns a valid reply.
- **Gotcha / insight**: "rejected" is **not** `None`: a rejection must carry the current room/position so the client can snap back. `None` is reserved for "there is no player state at all". Also remember a rejection must mutate **nothing** — it is tempting to set the cooldown/pos "helpfully", which would turn a validation failure into state corruption.

### `HashMap::values_mut` + `saturating_sub` for a tick cooldown (2026-11-26)

- **Where**: `server/src/world.rs` (`update` top, `room_change_cooldown`).
- **What it is**: once per tick, `for cooldown in self.room_change_cooldown.values_mut() { *cooldown = cooldown.saturating_sub(1); }` decrements every player's cooldown in place. `values_mut()` yields `&mut u8`, so the `*` dereference writes through the reference. `saturating_sub` clamps at 0 instead of wrapping/panicking, which matters for a `u8` that is mostly zero. The cooldown is set only on acceptance (12 ticks) and is the server-side anti-ping-pong backstop.
- **Gotcha / insight**: put the decrement at the **top** of `update`, before input/movement, so "wait N ticks" means exactly N updates. If it ran after the movement/shoot passes, a cooldown set during the tick would be decremented in the same tick and every N would be off by one. `saturating_sub` is also the right tool for `u8` countdowns generally — underflow panics in debug and wraps in release, both wrong here.

### Splitting `&self` reads from a `&mut self` teleport — copy scalars first (2026-11-26)

- **Where**: `server/src/world.rs` (`apply_room_change`, `force_teleport`, private `level(room)`).
- **What it is**: `apply_room_change` needs to read the player's rect/size, then read the graph/level (`&self`), then mutate the player and `coords` (`&mut self`). The borrow checker rejects holding a `&Level` across a `get_mut`, so the method first copies `(player_rect, w, h)` out of `&self.players`, computes `grounded` into an owned `bool` via `&self.level(...)`, and only then takes `self.players.get_mut(&id)`. `force_teleport` follows the same shape: read `(w, h)`, compute `grounded`, then mutate. Player position/velocity are assigned **field-wise** (`player.pos.x = …`, `player.vel.y = 0.0`) so the server crate needs no normal `glam` dependency; `glam` stays a dev-dependency.
- **Gotcha / insight**: "collect/copy the read-only inputs, compute the derived value, then mutate" is the general fix for read-then-write on the same `self`. Copying `w`/`h` (instead of borrowing `&Player`) is what makes it work for a single field. And `grounded` **must** be recomputed from the *target* level at the entry: inheriting a stale `true` from the old room lets a jump edge fire on the first tick after a vertical entry (S7/S10 pin this).

### Idempotent state application + an ordering gate across two streams (2026-11-26)

- **Where**: `client/src/network/world.rs` (`RoomChangeResponse` handler, own-`PlayerPos` adoption).
- **What it is**: the reliable `RoomChangeResponse` and the unreliable `PlayerPos` can arrive in either order. Both paths call the same `apply_room_change_local(world, room, pos)`, which sets the room/top-left, zeroes velocity, snaps `prev_player_*`, clears the input buffer, clears pending/retry, disarms, and reloads the level. Applying the same ack twice is harmless — it is a *state transformation*, not a toggle. Adoption from `PlayerPos` is gated by `!game::is_newer_seq(last_seq, world.last_acked_seq)`, so a stale pre-transition packet is ignored instead of dragging the client back.
- **Gotcha / insight**: the ordering gate belongs on the *unreliable* stream (`PlayerPos`), not the reliable ack: a stale `PlayerPos` is the only one that can arrive after the ack with old data. Also watch the ordering dependency in the reject path — `apply_room_change_local` resets `room_change_retry` to 0, so the handler must call it **first** and assign `ROOM_CHANGE_RETRY_TICKS` afterwards. And clear the input buffer on *both* accept and reject; otherwise replay can immediately undo a snap-back.

### `iter().enumerate()` for per-client routing in a harness (2026-11-26)

- **Where**: `e2e/src/harness.rs` (Step 3 `RequestRoomChange` handling, `room_change_responses`).
- **What it is**: the harness has parallel `from_clients`/`to_clients` vectors plus `clients` metadata. `for (i, rx) in self.from_clients.iter().enumerate()` pairs each receiver with its sender so a response can be written to `self.to_clients[i]` only — the harness equivalent of the real server's `addrs.get(&addr)`. Per-client counters live in `HashMap<ClientHandle, usize>` behind `.entry(handle).or_insert(0) += 1`. Using `enumerate()` rather than `for i in 0..len` also avoids clippy's `needless_range_loop` under `-D warnings`.
- **Gotcha / insight**: a broadcast here would make every client adopt another player's room and would hide the cheat the E3 test proves. The loop borrows `&self.from_clients` while mutating `self.server` and `self.to_clients[i]` — that compiles because Rust borrows **disjoint fields**, not whole-`self`; calling a `&mut self` helper inside the loop would fail. Also note the harness deliberately ignores the packet's `id` (resolving from the client index) so a malicious request cannot name another player, mirroring the transport-map lookup on the real server.

### Grounded-gated re-arm + cooldown on rejection (2026-11-26)

- **Where**: `client/src/world/lib.rs` (`request_room_change`), `server/src/world.rs` (`apply_room_change`).
- **What it is**: two small guards that close real QA findings. (1) `request_room_change` re-arms (`room_change_armed = true`) only when `door_at` returns `None` **and** `world.player.grounded`; without the `grounded` half, a jump out of the entry band re-arms mid-air and the descent back into the band fires a reverse request — bouncing the player to the previous room. (2) `apply_room_change` arms the per-player cooldown on **rejection** too, and returns `None` (no response) while it is active, so at most one `RoomChangeResponse` per player per window — otherwise a modified client could spam rejected requests and the server would amplify each into a reliable packet.
- **Gotcha / insight**: a `bool` guard (`grounded`) layered on a state flag (`armed`) is cheap but must be read from the *predicted* body the client is actually gating on — not the server's. And "cooldown arms on both accept and reject" changes the reject→retry timing: the client's `ROOM_CHANGE_RETRY_TICKS` must be ≥ the server cooldown or a legitimate retry lands inside the window and is silently dropped (the client has no timeout — owner decision 4).

## refactor: 370 architecture refactor — Task 0 (2026-12-01)

### MSRV is two different things: `rust-version` and the toolchain pin (2026-12-01)

- **Where**: `rust-toolchain.toml` (new), `rust-version = "1.85"` in all five `Cargo.toml`s, `.github/workflows/ci.yml`.
- **What it is**: `rust-version` is *manifest metadata*: Cargo uses it for the MSRV-aware resolver and `cargo` refuses to build with an older compiler, but it never changes which language features the compiler accepts. Features come from the **toolchain** that `rust-toolchain.toml` selects (`channel = "1.85.0"`, which rustup resolves per directory). The two must agree, and CI must request the same channel (`dtolnay/rust-toolchain@1.85.0`) or the pin only exists on the developer's machine.
- **Gotcha / insight**: bumping `rust-version` does not enable anything, and a stable-syntax feature that shipped *after* the pin (edition 2024's let chains, 1.88) still fails with `E0658: use of unstable library feature` even though `edition = "2024"` is set. The fix for the pin was a source rewrite, not a manifest change. Setting the pin also makes `--locked` meaningful: the lockfile stops being "whatever the resolver felt like" and becomes part of the reproducibility contract.

### Let chains vs. `let ... else` / nested `if let` (2026-12-01)

- **Where**: `client/src/app.rs::send_leave_and_drop`, `client/src/network/interpolation.rs`, `client/src/world/game.rs` (remote draw), `e2e/tests/packet_log_rate.rs`.
- **What it is**: `if let Some(a) = x && let Some(b) = y { .. }` (a *let chain*) is stable only from Rust 1.88; under 1.85 it is a feature gate, not a syntax error. The portable equivalents are `let (Some(a), Some(b)) = (x, y) else { continue/return };` (refutable destructuring into an early exit, stable since 1.65), nested `if let`, or `Option::and_then(..)` + `match`. In `game.rs` the old `if a && let .. && let .. { X } else if a { Y }` became `if a { match lookup { Some(v) => X, None => Y } }` — the tricky part is that the trailing `else if` must survive as the `None` arm, not be dropped.
- **Gotcha / insight**: clippy's `collapsible_if` is MSRV-aware and will *not* re-suggest a let chain while the manifest says `rust-version = "1.85"`, so the nested form passes `-D warnings`. Conversely, writing a let chain under a 1.85 pin fails the build, not the lint. `let ... else` also keeps the "happy path" unindented, which is why it reads better than nested `if let` for the collect-into-Vec case.

### `mod x;` + `pub use x::T;` versus `pub mod x;` (2026-12-01)

- **Where**: `protocol/src/lib.rs` (`mod direction; pub use direction::Direction;`), `game/src/room_graph.rs` (`pub use protocol::Direction;`).
- **What it is**: a private `mod direction;` plus a `pub use` re-export publishes **only the type**, not the module's other items or its file path — so `protocol::Direction` is the one public spelling and the module can be reorganised later without breaking callers. The cross-crate re-export in `game` is the same mechanism one level up: `pub use protocol::Direction;` makes `game::room_graph::Direction` an alias for the *same nominal type*, not a newtype, so no `From`/conversion and no call-site changes. It is explicitly transitional and dies with `game` in Task 9.
- **Gotcha / insight**: a `pub use` alias is a name, not a definition, so `use` paths and `impl` coherence are unaffected — but the re-export also re-exports whatever visibility the item had. For a *wire* enum this is exactly what you want, and it is also why the move cannot be detected at runtime: only `cargo tree -p protocol --depth 1 -e normal` proves the dependency edge is gone (`--depth 1` matters, because a deeper `glam` is transitive). Variant order still carries the postcard encoding (N/S/E/W = 0/1/2/3), and `protocol/tests/direction_bytes.rs` pins the bytes so a reorder fails a test instead of a peer.

### MSRV-aware resolution: `resolver = "3"`, `rust-version`, and crates that lie (2026-12-01)

- **Where**: `Cargo.toml` (`resolver = "3"`), `Cargo.lock` (`postcard` 1.2.0 → 1.1.3, `fontdue` 0.9.5 → 0.9.3).
- **What it is**: Cargo's v3 resolver prefers dependency versions compatible with each package's `rust-version`. With `rust-version = "1.85"` it re-resolved `postcard` down to the pinned 1.1.3 automatically. It **cannot** do that when the dependency declares no `rust-version` (or lies about it): `fontdue` 0.9.5 silently requires `cast_signed` (stable 1.87), so the only fix is an explicit `cargo update -p fontdue --precise 0.9.3`. `cast_signed`/`cast_unsigned` and let chains are the two "looks like plain Rust, is not" traps here.
- **Gotcha / insight**: transitive crates reached only through a rendering stack (`macroquad → fontdue`) can raise the real MSRV of the whole workspace; the workspace's own manifests say nothing about it. Diagnostics come from `cargo build --workspace` on the pinned toolchain and `cargo tree -i <crate>` to find the path. A lockfile *downgrade* is the correct move when a pin is the goal and the non-goal only forbids upgrades — and it must be committed, because CI now runs `--locked`.

## refactor: 370 architecture refactor — Task 1 (2026-12-01)

### `[lib] name` decouples the package name from the import path (2026-12-01)

- **Where**: `simulation/Cargo.toml` (`name = "metroidvania-simulation"`, `[lib] name = "simulation"`), root `Cargo.toml` member list.
- **What it is**: a package can declare a library target whose crate name differs from the package name. `cargo -p metroidvania-simulation` and `cargo tree -p metroidvania-simulation` select the package, while source code writes `use simulation::…` because the library target is named `simulation`. This is the same split as `metroidvania-rust` (`[lib] name = "metroidvania_rust"`).
- **Gotcha / insight**: the two names are used in different places and mixing them is a common failure: `cargo -p simulation` finds no package, and `use metroidvania_simulation::…` finds no crate (Rust identifiers cannot contain `-`, so Cargo would expose it as `metroidvania_simulation`). A workspace member must also be listed by its **directory** in `members`; adding the crate directory is not enough if the glob/member path is wrong.

### Inline `#[cfg(test)]` modules versus integration-test crates (2026-12-01)

- **Where**: `simulation/src/*.rs` (copied `mod tests` blocks) versus `simulation/tests/state_machine.rs`.
- **What it is**: `#[cfg(test)] mod tests { … }` inside a source file is compiled as part of the crate, so it can reach private items and moves with the code verbatim — that is why Box 1.2 copies the modules and their tests together and `parity.rs` can compare per-file assertion counts. A file under `tests/` is a **separate crate** that links the library; it can only see the public API and must import it by the external name (`use simulation::state_machine::…`).
- **Gotcha / insight**: the copy is only validated at compile time; an `assert!` count is a crude but cheap "same tests moved" check (`parity.rs`). When copying an integration test, `use game::` must become `use simulation::` — the library's name, not the package's — or the test target fails to resolve the crate. The same file is auto-discovered by Cargo, so leaving it in both directories would run the same assertions twice.

### A re-export is a nominal alias; prove it with a coercion (2026-12-01)

- **Where**: `simulation/src/room_graph.rs` (`pub use protocol::Direction;`), `simulation/tests/compile_test.rs::direction_is_a_reexport_of_the_protocol_type`.
- **What it is**: `pub use protocol::Direction;` does not define a new type; it publishes another crate's type under this module's path, so `simulation::room_graph::Direction` and `protocol::Direction` are the **same nominal type**. The test proves it by passing one directly to a function expecting the other (`fn coerce(d: Direction) -> protocol::Direction { d }`) — no `From`, no clone, no conversion.
- **Gotcha / insight**: a copied `enum` that merely *looks* identical would fail that coercion at compile time, which is exactly the regression the test guards against. Re-exports also preserve visibility and docs: deleting the underlying item breaks every re-export path at once, so the transitional alias in `game` must be removed in the same change that deletes `game` (Task 9).

### Auditing source trees from a test: `CARGO_MANIFEST_DIR` plus comment stripping (2026-12-01)

- **Where**: `simulation/tests/parity.rs`, `simulation/tests/purity.rs`.
- **What it is**: both tests read files through `std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))` and never `std::env::current_dir()`, because Cargo runs each test binary with the **crate** directory as cwd and `cargo test -p X` may be invoked from anywhere. Tokens are matched after dropping whole `//` lines, so a doc comment may mention `game::` or `std::time` without failing the audit; the `format!` audit splits at the first `#[cfg(test)]` so production code is checked separately from tests.
- **Gotcha / insight**: the denylist is substring-based, so a new identifier can trip it accidentally; comments are the escape hatch, not string literals. `env!("CARGO_MANIFEST_DIR")` is a compile-time constant baked into the test binary, so the path is correct even when the test binary runs from `target/debug/deps`. The same anchor is why the parity test can compare `game/` and `simulation/` from one crate.

## refactor: 370 architecture refactor — Task 2 (2026-12-01)

### Object safety and supertraits on port traits (2026-12-01)

- **Where**: `simulation/src/traits.rs` (`NetworkTransport`, `Renderer`, `InputSource`, `TimeSource`), `simulation/tests/ports.rs::object_safe_ports_compile`.
- **What it is**: `Box<dyn Trait>` requires an **object-safe** trait: no generic methods, no `Self`-returning methods, and a receiver (`&self`/`&mut self`). A supertrait such as `NetworkTransport: Send` is part of the object type, so `Box<dyn NetworkTransport>` itself implements `Send`; likewise `TimeSource: Send + Sync` makes a boxed clock shareable with the tick loop. `Renderer`/`InputSource` deliberately have **no** `Send` bound because macroquad's types are main-thread-only.
- **Gotcha / insight**: adding a generic method (`fn send<T: Serialize>`) or changing a receiver to `self` silently breaks every `Box<dyn …>` in the adapters; the compile-only mock test is what catches it. `&[PeerId]` is object-safe (a borrow, not a generic), while a returned `impl Iterator` would not be.

### Serde derives without a serialization backend (ADR-0005) (2026-12-01)

- **Where**: `simulation/src/{input,snapshot}.rs`, `simulation/tests/types.rs::assert_serde`.
- **What it is**: `#[derive(serde::Serialize, serde::Deserialize)]` generates generic impls; no concrete format is chosen until an adapter calls `postcard`/JSON. That is why `simulation` can depend on `serde` (a declare-only crate) and stay free of `postcard`: the round-trip bytes live in `headless`/`protocol`. `#[derive(serde::Serialize)]` (fully qualified) needs no `use serde;` in scope.
- **Gotcha / insight**: without a backend a test cannot round-trip; the strongest local assertion is a bound check (`fn assert_serde<T: Serialize + DeserializeOwned>() {}`) plus full struct patterns without `..` to pin the field set. `DeserializeOwned` is the "no borrowed lifetimes" variant, so it rejects a type that would borrow from the input buffer. Field order is the serialized order, so it is part of the determinism/bytes contract.

### `thiserror` for a shared adapter error type (2026-12-01)

- **Where**: `simulation/src/traits.rs::TransportError`.
- **What it is**: `#[derive(thiserror::Error)]` turns `#[error("…")]` attributes into a `Display` impl and a `std::error::Error` impl, so adapters get one `Result<_, TransportError>` with pinned messages. It is a proc-macro derive, not a runtime dependency.
- **Gotcha / insight**: the Display strings are asserted by a test (`"peer is not connected"`, `"transport is closed"`, `"transport I/O error: {0}"`), so they are effectively API. A hand-written `Display` would also work but duplicating `#[from]`/source handling is why the derive exists.

### Type aliases versus newtypes for IDs (2026-12-01)

- **Where**: `simulation/src/config.rs` (`pub type PlayerId = u8; pub type BulletId = u16;`), `RoomCoords` in `room_graph.rs`.
- **What it is**: an alias is **the same nominal type**, so a `PlayerId` is a `u8` everywhere: it can be compared, hashed and ordered with no conversion, and it serializes exactly like the integer. Ordering is what `BTreeMap<PlayerId, _>` relies on for deterministic iteration.
- **Gotcha / insight**: an alias gives no type safety — a `u8` room coordinate and a `u8` player id are interchangeable to the compiler. Newtypes would add that safety but would touch every protocol field and adapter map, so the spec defers them. A related trap: a "cleanup" that makes `Config` a crate-root re-export contradicts the pinned import path (`simulation::config::Config`).

## refactor: 370 architecture refactor — Task 3 (2026-12-01)

### `BTreeMap` is the deterministic state container (2026-12-01)

- **Where**: `simulation/src/world.rs` (`players: BTreeMap<PlayerId, PlayerState>`, `bullets: BTreeMap<BulletId, Bullet>`), `World::snapshot`.
- **What it is**: a `BTreeMap` iterates in key order regardless of insertion or hash seed, so "players ascending id" and "bullets ascending id" are properties of the container, not something every phase has to sort. That is why the snapshot and the step phases can collect straight from `values()`/`iter()` and still satisfy AC-22; only outputs whose order comes from execution (e.g. `player_hits`, sorted by victim) need an explicit sort. `HashMap` is banned in `simulation/src` because its order is not part of the determinism contract (AC-7).
- **Gotcha / insight**: `BTreeMap` gives ordering, not identity. `entry(id).or_insert_with(..)` is the dedupe primitive for `spawn_bullet` and the allocator still has to scan because "next id" is a cursor over a map that may contain manual/authoritative ids. A `BTreeMap` lookup also gives you `Option`, so `let Some(..) = map.get(..) else` replaces both `contains_key` + index and avoids `unwrap`.

### Disjoint field borrows and why `level_at` is a free function (2026-12-01)

- **Where**: `step` phase 3 (`for (&id, state) in &mut world.players { level_at(&world.levels, ..) }`), phase 7 (`&mut world.bullets` + `&world.levels`), `world::level_at`.
- **What it is**: the borrow checker tracks borrows per *place*, so `&mut world.players` and `&world.levels` can be live at the same time because they are different fields of the same struct. A method `world.level(room)` would take `&self` — a borrow of the whole struct — and conflict with the live `&mut world.players`. The free function takes only `&[Vec<Level>]`, so it can be called while another field is mutably borrowed. The same reasoning is why `bullet_level` returns a `Copy` `RoomCoords` instead of a `&Level`: the value ends the borrow before `&mut world.bullets` is taken.
- **Gotcha / insight**: `for (&id, state) in &mut world.players` is an *iterable* of `(&K, &mut V)`; the closure/pattern in `.filter`/`.map` then receives `&(&K, &V)`, which is the "reference pattern may only be written when the default binding mode is `move`" error under edition 2024 — write `|(id, state)| **id` instead. Keeping the lookup as a free helper is also a design signal: every room→level read goes through one fallback, so a bogus `(255,255)` cannot resurrect direct indexing.

### A fixed-size ring buffer with `impl Iterator + '_` (2026-12-01)

- **Where**: `simulation/src/prediction.rs` (`InputRingBuffer`), `simulation/tests/prediction.rs`.
- **What it is**: the buffer is `[Option<InputEntry>; 64]` plus `head`/`len`; `push` writes at `(head + len) % 64` and, when full, advances `head` first (evict oldest); `replay_order` returns `impl Iterator<Item = &InputEntry>` that captures `&self` and indexes `(head + offset) % 64`. Sequences are compared with `is_newer_seq`, not `<=`, so `drain_acknowledged` is correct across the `u16` wrap. Rebuilding the ring after a drain is simplest by collecting the survivors and re-pushing them; 64 entries is not a hot allocation.
- **Gotcha / insight**: an `impl Iterator` return type borrows `self` implicitly, so `for entry in buffer.replay_order()` holds the buffer immutably for the loop while `step(world, ..)` mutates only `world` — that is fine. The "no ack yet" sentinel matters: `is_newer_seq(0, 0)` is `false`, so an initial `last_acked_seq = 0` drops a legitimate first ack of `0`; the legacy client uses `u16::MAX`. `Option<InputEntry>` needs `InputEntry: Copy` for `[None; 64]` to be a value, not a runtime initializer.

### Characterization fixtures: formatted lines, digests, and bounded tolerances (2026-12-01)

- **Where**: `server/tests/record_parity_fixtures.rs`, `simulation/tests/fixtures/*.txt`, `simulation/tests/parity.rs`.
- **What it is**: the fixtures are a *legacy oracle* recorded from the old `ServerWorld`, not snapshots: `stage`/`input`/`state` text lines with `{:.6}` floats. `parity.rs` replays them through `World`/`step`, compares tokens exactly where behavior must match, and applies a per-scenario FNV-1a digest as the byte-level lock. Two things legitimately differ by construction: the legacy tick armed and decremented a cooldown in the same pass (`5→4`) while `step` arms in phase 5/4 and decrements next tick (`5`), and a legacy room change ran before movement while `step` phase 4 runs after it. Those become bounded tolerances (`recorded == produced || recorded + 1 == produced`; one `move_speed * TICK_DT` / `gravity * TICK_DT`), never a blanket ignore; accepted room entries stay byte-exact.
- **Gotcha / insight**: a recorded `stage` line must be captured at `place` time — rendering it after the scenario reads the *final* world state and silently mis-stages every replay. Floats in the text are rounded to 6 decimals, so exact comparison is only meaningful within that encoding; the digest is computed from the *produced* lines and is what catches an intentional encoding change. The recorder is write-once: once `ServerWorld` delegates to `World`, re-recording would only transcribe the new implementation, so Box 4.1 deletes it and adds an exact expected delta instead.

## refactor: 370 architecture refactor — Task 4 (2026-12-01)

### A delegation shim, and why a snapshot replaces `&mut` accessors (2026-12-01)

- **Where**: `server/src/world.rs` (`ServerWorld` now wraps `simulation::World` + adapter latches), `server/tests/world_snapshot.rs`.
- **What it is**: composition rather than inheritance: `ServerWorld` owns a `World` and forwards lifecycle calls (`spawn_player`, `remove_player`, `teleport_player`, `apply_snapshot`), builds the per-tick `InputFrame`s and calls `step`. Because the authoritative state is private to `World`, the shim can expose a *value* (`WorldSnapshot`) but no `&mut` view — so the e2e harness stages a player with "clone the snapshot, mutate one `PlayerSnapshot`, `apply_snapshot`" instead of `players_mut().get_mut(..)`. A snapshot is a value: the clone carries `tick`, `next_bullet_id` and every other player, so staging one body stays local.
- **Gotcha / insight**: keeping a `players()` accessor that returned a `&HashMap` would need a second copy of the state and would reintroduce the second update path the refactor removes; that is why the method is deleted rather than adapted. `apply_snapshot` is the *only* legal write path for tests, and "clone → mutate → apply" is the idiom the plan pins (F-B2/R4-B2). The wrapper's surface (`spawn`/`apply_input`/`update`/`apply_room_change`) is adapter-shaped, so it survives until the adapter crate replaces it in Task 6.

### Releasing a borrow by returning a value before a `&mut` call (2026-12-01)

- **Where**: `ServerWorld::update` (`let snapshot = self.world.snapshot();` before `step(&mut self.world, ..)`) and `apply_room_change` (snapshot lookup before `teleport_player`).
- **What it is**: `self.world.snapshot()` returns an **owned** `WorldSnapshot`, so the immutable borrow of `self.world` ends at the semicolon and the later `&mut self.world` call is legal. Reading through a borrowed projection (`self.world.players()`) would keep the borrow live and conflict. The same move lets `update` iterate the snapshot's `players` while `self.pending`/`self.seq` (different fields) are read, and then mutate `self.pending` after the frame vector is built.
- **Gotcha / insight**: the cost is one allocation per tick, which is acceptable because the snapshot was already needed for the wire/read path and the shim is transitional. It is *not* free in a hot loop, so the eventually-owned `step` API takes `&mut World` directly rather than a snapshot. A subtlety: `snapshot()` overlays the latch's accepted `seq` so an input is acked at latch time (the legacy `max_seq` behaviour); the delegated world catches up on the next `step`, so the overlay never rewinds the authoritative seq.

### `saturating_sub` countdowns versus boolean flags (2026-12-01)

- **Where**: `ServerWorld::room_change_cooldown` (the transitional shadow) and the `update` loop that decrements it.
- **What it is**: a cooldown is a counter, not a flag: `armed = config.room_change_cooldown_ticks` on every answered request (accept **or** reject) and `*cooldown = cooldown.saturating_sub(1)` once per tick. `saturating_sub` clamps at zero, so a zero stays zero without an `if` and the request window reopens exactly after `armed` ticks. The same pattern is what `step` does for `shoot_cooldown` and `room_change_cooldown` in phase 1.
- **Gotcha / insight**: the tester added `shadow_room_cooldown_decrements_on_every_update` precisely because a flag would let one rejected request suppress every later request for the rest of the match. Also watch the tile arithmetic in staging: `solid_between` does `(y / TILE_SIZE).floor()`, so a bullet ray at exactly `y = 120.0` belongs to row 3, not row 2 — a test that stages bodies at `y = 100` and ticks twice ends up with its ray on a wall row and correctly reports a miss.

## refactor: 370 architecture refactor — Task 5 (2026-12-01)

### A snapshot is the only write hook (the client shim) (2026-12-01)

- **Where**: `client/src/world/{game,lib}.rs` (`local_world: simulation::World`, `snapshot`, `stage_local*`), `client/src/network/world.rs`.
- **What it is**: like the server shim, the client `World` delegates to a private `simulation::World`; the only way tests stage it is "clone `snapshot()`, mutate one `PlayerSnapshot`, `apply_snapshot`". `stage_local`, `stage_local_room` and `stage_local_grounded` each implement that recipe once, so no test reaches into `local_world`. Rendering and the e2e accessors read `simulation::snapshot(&self.local_world)` instead of a mutable `player` field.
- **Gotcha / insight**: the client and server both keep a *second* copy of `Level` for rendering/drawing (the simulation `World` owns its private levels and exposes no `&Level`). That is deliberate at this stage: `Level` is static data and cloning it once at construction is cheaper than adding a borrow of all of `World`; `level_ref` repeats the legacy out-of-range fallback so a staged `(99,99)` cannot panic. A value snapshot also means the tick and other state travel with the clone, so staging one body never rewinds the world.

### Predict-before-server exposes an out-of-band teleport (2026-12-01)

- **Where**: `e2e/src/harness.rs` (`pending_room_changes` applied after `server.update`), `client/src/world/lib.rs::advance_local_input`.
- **What it is**: the new tick order is predict → server update → drain/reconcile. The server shim's `apply_room_change` teleports **out of band** (before `step`), so in a one-tick harness the teleport happened *before* the movement step and the server walked `move_speed * TICK_DT` off the canonical entry. The harness now collects requests during the drain and calls `apply_room_change` after `server.update`, so the tick's last state change is the teleport — exactly `step` phase 3 (movement) → phase 4 (room change) in the future `ServerAdapter`.
- **Gotcha / insight**: this is a shim artefact, not a client bug: the production adapter will pass `room: Some(..)` on the `InputFrame` and `step` applies movement before the room phase, so no out-of-band second update path survives. The lesson is that moving test orchestration from "request sent on tick N, answered on tick N+1" to "same-tick" changes *when* an out-of-band mutation lands relative to the owned update; emulate the target ordering in the harness rather than relaxing an assertion.

### Three disjoint `&mut` borrows into one reconciliation (2026-12-01)

- **Where**: `client/src/network/world.rs::apply_own_player_pos` (`reconcile(&mut world.local_world, &mut world.input_buffer, &mut world.last_acked_seq, &correction)`).
- **What it is**: `reconcile` needs the local `World`, the ring buffer and the ack as three independent mutable places. Borrowing `world.local_world`, `world.input_buffer` and `world.last_acked_seq` directly is legal because they are disjoint fields; writing `world.reconcile()` would borrow all of `World` and conflict. `PlayerCorrection` is built before the call and passed by reference, so the packet fields are copied into a small `Copy`-ish value first.
- **Gotcha / insight**: the stale check is done *in the caller* (`is_newer_seq`) as well as inside `reconcile`; the caller version exists so a stale `PlayerPos` cannot adopt a room either. The solid-rect guard lives inside `reconcile` (`apply_correction`), which is why the ack advances even when the body is not moved — removing the client pre-check is what makes the old "stuck ack" bug impossible. A room change detected after reconcile (`snapshot_room() != before`) must clear the ring, or old-room inputs replay into the new level.

### `mod` pruning and the file-deletion handoff (2026-12-01)

- **Where**: `client/src/network/mod.rs` (no `pub mod prediction;`), `client/tests/local_world.rs::prediction_module_is_deleted`.
- **What it is**: removing a `mod` declaration makes a file *unreachable* — it is no longer compiled, no longer linted as part of the crate, and every `crate::network::prediction::…` path fails to resolve. The source file can sit on disk indefinitely without affecting the build. A process gate that asserts the file's absence (`Path::exists`) is a separate concern from "the code is gone": the module tree is clean while the file still exists.
- **Gotcha / insight**: this shell is not allowed to `rm`/`git rm`, so the honest state is "module pruned, file remains, deletion gate red". Do not weaken the gate; hand the exact path to the orchestrator. The gate also demonstrates why tests should distinguish "no references" (a source-text scan) from "file absent" (a filesystem check) — the first passes as soon as imports move, the second only after the delete.

### A local trait to genericise the camera over two `Level` types (2026-12-01)

- **Where**: `client/src/camera.rs` (`pub trait LevelBounds`, `impl LevelBounds for game::level::Level`, `impl LevelBounds for simulation::level::Level`), `GameCamera::update<L: LevelBounds>`.
- **What it is**: the camera only needs `pixel_width`/`pixel_height`, so a small local trait expresses that bound and one generic `update` accepts either the legacy `game` level or the new `simulation` level. The impls are legal under the orphan rule because `LevelBounds` is local, even though both `Level` types are foreign.
- **Gotcha / insight**: inside `impl LevelBounds for Level`, `self.pixel_width()` resolves to the **inherent** method (inherent methods win over trait methods in method resolution), so the impl is not infinitely recursive — but spelling it out in a comment saves the next reader. The alternative (duplicating the camera maths per level type) is worse than a 6-line trait; the trait is deliberately *not* exported beyond the client crate.

## refactor: 370 architecture refactor — Task 6 (2026-12-02)

### Owning a socket and polling it from the port methods (2026-12-02)

- **Where**: `server-adapter/src/transport.rs` (`LaminarTransport` owns `laminar::Socket`; `send`/`recv` call `Socket::manual_poll`).
- **What it is**: a transport does not need a background `start_polling` thread: `manual_poll(Instant::now())` is non-blocking under laminar 0.5's default config, so the port methods can poll and then enqueue/send. This keeps the `crossbeam-channel` endpoint types out of the crate — the pinned manifest gains no dependency — and the adapter calls the transport once per tick anyway. `bind` captures `local_addr` once so `local_addr()` can return a plain `SocketAddr` instead of a `Result`.
- **Gotcha / insight**: `peers(&self) -> &[PeerId]` and `send(&mut self, ..)` cannot be used together in a loop (`for peer in self.transport.peers() { self.transport.send(*peer, ..) }`), because the immutable borrow of the transport is live across the mutable call. The fix is to copy the ids first (`let peers = self.transport.peers().to_vec();`). `broadcast` encodes postcard **once** and clones only the byte buffer per peer; re-serializing per peer is the trap.

### Held flags versus latched edges in one map (2026-12-02)

- **Where**: `server-adapter/src/accumulator.rs` (`pending`, `seq`, `room` `BTreeMap`s).
- **What it is**: movement keys are *state* (the newest packet wins: overwrite) but `jump`/`shoot` are *events* (a press between ticks must fire even if a later packet says `false`: OR-latch). `consume` builds one `InputFrame` from both, then clears only the edge flags and the one-shot room request; `move_left`/`move_right` survive. The accepted sequence moves with `is_newer_seq`, not `>`, so the `u16` wrap is handled.
- **Gotcha / insight**: `consume(player_id, seq)` takes the sequence from the caller (the adapter passes `max_seq`) instead of reading it itself, which is why several test calls can consume the same seq twice without changing the ack. `reset` uses `remove` on all three maps so an unknown id never creates state; `Entry::or_default()` is reserved for `apply_input`/`consume`, which must create the latch.

### A single drop path and per-tick guards for peer bookkeeping (2026-12-02)

- **Where**: `server-adapter/src/adapter.rs` (`peer_players`, `room_requesters`, `removed`, `drop_peer`).
- **What it is**: an inbound `Leave`, a socket that vanished from `peers()`, and the public `disconnect(peer)` all funnel through one `drop_peer` helper that removes the player, resets the latch, forgets the requester and sends exactly one `Leave` to the *remaining* peers. `BTreeMap`/`BTreeSet` keep the scan and the output order deterministic; the per-tick `removed` set makes the drain path and the disappearance diff collapse into one announcement. The allocator returns `Option<PlayerId>` and scans for a free id instead of assuming `u8` never wraps.
- **Gotcha / insight**: the disappearance diff must run **after** the drain, because the drain already removed a peer that sent `Leave`; diffing against a pre-drain snapshot would announce it twice. `room_requesters` is intentionally *not* cleared for a request that `step` silently dropped (cooldown): no `RoomChangeResponse` event exists, and the next request overwrites the entry. `tick_once` never sleeps and never reads `Instant` for pacing — `run` does — so the test can call it 600 times in a tight loop and assert the world advanced by exactly 600.

## refactor: 370 architecture refactor — Task 6 Boxes 6.5–6.6 (2026-12-02)

### One shared hub behind boxed port views (2026-12-02)

- **Where**: `e2e/src/transport.rs` (`SharedLoopback`, `LoopbackHub`, `ServerView`, `ClientView`), `e2e/src/harness.rs` (`ServerAdapter::new(.., hub.server(), ..)`).
- **What it is**: `SharedLoopback` is an `Arc<Mutex<LoopbackHub>>` handle; `server()`, `client(peer)` and `client_io(peer)` each return a distinct `Box<dyn NetworkTransport>`/`Box<dyn PacketIO>` view over the same queues, peer set, delivery log and counters. The harness keeps a clone of the handle so it can inject packets and read the log while the adapter owns the boxed view. Because the hub sees both directions before either adapter does, it is the only place that can count `JoinRequest`, `RequestRoomChange`, `PlayerDied` and per-requester `RoomChangeResponse` after the server drain moves into the adapter.
- **Gotcha / insight**: `NetworkTransport::peers(&self) -> &[PeerId]` cannot lock the mutex (it returns a borrow, not an owned value), so `ServerView` caches a sorted `Vec<PeerId>` and refreshes it on every `&mut self` call; `tick_once` always drains (`recv`) before diffing `peers()`, which makes the disappearance scan fresh. The client view models exactly one peer (`SERVER_PEER = 0`) and rejects every other destination with `TransportError::Disconnected`, so a test cannot accidentally address a real peer id.

### `ExitCode` plus the never type in `main` (2026-12-02)

- **Where**: `server/src/main.rs` (`fn main() -> ExitCode`, `LaminarTransport::bind` match, `ServerAdapter::run() -> !`).
- **What it is**: returning `std::process::ExitCode` lets `main` report success/failure without panicking; a bind error is matched and returns `ExitCode::FAILURE`. The final `ServerAdapter::new(..).run()` call has type `!`, and Rust coerces a diverging expression to any type, so it satisfies the `-> ExitCode` return position without a trailing value.
- **Gotcha / insight**: the adapter's `run` calls `std::process::exit(1)` on a transport error, so it never returns; the only normal path out of `main` is the bind-failure branch. Keeping the bind in `main` (not inside the adapter) is what makes the error path testable/observable as an exit code, and it matches the plan's "a bind failure exits non-zero instead of panicking" acceptance.

### `Clone` on a wire enum is wire-neutral (2026-12-02)

- **Where**: `protocol/src/lib.rs` (`#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] pub enum GamePacket`), `e2e/src/transport.rs`, `server-adapter/src/packet_log.rs`.
- **What it is**: adding `Clone` to a serde enum only generates a copy constructor; it does not change postcard bytes, field order or variant indices. It exists so an adapter can forward a borrowed `&GamePacket` into a by-value sink (the future `PacketIO::send`) without re-encoding, and so test helpers can keep a packet after logging it.
- **Gotcha / insight**: the e2e hub still stores **encoded** bytes in its queues and delivery log even though `GamePacket` is now `Clone`: a broadcast encodes once and clones only the buffer per recipient, and `take_server_log` decodes each recipient's own copy. The packet-log helper (`log_packet` + `packet_*` helpers) moved verbatim into `server-adapter/src/packet_log.rs` and is called from the adapter's inbound/`Leave`/`emit` paths, so `RUSTVANIA_PACKET_LOG` JSONL fields are unchanged after the thin-binary rewrite.
