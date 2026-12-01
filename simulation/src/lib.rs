#![forbid(unsafe_code)]
//! Deterministic, I/O-free simulation core (Task 1 skeleton).
//!
//! Task 1 (Phase 1) creates this crate alongside `game`. Box 1.2 copies the
//! pure modules and their inline `#[cfg(test)] mod tests` here. The Task 2
//! modules (`input`, `output`, `snapshot`, `render`) and the Task 3 modules
//! (`world`, `prediction`) are deliberately not declared yet: an empty module
//! would be dead code and a false claim that `step` exists.
