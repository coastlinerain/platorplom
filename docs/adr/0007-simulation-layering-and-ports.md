# ADR-0007: Simulation Layering and Adapter Ports

**Status:** Accepted
**Date:** 2026-12-01

## Context

Rustvania started as a monolithic `game` crate shared by server and client. The architecture refactor (spec `370-architecture-refactor`) extracts a pure `simulation` core with explicit adapter ports to enable:

- Deterministic headless replay and property testing
- Server/client as thin adapters over the same core
- Testability without network/rendering infrastructure
- Clean separation of concerns (core logic vs. I/O)

## Decision

Structure the workspace as a **core + ports + adapters** layering:

```
simulation (core)
    ├── types, config, maps, room_graph, entities
    ├── input.rs, output.rs, snapshot.rs, render.rs
    └── traits.rs         ← port traits (NetworkTransport, Renderer, InputSource, TimeSource)
    └── lib.rs            ← re-exports public API
        │
        ├── headless      ← deterministic runner, canonical bytes, property tests
        ├── server-adapter← laminar UDP + postcard serialization
        ├── client-adapter← macroquad rendering + laminar UDP
        └── protocol      ← wire types (GamePacket, Direction) + serde round-trips
```

### Port traits (in `simulation/src/traits.rs`)

| Port | Responsibility | Key bounds |
|------|----------------|------------|
| `NetworkTransport` | Send/receive `GamePacket` to/from peers | `Send + Sync`, object-safe |
| `Renderer` | Receive `RenderFrame` for drawing | `!Send` (macroquad context), object-safe |
| `InputSource` | Produce `InputIntent` per tick | `Send`, object-safe |
| `TimeSource` | Provide `now_ms()`, `tick_dt()` | `Send + Sync`, object-safe |

### Value types crossing ports

- `InputFrame` — serde, client→server input
- `SimulationOutput` — server→client events (no serde, internal)
- `WorldSnapshot` — serde, canonical bytes for determinism
- `RenderFrame` — renderer input (includes `room: RoomCoords` per B1)

### Constraints

1. **`simulation` has zero external deps beyond** `protocol`, `glam`, `serde`, `thiserror` (enforced by purity test).
2. **No gameplay logic in adapters** — adapters only translate between port types and I/O.
3. **`game` crate is deleted** (Task 9) — all logic moves to `simulation` or adapters.
4. **Non-breaking migration** — each task keeps `cargo test --workspace` green.

## Consequences

### Positive
- Single source of truth for game logic (`simulation`)
- Deterministic testing via `headless` (no network/GPU needed)
- Server/client binaries are thin (≈200 lines each)
- New adapters (e.g., WASM, different renderer) only implement ports

### Negative
- More crates to maintain
- Port types must be stable (semver implications)
- `Renderer` being `!Send` ties it to macroquad's single-threaded context

## Related

- ADR-0005: Simulation core has no serialization backend
- ADR-0006: f32 determinism contract
- Spec: `docs/specs/370-architecture-refactor.md` (Section 3, AC-23..AC-35)
- Plan: `docs/plans/370-architecture-refactor.md` (Task 2, Task 6, Task 7)