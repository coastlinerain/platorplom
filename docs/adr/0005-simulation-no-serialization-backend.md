# ADR-0005: Simulation Core Must Not Depend on Serialization Backend

**Status:** Accepted
**Date:** 2026-12-01

## Context

The `simulation` crate is the deterministic core of Rustvania. It contains:
- All game physics, collision, entities, room graph, maps
- The single `step(world, inputs)` function
- `World`, `WorldSnapshot`, `InputFrame`, `SimulationOutput` types
- Port traits (`NetworkTransport`, `Renderer`, `InputSource`, `TimeSource`)

During Task 1 implementation, we added `postcard` as a dev-dependency to `simulation` for round-trip serialization tests of `WorldSnapshot` and `InputFrame` (Task 2 plan). However, this violates the pure-core architecture:

1. **Serialization is an adapter concern** — The `simulation` crate should know nothing about wire formats. `postcard` is a serialization library; it belongs in adapters (`server-adapter`, `client-adapter`, `headless`) and the wire crate (`protocol`).

2. **Purity audit failure** — The spec's AC-3b requires `cargo tree -p metroidvania-simulation --locked` to show zero external dependencies beyond `protocol`, `glam`, `serde`, `thiserror`. A `postcard` dev-dependency violates this literally (though `-e normal` would exclude it).

3. **Port separation** — The `Renderer` port receives `RenderFrame`, the `NetworkTransport` port sends `GamePacket`. Serialization happens *inside* adapter implementations, not in the core.

## Decision

**Remove `postcard` from `simulation` entirely (dev and normal deps).**

Move all round-trip serialization tests to:
- `protocol/tests/` for `GamePacket` round-trips (already there)
- `headless/tests/` for `WorldSnapshot`/`InputFrame` canonical bytes and digests (this is where deterministic runner lives)

The `simulation` crate will only:
- Define types with `serde::Serialize`/`Deserialize` derives
- Provide no serialization methods; `headless` calls `postcard::to_allocvec(&snapshot)` directly

## Consequences

### Positive
- `simulation` is truly pure: `cargo tree -p metroidvania-simulation --locked` shows only `protocol`, `glam`, `serde`, `thiserror` (+ proc-macro deps)
- Clear architecture: core knows nothing about wire format
- `headless` owns all determinism verification (canonical bytes, digests, property tests)
- `protocol` owns wire-format round-trips
- Adapters (`server-adapter`, `client-adapter`) use `postcard` internally for `GamePacket` serialization

### Negative
- `simulation` types have `serde` derives but no way to test round-trips internally
- Round-trip tests move to `headless` (adds `postcard` dep there, which already has it)
- Task 2 plan adjusted: removed `postcard` from `simulation` dev-deps, added round-trip tests to `headless` (Task 8)

## Related

- ADR-0006: f32 determinism contract (companion)
- Spec Open Question #4 (resolved by this ADR)