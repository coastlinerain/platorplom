use protocol::GamePacket;

use crate::input::InputIntent;
use crate::rect::Rect;
use crate::render::RenderFrame;

pub trait Colisionable {
    fn get_rect(&self) -> Rect;
}

pub fn detect_collision<A: Colisionable, B: Colisionable>(obj_a: &A, obj_b: &B) -> bool {
    obj_a.get_rect().overlaps(&obj_b.get_rect())
}

/// Transport-level peer handle. Opaque to the simulation; the laminar and
/// in-memory transports choose what it means (a socket address, a slot, ...).
pub type PeerId = u64;

/// A packet plus the peer that sent it. `recv` is peer-aware because the server
/// must reply to a specific requester.
#[derive(Debug)]
pub struct InboundPacket {
    pub peer: PeerId,
    pub packet: GamePacket,
}

/// Why a transport operation failed.
#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("peer is not connected")]
    Disconnected,
    #[error("transport is closed")]
    Closed,
    #[error("transport I/O error: {0}")]
    Io(String),
}

/// Peer-aware, bidirectional packet transport.
///
/// `Send` so the server can own it in the tick loop; the other three ports stay
/// on the main thread. `broadcast` is a required method (not a default body) so
/// real transports can avoid a per-tick allocation.
pub trait NetworkTransport: Send {
    fn send(&mut self, peer: PeerId, packet: &GamePacket) -> Result<(), TransportError>;
    fn recv(&mut self) -> Option<InboundPacket>;
    fn peers(&self) -> &[PeerId];
    fn broadcast(&mut self, packet: &GamePacket) -> Result<(), TransportError>;
}

/// Draws presentation data. Deliberately **not** `Send`: macroquad types stay
/// on the main thread.
pub trait Renderer {
    fn draw(&mut self, frame: &RenderFrame);
}

/// Samples one tick of raw player intent.
pub trait InputSource {
    fn sample(&mut self) -> InputIntent;
}

/// Wall clock and tick duration. `Send + Sync` so a boxed clock can be shared
/// with the tick loop. `step` never reads it: production must return `TICK_DT`.
pub trait TimeSource: Send + Sync {
    fn now_ms(&self) -> u64;
    fn tick_dt(&self) -> f32;
}
