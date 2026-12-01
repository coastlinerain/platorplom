# ADR-0006: f32 Determinism Contract

**Status:** Accepted
**Date:** 2026-12-01

## Context

Rustvania requires cross-architecture determinism (x86_64 + aarch64) so that:
- Server and clients simulate identically given the same inputs
- Headless replay produces byte-identical snapshots
- Property tests can assert exact equality of `WorldSnapshot` digests

The simulation runs at a fixed 60 Hz tick rate (`TICK_DT = 1.0/60.0`). All physics math uses `f32` (`glam::Vec2`).

## Decision

Pin the following determinism constraints:

1. **Rust version pinned to 1.85.0** (via `rust-toolchain.toml` and CI `dtolnay/rust-toolchain@1.85.0`). No version upgrades without a full cross-arch re-verification.

2. **No fast-math** — `codegen-options = { fast-math = false }` in CI and all profiles. No `-C target-feature=+fma,+simd` or equivalent.

3. **`TICK_DT` bit-pattern pinned** — `TICK_DT = 1.0/60.0` has IEEE-754 representation `0x3C88_8889`. A compile-time assertion (`config::tick_dt_bits`) and a runtime test (`ports::time_source_returns_now_ms_and_tick_dt`) verify this.

4. **Sorted iteration for all collections** — `World::players` and `World::bullets` use `BTreeMap` (sorted by `PlayerId`/`BulletId`). Any new collection in `World` must be sorted or have a deterministic iteration order.

5. **Prohibited operations in simulation** — Purity test (`simulation/tests/purity.rs`) denies:
   - `f32::sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`
   - `f32::powf`, `exp`, `log`, `ln`
   - `f32::mul_add`, `sqrt`, `hypot`
   - `Vec2::normalize`, `length`, `length_squared`, `distance`
   - `f32::to_bits`/`from_bits` except in `tick_dt_bits` test
   - Any crate not in `{protocol, glam, serde, thiserror}`

6. **Config included in determinism trace** — `Config` implements `serde::Serialize` and is included in headless canonical bytes/digest (ADR-0005), so config drift (gravity, cooldown, door tolerance) is detected by cross-arch gates.

7. **`step` signature purity** — `step(world: &mut World, inputs: BTreeMap<PlayerId, InputFrame>)` is the only state-mutating entry point. No global state, no `RNG`, no `Instant::now`.

## Consequences

### Positive
- Cross-arch determinism is testable and enforced in CI
- Replay / property tests can assert exact snapshot equality
- No hidden sources of non-determinism

### Negative
- No `Vec2::normalize` for direction vectors — use precomputed unit vectors or integer math
- No `sqrt` for distance checks — use squared distances
- Must maintain sorted iteration discipline for any new `World` collection
- Config changes require headless trace re-recording (Task 8)

## Related

- ADR-0005: Simulation core has no serialization backend
- ADR-0007: Simulation layering and adapter ports
- Spec: `docs/specs/370-architecture-refactor.md` (AC-15, AC-16, AC-30, AC-31, AC-32)
- Plan: `docs/plans/370-architecture-refactor.md` (Box 1.3, Box 2.1, Box 3.8)