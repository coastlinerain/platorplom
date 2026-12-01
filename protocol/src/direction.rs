//! Room-edge direction, shared by the wire format and both adapters.
//!
//! `Direction` used to live in `game::room_graph`, which forced `protocol` to
//! depend on `game` just to describe `RequestRoomChange`. It lives here now so
//! the wire crate has no dependency on simulation or rendering code.

/// Which edge of a room a door sits on.
///
/// The variant order is part of the wire format: postcard encodes the variant
/// index. Do not reorder after release.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Direction {
    /// Variant index 0.
    North,
    /// Variant index 1.
    South,
    /// Variant index 2.
    East,
    /// Variant index 3.
    West,
}
