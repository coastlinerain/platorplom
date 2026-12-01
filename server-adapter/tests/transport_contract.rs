//! Box 6.2 — `LaminarTransport` implements `NetworkTransport` (AC-24, AC-37).
//!
//! RED signal: `server_adapter::LaminarTransport` does not exist yet, so this
//! target does not compile.
//!
//! Pinned surface (the plan pins only `impl NetworkTransport`; the two extra
//! items are the additive test hooks the contract needs):
//!
//! ```text
//! LaminarTransport::bind(addr: impl ToSocketAddrs) -> Result<Self, _>
//! LaminarTransport::local_addr(&self) -> SocketAddr   // never a Result
//! ```
//!
//! The test needs `local_addr` because a laminar peer can only be addressed by
//! a known socket address, and the transport discovers the *other* side. The
//! contract is the plan's five assertions, the same ones the in-memory
//! transport asserts in `headless` (Box 8.x):
//!
//! 1. `recv` is `None` on an empty transport;
//! 2. an unknown sender is mapped to a fresh `PeerId` and the payload decodes
//!    from postcard;
//! 3. `peers()` is sorted and stable;
//! 4. `send` reaches the addressed peer and `broadcast` reaches every peer;
//! 5. `send` to an unknown peer is `TransportError::Disconnected`.
//!
//! Real UDP on loopback with generous deadlines (delivery is asynchronous by
//! design); the test must never hang.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use laminar::{Packet, Socket, SocketEvent};
use protocol::GamePacket;
use server_adapter::LaminarTransport;
use simulation::{InboundPacket, NetworkTransport, TransportError};

/// Upper bound for any single datagram on loopback.
const DEADLINE: Duration = Duration::from_secs(5);

fn encode(packet: &GamePacket) -> Vec<u8> {
    postcard::to_allocvec(packet).expect("test packet encodes")
}

/// A raw laminar socket standing in for a connecting client.
///
/// Returns its address, an event poller and a packet sender. The receiver and
/// sender are handed back as closures so this test never has to name a
/// `crossbeam-channel` type (which is not a direct dependency of the crate).
fn spawn_raw_peer() -> (
    SocketAddr,
    impl FnMut() -> Option<SocketEvent>,
    impl FnMut(Packet),
) {
    let addr: SocketAddr = "127.0.0.1:0".parse().expect("valid loopback address");
    let mut socket = Socket::bind(addr).expect("bind raw laminar peer");
    let addr = socket.local_addr().expect("raw peer local address");
    let events = socket.get_event_receiver();
    let packets = socket.get_packet_sender();
    std::thread::spawn(move || socket.start_polling());

    (
        addr,
        move || events.try_recv().ok(),
        move |packet| {
            packets.send(packet).expect("raw peer packet queue is open");
        },
    )
}

/// Block (with a deadline) until the raw peer is handed a `GamePacket`.
fn expect_packet(events: &mut impl FnMut() -> Option<SocketEvent>, what: &str) -> GamePacket {
    let deadline = Instant::now() + DEADLINE;
    while Instant::now() < deadline {
        if let Some(SocketEvent::Packet(packet)) = events() {
            return postcard::from_bytes(packet.payload()).expect("delivered packet decodes");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out waiting for {what}");
}

/// Block (with a deadline) until the transport returns an inbound packet.
fn expect_inbound(transport: &mut Box<dyn NetworkTransport>, what: &str) -> InboundPacket {
    let deadline = Instant::now() + DEADLINE;
    while Instant::now() < deadline {
        if let Some(packet) = transport.recv() {
            return packet;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn laminar_transport_contract() {
    // Built before boxing so the test can read the bound address. A `SocketAddr`
    // is accepted both by `bind(impl ToSocketAddrs)` and by `bind(SocketAddr)`.
    let loopback: SocketAddr = "127.0.0.1:0".parse().expect("valid loopback address");
    let transport = LaminarTransport::bind(loopback).expect("bind laminar transport");
    let server_addr = transport.local_addr();
    let mut transport: Box<dyn NetworkTransport> = Box::new(transport);

    // 1. A fresh transport has no peers and nothing to receive.
    assert!(
        transport.peers().is_empty(),
        "no peer is known before the first datagram"
    );
    assert!(
        transport.recv().is_none(),
        "recv is None when no packet is queued"
    );

    let (peer_a_addr, mut peer_a_events, mut peer_a_send) = spawn_raw_peer();
    let (peer_b_addr, mut peer_b_events, mut peer_b_send) = spawn_raw_peer();
    assert_ne!(peer_a_addr, peer_b_addr);

    // 2. An unknown sender becomes a new PeerId; the payload is postcard.
    peer_a_send(Packet::unreliable(
        server_addr,
        encode(&GamePacket::JoinRequest),
    ));
    let first = expect_inbound(&mut transport, "peer A's JoinRequest");
    assert_eq!(first.packet, GamePacket::JoinRequest, "postcard round trip");
    let peer_a = first.peer;

    peer_b_send(Packet::unreliable(
        server_addr,
        encode(&GamePacket::JoinResponse { assigned_id: 42 }),
    ));
    let second = expect_inbound(&mut transport, "peer B's JoinResponse");
    assert_eq!(second.packet, GamePacket::JoinResponse { assigned_id: 42 });
    let peer_b = second.peer;
    assert_ne!(peer_a, peer_b, "distinct sockets get distinct peer ids");

    // 3. `peers()` is sorted and stable.
    let mut sorted = vec![peer_a, peer_b];
    sorted.sort_unstable();
    assert_eq!(
        transport.peers(),
        sorted.as_slice(),
        "peers() is sorted by PeerId"
    );
    let repeated = transport.peers().to_vec();
    assert_eq!(
        transport.peers(),
        repeated.as_slice(),
        "peers() is stable between calls"
    );

    // 4. `send` reaches exactly the addressed peer.
    transport
        .send(peer_a, &GamePacket::PlayerDied { id: 9 })
        .expect("send to a known peer");
    assert_eq!(
        expect_packet(&mut peer_a_events, "peer A's PlayerDied"),
        GamePacket::PlayerDied { id: 9 }
    );

    // ... and `broadcast` reaches every known peer.
    transport
        .broadcast(&GamePacket::Leave { id: 3 })
        .expect("broadcast to every peer");
    assert_eq!(
        expect_packet(&mut peer_a_events, "peer A's Leave"),
        GamePacket::Leave { id: 3 }
    );
    assert_eq!(
        expect_packet(&mut peer_b_events, "peer B's Leave"),
        GamePacket::Leave { id: 3 }
    );

    // 5. An unknown peer is the `Disconnected` error, with the pinned message
    // (`TransportError` is the only error type crossing the adapter API).
    let highest = peers_max(transport.peers());
    let unknown = highest.wrapping_add(1);
    let error = transport
        .send(unknown, &GamePacket::JoinRequest)
        .expect_err("an unknown peer must fail");
    assert!(
        matches!(error, TransportError::Disconnected),
        "expected Disconnected, got {error:?}"
    );
    assert_eq!(error.to_string(), "peer is not connected");
}

fn peers_max(peers: &[simulation::PeerId]) -> simulation::PeerId {
    peers
        .iter()
        .copied()
        .max()
        .expect("two peers are registered")
}
