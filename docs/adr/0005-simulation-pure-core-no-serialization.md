# ADR-0005: Simulation Core Must Not Depend on Serialization (postcard)

**Status:** Accepted
**Date:** 2026-12-01

## Context

The `simulation` crate is the deterministic core of Rustvania. It contains:
- All game physics, collision, entities, room graph, maps
- The single `step(world, inputs)` function
- `World`, `WorldSnapshot`, `InputFrame`, `SimulationOutput` types
- Port traits (`NetworkTransport`, `Renderer`, `InputSource`, `TimeSource`)

During Task 1 implementation, we added `postcard` as a dev-dependency to `simulation` for round-trip serialization tests of `WorldSnapshot` and `InputFrame` (Task 2 plan). However, this violates the pure-core architecture:

1. **Serialization is an adapter concern** - The `simulation` crate should know nothing about wire formats. `postcard` is a serialization library; it belongs in adapters (`server-adapter`, `client-adapter`, `headless`) and the wire crate (`protocol`).

2. **Purity audit failure** - The spec's AC-3b requires `cargo tree -p metroidvania-simulation --locked` to show zero external dependencies beyond `protocol`, `glam`, `serde`, `thiserror`. A `postcard` dev-dependency violates this literally (though `-e normal` would exclude it).

3. **Port separation** - The `Renderer` port receives `RenderFrame`, the `NetworkTransport` port sends `GamePacket`. Serialization happens *inside* adapter implementations, not in the core.

## Decision

**Remove `postcard` from `simulation` entirely (dev and normal deps).**

Move all round-trip serialization tests to:
- `protocol/tests/` for `GamePacket` round-trips (already there)
- `headless/tests/` for `WorldSnapshot`/`InputFrame` canonical bytes and digests (this is where deterministic runner lives)

The `simulation` crate will only:
- Define types with `serde::Serialize`/`Deserialize` derives
- Provide `canonical_bytes()` and `digest()` methods on `WorldSnapshot` (using `postcard` internally but hidden behind the method - actually these move to `headless`)

Actually, stricter: `simulation` should NOT use `postcard` at all. `canonical_bytes()` and `digest()` are testing/headless concerns. `simulation` just defines the types with serde derives. The `headless` crate calls `postcard::to_allocvec(&snapshot)`.

## Consequences

### Positive
- `simulation` is truly pure: `cargo tree -p metroidvania-simulation --locked` shows only `protocol`, `glam`, `serde`, `thiserror`
- Clear architecture: core knows nothing about wire format
- `headless` owns all determinism verification (canonical bytes, digests, property tests)
- `protocol` owns wire-format round-trips
- Adapters (`server-adapter`, `client-adapter`) use `postcard` internally for `GamePacket` serialization

### Negative
- `simulation` types have `serde` derives but no way to test round-trips internally
- Round-trip tests move to `headless` (adds `postcard` dep there, which already has it)
- Task 2 plan needs adjustment: remove `postcard` from `simulation` dev-deps, add round-trip tests to `headless` task

## Implementation Notes

1. Task 1: Remove `postcard` from `simulation/Cargo.toml` dev-dependencies
2. Move `simulation/tests/types.rs` round-trip tests to `headless/tests/types.rs`
3. `headless` already depends on `postcard` (normal dep) - no change needed there
4. Update spec AC-3b to match literal `cargo tree --locked` (no `-e normal` needed)
5. Update plan Task 2 to add round-trip tests to `headless` instead of `simulation`

## Related

- ADR-0006: f32 determinism contract (companion)
- Spec Open Question #4 (resolved by this ADR)
- Plan Task 2 adjustment needed