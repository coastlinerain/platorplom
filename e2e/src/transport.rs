//! Shared in-memory transport hub for the e2e harness (Box 6.5, M3/R5-A).
//!
//! `SharedLoopback` replaces the old `mpsc` `LoopbackTransport` pair. One hub
//! owns the queues in **both** directions, the server-visible peer set, the
//! server-side delivery log and the per-direction counters. Because the hub sees
//! every packet before either adapter does, it is the only place left that can
//! count `JoinRequest`, `RequestRoomChange`, `RoomChangeResponse` (per
//! requester), `PlayerDied` and the `PlayerPos` broadcasts once the server drain
//! moved into `ServerAdapter::tick_once` (R5-A, R6-m4).
//!
//! Both views encode with `postcard` exactly like the real transports, so the
//! serialization path the production adapters use stays exercised — only laminar
//! is replaced.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use metroidvania_rust::network::packet_io::PacketIO;
use protocol::GamePacket;
use simulation::{InboundPacket, NetworkTransport, PeerId, TransportError};

/// The one peer a client-facing view ever addresses. `PeerId` 0 is the server.
///
/// Box 7.5 re-exports `client_adapter::SERVER_PEER`; until then this local
/// constant is the single source of truth for the e2e hub.
pub const SERVER_PEER: PeerId = 0;

/// The client-facing view models exactly one peer, so the slice is `'static`.
const CLIENT_PEERS: &[PeerId] = &[SERVER_PEER];

/// Queues, peer set, delivery log and counters shared by every view.
///
/// Two `BTreeMap<PeerId, VecDeque<Vec<u8>>>` (one per direction) keep delivery
/// order deterministic: `BTreeMap` iteration is id-ascending and each queue is
/// FIFO.
#[derive(Debug, Default)]
struct LoopbackHub {
    /// Client → server queues, keyed by the sending peer.
    to_server: BTreeMap<PeerId, VecDeque<Vec<u8>>>,
    /// Server → client queues, keyed by the receiving peer.
    to_client: BTreeMap<PeerId, VecDeque<Vec<u8>>>,
    /// The server-visible peer set (registered clients), sorted.
    peers: BTreeSet<PeerId>,
    /// Monotonic allocator behind `alloc_peer`.
    next_peer: PeerId,
    /// Every S→C delivery since the last `take_server_log`, in send order, one
    /// entry per recipient (a broadcast is expanded per peer). Kept encoded
    /// because `GamePacket` is not `Clone`; `take_server_log` decodes.
    server_log: Vec<(PeerId, Vec<u8>)>,
    room_change_requests: usize,
    join_requests: usize,
    death_reports: usize,
    room_change_rejects: usize,
    room_change_responses: BTreeMap<PeerId, usize>,
}

impl LoopbackHub {
    /// Count and enqueue one client → server packet.
    ///
    /// Counters are updated from the decoded packet here (not by re-decoding the
    /// queue later), so they are exact even if a receiver never drains.
    fn enqueue_to_server(&mut self, peer: PeerId, packet: &GamePacket) {
        match packet {
            GamePacket::RequestRoomChange { .. } => self.room_change_requests += 1,
            GamePacket::JoinRequest => self.join_requests += 1,
            GamePacket::PlayerDied { .. } => self.death_reports += 1,
            _ => {}
        }

        if let Ok(bytes) = postcard::to_allocvec(packet) {
            self.to_server.entry(peer).or_default().push_back(bytes);
        }
    }

    /// Count, log and enqueue one server → client delivery.
    ///
    /// `bytes` is pre-encoded by the caller so a broadcast encodes once and only
    /// copies the buffer per recipient (`GamePacket` is not `Clone`).
    fn push_to_client(&mut self, peer: PeerId, packet: &GamePacket, bytes: &[u8]) {
        if matches!(packet, GamePacket::RoomChangeResponse { .. }) {
            *self.room_change_responses.entry(peer).or_insert(0) += 1;
        }
        if matches!(
            packet,
            GamePacket::RoomChangeResponse {
                accepted: false,
                ..
            }
        ) {
            self.room_change_rejects += 1;
        }

        self.server_log.push((peer, bytes.to_vec()));
        self.to_client
            .entry(peer)
            .or_default()
            .push_back(bytes.to_vec());
    }
}

/// A cheaply clonable handle to the shared loopback hub.
///
/// The harness keeps one handle (to inject packets and read the broadcast log)
/// while boxing the server and client views handed to the adapters.
#[derive(Clone)]
pub struct SharedLoopback(Arc<Mutex<LoopbackHub>>);

impl SharedLoopback {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(LoopbackHub::default())))
    }

    fn lock(&self) -> MutexGuard<'_, LoopbackHub> {
        self.0.lock().expect("loopback hub poisoned")
    }

    /// Register a fresh peer with a monotonic id and return it (R5-A).
    pub fn alloc_peer(&self) -> PeerId {
        let mut hub = self.lock();
        let mut peer = hub.next_peer;
        loop {
            peer = peer.wrapping_add(1);
            if !hub.peers.contains(&peer) {
                break;
            }
        }
        hub.next_peer = peer;
        hub.peers.insert(peer);
        hub.to_server.entry(peer).or_default();
        hub.to_client.entry(peer).or_default();
        peer
    }

    /// Make `peer` visible to the server view (idempotent).
    pub fn register(&self, peer: PeerId) {
        let mut hub = self.lock();
        hub.peers.insert(peer);
        hub.to_server.entry(peer).or_default();
        hub.to_client.entry(peer).or_default();
    }

    /// Remove a peer from the server-visible set and drop its queues (F-M4).
    ///
    /// The next `ServerAdapter::tick_once` observes the `peers()` difference,
    /// removes the player and broadcasts `Leave { id }`.
    pub fn disconnect(&self, peer: PeerId) {
        let mut hub = self.lock();
        hub.peers.remove(&peer);
        hub.to_server.remove(&peer);
        hub.to_client.remove(&peer);
    }

    /// Peer-aware server view: `recv` drains every client queue in peer order,
    /// `broadcast` expands per registered peer, `peers()` is the registered set.
    ///
    /// `peers()` cannot lock (it returns a borrow), so the view caches a sorted
    /// snapshot: it is seeded here and refreshed by every `&mut self` call. The
    /// adapter always drains (`recv`) before diffing `peers()`, so its view is
    /// fresh at the point the disappearance scan runs.
    pub fn server(&self) -> Box<dyn NetworkTransport> {
        let peers = self.lock().peers.iter().copied().collect();
        Box::new(ServerView {
            hub: Arc::clone(&self.0),
            peers,
        })
    }

    /// Client-facing view: `peers() == &[SERVER_PEER]`, `send`/`broadcast`
    /// enqueue into the C→S queue tagged with `peer`, `recv` pops the S→C queue
    /// and reports `SERVER_PEER` as the sender.
    pub fn client(&self, peer: PeerId) -> Box<dyn NetworkTransport> {
        Box::new(ClientView {
            hub: Arc::clone(&self.0),
            peer,
        })
    }

    /// `PacketIO` view of the same queues, used by the transitional
    /// `client::World` until Box 7.5 (R5-A).
    pub fn client_io(&self, peer: PeerId) -> Box<dyn PacketIO> {
        Box::new(ClientIo {
            hub: Arc::clone(&self.0),
            peer,
        })
    }

    /// Push an S→C packet for `peer` (test injection; encodes like a real send).
    pub fn inject_server_packet(&self, peer: PeerId, packet: GamePacket) {
        let Ok(bytes) = postcard::to_allocvec(&packet) else {
            return;
        };
        self.lock().push_to_client(peer, &packet, &bytes);
    }

    /// Push a C→S packet from `peer` (test injection; encodes like a real send).
    pub fn inject_client_packet(&self, peer: PeerId, packet: GamePacket) {
        self.lock().enqueue_to_server(peer, &packet);
    }

    /// Cumulative C→S `RequestRoomChange` packets (R5-A).
    pub fn room_change_requests(&self) -> usize {
        self.lock().room_change_requests
    }

    /// Cumulative C→S `JoinRequest` packets (R6-m4).
    pub fn join_requests(&self) -> usize {
        self.lock().join_requests
    }

    /// Cumulative C→S `PlayerDied` packets. Must stay 0: death is
    /// server-authoritative.
    pub fn death_reports(&self) -> usize {
        self.lock().death_reports
    }

    /// Cumulative S→C `RoomChangeResponse { accepted: false }` packets.
    pub fn room_change_rejects(&self) -> usize {
        self.lock().room_change_rejects
    }

    /// Cumulative S→C `RoomChangeResponse` packets delivered to `peer`
    /// (per-requester routing, not a broadcast).
    pub fn room_change_responses(&self, peer: PeerId) -> usize {
        self.lock()
            .room_change_responses
            .get(&peer)
            .copied()
            .unwrap_or(0)
    }

    /// Every S→C delivery since the last call, in send order.
    pub fn take_server_log(&self) -> Vec<(PeerId, GamePacket)> {
        std::mem::take(&mut self.lock().server_log)
            .into_iter()
            .filter_map(|(peer, bytes)| {
                postcard::from_bytes(&bytes)
                    .ok()
                    .map(|packet| (peer, packet))
            })
            .collect()
    }
}

impl Default for SharedLoopback {
    fn default() -> Self {
        Self::new()
    }
}

/// The server-facing `NetworkTransport` view.
struct ServerView {
    hub: Arc<Mutex<LoopbackHub>>,
    /// Cached `peers()` snapshot; `peers(&self)` cannot lock, so every `&mut
    /// self` entry point refreshes it before the adapter reads it.
    peers: Vec<PeerId>,
}

impl ServerView {
    fn lock(&self) -> MutexGuard<'_, LoopbackHub> {
        self.hub.lock().expect("loopback hub poisoned")
    }

    fn refresh_peers(&mut self) {
        let peers = self.lock().peers.iter().copied().collect();
        self.peers = peers;
    }
}

impl NetworkTransport for ServerView {
    fn send(&mut self, peer: PeerId, packet: &GamePacket) -> Result<(), TransportError> {
        self.refresh_peers();
        let bytes =
            postcard::to_allocvec(packet).map_err(|error| TransportError::Io(error.to_string()))?;
        let mut hub = self.lock();
        if !hub.peers.contains(&peer) {
            return Err(TransportError::Disconnected);
        }
        hub.push_to_client(peer, packet, &bytes);
        Ok(())
    }

    fn recv(&mut self) -> Option<InboundPacket> {
        self.refresh_peers();
        let mut hub = self.lock();
        // `BTreeMap` order makes the drain deterministic across peers.
        let peer = hub
            .to_server
            .iter()
            .find_map(|(peer, queue)| (!queue.is_empty()).then_some(*peer))?;
        let bytes = hub.to_server.get_mut(&peer)?.pop_front()?;
        drop(hub);

        let packet = postcard::from_bytes(&bytes).ok()?;
        Some(InboundPacket { peer, packet })
    }

    fn peers(&self) -> &[PeerId] {
        &self.peers
    }

    fn broadcast(&mut self, packet: &GamePacket) -> Result<(), TransportError> {
        self.refresh_peers();
        let bytes =
            postcard::to_allocvec(packet).map_err(|error| TransportError::Io(error.to_string()))?;
        let mut hub = self.lock();
        let peers: Vec<PeerId> = hub.peers.iter().copied().collect();
        for peer in peers {
            hub.push_to_client(peer, packet, &bytes);
        }
        Ok(())
    }
}

/// The client-facing `NetworkTransport` view (single server peer).
struct ClientView {
    hub: Arc<Mutex<LoopbackHub>>,
    peer: PeerId,
}

impl ClientView {
    fn lock(&self) -> MutexGuard<'_, LoopbackHub> {
        self.hub.lock().expect("loopback hub poisoned")
    }
}

impl NetworkTransport for ClientView {
    fn send(&mut self, peer: PeerId, packet: &GamePacket) -> Result<(), TransportError> {
        if peer != SERVER_PEER {
            return Err(TransportError::Disconnected);
        }
        self.lock().enqueue_to_server(self.peer, packet);
        Ok(())
    }

    fn recv(&mut self) -> Option<InboundPacket> {
        let bytes = self.lock().to_client.get_mut(&self.peer)?.pop_front()?;
        let packet = postcard::from_bytes(&bytes).ok()?;
        Some(InboundPacket {
            peer: SERVER_PEER,
            packet,
        })
    }

    fn peers(&self) -> &[PeerId] {
        CLIENT_PEERS
    }

    fn broadcast(&mut self, packet: &GamePacket) -> Result<(), TransportError> {
        self.lock().enqueue_to_server(self.peer, packet);
        Ok(())
    }
}

/// The transitional `client::World` view: same queues, `PacketIO` shape.
struct ClientIo {
    hub: Arc<Mutex<LoopbackHub>>,
    peer: PeerId,
}

impl ClientIo {
    fn lock(&self) -> MutexGuard<'_, LoopbackHub> {
        self.hub.lock().expect("loopback hub poisoned")
    }
}

impl PacketIO for ClientIo {
    fn try_recv(&mut self) -> Option<GamePacket> {
        let bytes = self.lock().to_client.get_mut(&self.peer)?.pop_front()?;
        postcard::from_bytes(&bytes).ok()
    }

    fn send(&mut self, packet: GamePacket) {
        self.lock().enqueue_to_server(self.peer, &packet);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Box 6.5 — a C→S `JoinRequest` round-trips through the hub and is counted
    /// exactly once (the old `LoopbackTransport` serialization coverage).
    #[test]
    fn hub_round_trip_join_request() {
        let hub = SharedLoopback::new();
        let peer = hub.alloc_peer();
        let mut client = hub.client(peer);
        let mut server = hub.server();

        client
            .send(SERVER_PEER, &GamePacket::JoinRequest)
            .expect("send JoinRequest");

        let inbound = server.recv().expect("server receives the join request");
        assert_eq!(inbound.peer, peer, "the hub must tag the real sender");
        assert_eq!(inbound.packet, GamePacket::JoinRequest);
        assert_eq!(hub.join_requests(), 1);
    }

    /// Box 6.5 — field-preserving postcard round-trip for `PlayerPos`, in both
    /// directions (server → client through `broadcast`).
    #[test]
    fn hub_round_trip_player_pos_preserves_fields() {
        let hub = SharedLoopback::new();
        let peer = hub.alloc_peer();
        let mut client = hub.client(peer);
        let mut server = hub.server();

        let packet = GamePacket::PlayerPos {
            id: 42,
            x: 123.45,
            y: 678.90,
            dir: -1.0,
            level_x: 3,
            level_y: 7,
            last_seq: 999,
            server_tick: 12345,
            server_time_ms: 67890,
        };

        server.broadcast(&packet).expect("broadcast PlayerPos");

        match client.recv() {
            Some(InboundPacket {
                peer: from,
                packet:
                    GamePacket::PlayerPos {
                        id,
                        x,
                        y,
                        dir,
                        level_x,
                        level_y,
                        last_seq,
                        server_tick,
                        server_time_ms,
                    },
            }) => {
                assert_eq!(from, SERVER_PEER, "a client only ever hears the server");
                assert_eq!(id, 42);
                assert!((x - 123.45).abs() < 0.001);
                assert!((y - 678.90).abs() < 0.001);
                assert_eq!(dir, -1.0);
                assert_eq!(level_x, 3);
                assert_eq!(level_y, 7);
                assert_eq!(last_seq, 999);
                assert_eq!(server_tick, 12345);
                assert_eq!(server_time_ms, 67890);
            }
            other => panic!("expected PlayerPos, got {other:?}"),
        }

        assert_eq!(
            hub.take_server_log(),
            vec![(peer, packet)],
            "a broadcast is logged once per recipient"
        );
    }

    /// The client view addresses exactly one peer and rejects everything else.
    #[test]
    fn client_view_has_only_the_server_peer() {
        let hub = SharedLoopback::new();
        let peer = hub.alloc_peer();
        let mut client = hub.client(peer);

        assert_eq!(client.peers(), &[SERVER_PEER]);
        assert!(
            matches!(
                client.send(99, &GamePacket::JoinRequest),
                Err(TransportError::Disconnected)
            ),
            "a client may only address SERVER_PEER"
        );
    }

    /// The server view lists every registered peer, sorted, and a broadcast is
    /// expanded per recipient in send order.
    #[test]
    fn server_view_broadcast_reaches_every_registered_peer() {
        let hub = SharedLoopback::new();
        let a = hub.alloc_peer();
        let b = hub.alloc_peer();
        let mut server = hub.server();

        assert_eq!(server.peers(), &[a, b], "sorted, deterministic peer list");

        let packet = GamePacket::JoinResponse { assigned_id: 1 };
        server.broadcast(&packet).expect("broadcast");

        assert_eq!(
            hub.take_server_log(),
            vec![
                (a, GamePacket::JoinResponse { assigned_id: 1 }),
                (b, GamePacket::JoinResponse { assigned_id: 1 }),
            ],
            "one log entry per recipient, ascending id"
        );
    }

    /// `disconnect` removes the peer from the server-visible set (the adapter's
    /// disappearance diff depends on it).
    #[test]
    fn disconnect_removes_the_peer_from_the_server_view() {
        let hub = SharedLoopback::new();
        let a = hub.alloc_peer();
        let b = hub.alloc_peer();
        let mut server = hub.server();

        // Any call with `&mut self` refreshes the cached peer slice.
        assert!(server.recv().is_none());
        assert_eq!(server.peers(), &[a, b]);

        hub.disconnect(a);

        assert!(server.recv().is_none());
        assert_eq!(server.peers(), &[b], "the disconnected peer is gone");
        assert!(
            matches!(
                server.send(a, &GamePacket::JoinResponse { assigned_id: 1 }),
                Err(TransportError::Disconnected)
            ),
            "the server must not address a peer that left"
        );
    }

    /// Injected S→C packets reach the client queue and the log; injected C→S
    /// packets reach the server drain and the counters.
    #[test]
    fn injections_use_the_same_queues_as_real_sends() {
        let hub = SharedLoopback::new();
        let peer = hub.alloc_peer();

        hub.inject_server_packet(peer, GamePacket::Leave { id: 7 });
        let mut client = hub.client(peer);
        assert_eq!(
            client.recv().map(|inbound| inbound.packet),
            Some(GamePacket::Leave { id: 7 })
        );

        hub.inject_client_packet(peer, GamePacket::PlayerDied { id: 7 });
        let mut server = hub.server();
        assert_eq!(
            server.recv().map(|inbound| inbound.packet),
            Some(GamePacket::PlayerDied { id: 7 })
        );
        assert_eq!(hub.death_reports(), 1);
    }

    /// Per-requester `RoomChangeResponse` accounting and the reject counter.
    #[test]
    fn room_change_counters_are_per_requester() {
        let hub = SharedLoopback::new();
        let a = hub.alloc_peer();
        let b = hub.alloc_peer();
        let mut server = hub.server();

        let rejected = GamePacket::RoomChangeResponse {
            accepted: false,
            level_x: 0,
            level_y: 0,
            x: 1.0,
            y: 2.0,
        };
        server.send(a, &rejected).expect("send a");
        server
            .send(
                b,
                &GamePacket::RoomChangeResponse {
                    accepted: true,
                    level_x: 1,
                    level_y: 0,
                    x: 0.0,
                    y: 0.0,
                },
            )
            .expect("send b");

        assert_eq!(hub.room_change_responses(a), 1);
        assert_eq!(hub.room_change_responses(b), 1);
        assert_eq!(hub.room_change_rejects(), 1);
    }
}
