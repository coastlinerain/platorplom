//! Task 2 RED — Box 2.6: the four adapter ports and their value types.
//!
//! RED signal: `simulation::{NetworkTransport, Renderer, InputSource,
//! TimeSource, InboundPacket, PeerId, TransportError, RenderFrame, ...}` do not
//! exist until Boxes 2.2–2.6 land, so this target does not compile. That is the
//! same convention as `tests/compile_test.rs` (Task 1 RED): a missing public API
//! is a compile error, not a soft assertion.
//!
//! The mocks below double as object-safety proofs: if a trait gained a generic
//! method (or otherwise lost object safety), `Box<dyn Trait>` would stop
//! compiling. They are also runtime proofs of the peer-aware transport contract.
//!
//! ADR-0005: `simulation` has no serialization backend and no dev-dependencies,
//! so this file uses `GamePacket` only as an opaque payload; it never encodes
//! it. `GamePacket` does not derive `Clone` at this task boundary (it gains it
//! in Box 7.4), so the mock records its `Debug` rendering instead of a copy.

use std::collections::VecDeque;

use glam::Vec2;
use protocol::{Direction, GamePacket};
use simulation::config::TICK_DT;
use simulation::{
    BulletView, InboundPacket, InputIntent, InputSource, NetworkTransport, PeerId, PlayerView,
    RenderFrame, Renderer, TimeSource, TransportError,
};

/// Records outbound traffic and replays a queue of inbound packets.
#[derive(Default)]
struct MockTransport {
    peers: Vec<PeerId>,
    inbound: VecDeque<InboundPacket>,
    sent: Vec<(PeerId, String)>,
    broadcast: Vec<String>,
}

impl NetworkTransport for MockTransport {
    fn send(&mut self, peer: PeerId, packet: &GamePacket) -> Result<(), TransportError> {
        self.sent.push((peer, format!("{packet:?}")));
        Ok(())
    }

    fn recv(&mut self) -> Option<InboundPacket> {
        self.inbound.pop_front()
    }

    fn peers(&self) -> &[PeerId] {
        &self.peers
    }

    fn broadcast(&mut self, packet: &GamePacket) -> Result<(), TransportError> {
        self.broadcast.push(format!("{packet:?}"));
        Ok(())
    }
}

/// Captures every frame it is handed; it has no access to simulation state.
#[derive(Default)]
struct RecordingRenderer {
    frames: Vec<RenderFrame>,
}

impl Renderer for RecordingRenderer {
    fn draw(&mut self, frame: &RenderFrame) {
        self.frames.push(frame.clone());
    }
}

/// Returns the same intent on every sample.
struct FixedInput(InputIntent);

impl InputSource for FixedInput {
    fn sample(&mut self) -> InputIntent {
        self.0
    }
}

/// A clock with a fixed wall time; `tick_dt` is the production constant.
struct FixedClock(u64);

impl TimeSource for FixedClock {
    fn now_ms(&self) -> u64 {
        self.0
    }

    fn tick_dt(&self) -> f32 {
        TICK_DT
    }
}

fn assert_send<T: Send>() {}
fn assert_sync<T: Sync>() {}
fn assert_error<T: std::error::Error>() {}
fn assert_copy<T: Copy>() {}
fn assert_eq_impl<T: Eq>() {}
fn assert_value<T: Clone + PartialEq + std::fmt::Debug>() {}

fn empty_frame() -> RenderFrame {
    RenderFrame {
        tick: 0,
        room: (0, 0),
        local_player: None,
        remote_players: Vec::new(),
        bullets: Vec::new(),
        alpha: 0.0,
    }
}

/// Drop whole-line `//` comments (including doc comments) before matching, so
/// a doc comment that names a type does not look like a field.
fn strip_comments(source: &str) -> String {
    source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn object_safe_ports_compile() {
    let mut transport: Box<dyn NetworkTransport> = Box::new(MockTransport::default());
    let mut renderer: Box<dyn Renderer> = Box::new(RecordingRenderer::default());
    let mut input: Box<dyn InputSource> = Box::new(FixedInput(InputIntent::default()));
    let clock: Box<dyn TimeSource> = Box::new(FixedClock(0));

    assert!(transport.peers().is_empty());
    assert!(transport.recv().is_none());
    assert_eq!(input.sample(), InputIntent::default());
    renderer.draw(&empty_frame());
    assert_eq!(clock.tick_dt(), TICK_DT);

    // Only `NetworkTransport` is `Send`; `TimeSource` is `Send + Sync` so a
    // boxed clock can be shared with the tick loop. `Renderer`/`InputSource`
    // stay on the main thread (macroquad types are not `Send`).
    assert_send::<Box<dyn NetworkTransport>>();
    assert_send::<Box<dyn TimeSource>>();
    assert_sync::<Box<dyn TimeSource>>();
}

#[test]
fn renderer_cannot_reach_world() {
    let mut renderer = RecordingRenderer::default();
    let frame = empty_frame();

    renderer.draw(&frame);
    renderer.draw(&frame);

    assert_eq!(renderer.frames, vec![frame.clone(), frame.clone()]);

    // AC-26 is a *shape* guarantee: `RenderFrame` carries presentation data
    // only. The trait signature above already fails to compile if `draw` took a
    // `&World`; this source check additionally rejects simulation state leaking
    // into the frame's module.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/render.rs");
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
    let production = source
        .split("#[cfg(test)]")
        .next()
        .unwrap_or(source.as_str());
    let code = strip_comments(production);

    for forbidden in ["World", "Config", "cooldown"] {
        assert!(
            !code.contains(forbidden),
            "RenderFrame must not expose `{forbidden}` (AC-26); source:\n{code}"
        );
    }
}

#[test]
fn render_frame_carries_room() {
    // B1: the field is mandatory and sits in the literal, so a frame built
    // without `room` is a compile error. The renderer needs the room to pick
    // the level's walls; it no longer owns `levels_matrix`.
    let frame = RenderFrame {
        tick: 42,
        room: (1, 0),
        local_player: Some(PlayerView {
            id: 7,
            pos: Vec2::new(10.0, 20.0),
            w: 30.0,
            h: 38.0,
            dir: 1.0,
        }),
        remote_players: vec![PlayerView {
            id: 8,
            pos: Vec2::new(1.0, 2.0),
            w: 30.0,
            h: 38.0,
            dir: -1.0,
        }],
        bullets: vec![BulletView {
            id: 3,
            pos: Vec2::new(5.0, 6.0),
            w: 5.0,
            h: 5.0,
            dir: 1.0,
        }],
        alpha: 0.5,
    };

    assert_eq!(frame.tick, 42);
    assert_eq!(frame.room, (1, 0));
    assert_eq!(frame.local_player.map(|player| player.id), Some(7));
    assert_eq!(frame.remote_players.len(), 1);
    assert_eq!(frame.bullets.len(), 1);
    assert_eq!(frame.alpha, 0.5);

    assert_copy::<PlayerView>();
    assert_copy::<BulletView>();
    assert_value::<RenderFrame>();
}

#[test]
fn input_source_returns_input_intent() {
    let intent = InputIntent {
        move_left: false,
        move_right: true,
        jump: true,
        shoot: false,
        room: Some(Direction::East),
    };
    let mut source = FixedInput(intent);

    let sampled = source.sample();

    assert_eq!(sampled, intent);
    assert_eq!(sampled.room, Some(Direction::East));
    assert_copy::<InputIntent>();
    assert_eq_impl::<InputIntent>();
}

#[test]
fn mock_transport_send_broadcast_peers() {
    let mut transport = MockTransport {
        peers: vec![10, 20],
        ..MockTransport::default()
    };

    let request = GamePacket::JoinRequest;
    transport.send(10, &request).expect("send to a known peer");
    transport.broadcast(&request).expect("broadcast");

    assert_eq!(transport.peers(), &[10_u64, 20_u64][..]);
    assert_eq!(transport.sent, vec![(10, format!("{request:?}"))]);
    assert_eq!(transport.broadcast, vec![format!("{request:?}")]);

    // `recv` is peer-aware: the packet carries the originating peer id.
    transport.inbound.push_back(InboundPacket {
        peer: 20,
        packet: GamePacket::JoinResponse { assigned_id: 20 },
    });
    let InboundPacket { peer, packet } = transport.recv().expect("one queued packet");
    assert_eq!(peer, 20);
    assert_eq!(packet, GamePacket::JoinResponse { assigned_id: 20 });
    assert!(transport.recv().is_none());
}

#[test]
fn transport_error_is_std_error_with_pinned_messages() {
    assert_error::<TransportError>();

    assert_eq!(
        TransportError::Disconnected.to_string(),
        "peer is not connected"
    );
    assert_eq!(TransportError::Closed.to_string(), "transport is closed");
    assert_eq!(
        TransportError::Io("boom".to_string()).to_string(),
        "transport I/O error: boom"
    );
}

#[test]
fn time_source_returns_now_ms_and_tick_dt() {
    let clock = FixedClock(1_234);

    assert_eq!(clock.now_ms(), 1_234);
    assert_eq!(clock.tick_dt(), TICK_DT);
    // AC-16: the production tick is exactly 1/60 as f32.
    assert_eq!(clock.tick_dt().to_bits(), 0x3C88_8889);

    assert_send::<FixedClock>();
    assert_sync::<FixedClock>();
}

#[test]
fn render_types_are_reachable_at_module_and_root_paths() {
    // Box 2.5 declares `simulation::render`; Box 2.6 re-exports the views and
    // the frame at the crate root for the adapters.
    let _: fn(simulation::render::RenderFrame) -> RenderFrame = std::convert::identity;
    let _: fn(simulation::render::PlayerView) -> PlayerView = std::convert::identity;
    let _: fn(simulation::render::BulletView) -> BulletView = std::convert::identity;
}
