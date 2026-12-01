//! `LaminarTransport` — the real UDP `NetworkTransport` (Box 6.2).

use std::collections::HashMap;
use std::net::{SocketAddr, ToSocketAddrs};
use std::time::Instant;

use laminar::{Packet, Socket, SocketEvent};
use protocol::GamePacket;
use simulation::{InboundPacket, NetworkTransport, PeerId, TransportError};

/// Laminar-backed transport with a `SocketAddr` ↔ `PeerId` map.
///
/// The socket is polled manually (`Socket::manual_poll`) from `send`/`recv`
/// instead of running a background `start_polling` thread: the adapter owns one
/// transport and calls it every tick, so an extra thread (and the channel
/// types it would force into this crate's dependency list) buys nothing.
pub struct LaminarTransport {
    socket: Socket,
    local_addr: SocketAddr,
    /// Sorted so `peers()` is stable and deterministic without a sort per call.
    peers: Vec<PeerId>,
    addr_to_peer: HashMap<SocketAddr, PeerId>,
    peer_to_addr: HashMap<PeerId, SocketAddr>,
    next_peer: PeerId,
}

impl LaminarTransport {
    /// Bind a UDP socket and take ownership of it.
    pub fn bind<A: ToSocketAddrs>(addresses: A) -> Result<Self, TransportError> {
        let socket = Socket::bind(addresses).map_err(io_error)?;
        let local_addr = socket.local_addr().map_err(io_error)?;

        Ok(Self {
            socket,
            local_addr,
            peers: Vec::new(),
            addr_to_peer: HashMap::new(),
            peer_to_addr: HashMap::new(),
            next_peer: 1,
        })
    }

    /// The local socket address. Never fails: it is captured at `bind` time.
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Return the `PeerId` for `addr`, allocating one on first contact.
    fn peer_for(&mut self, addr: SocketAddr) -> PeerId {
        if let Some(&peer) = self.addr_to_peer.get(&addr) {
            return peer;
        }

        let peer = self.next_peer;
        self.next_peer = self.next_peer.wrapping_add(1);
        self.addr_to_peer.insert(addr, peer);
        self.peer_to_addr.insert(peer, addr);

        // Keep `peers` sorted; a new peer is appended and re-sorted. Peer sets
        // are tiny (one per client), so this is cheaper than any smarter index.
        match self.peers.binary_search(&peer) {
            Ok(_) => {}
            Err(index) => self.peers.insert(index, peer),
        }

        peer
    }

    /// Forget a socket that disconnected or timed out (F-M4): the next
    /// `peers()` call must no longer list it.
    fn forget(&mut self, addr: SocketAddr) {
        if let Some(peer) = self.addr_to_peer.remove(&addr) {
            self.peer_to_addr.remove(&peer);
            self.peers.retain(|known| *known != peer);
        }
    }

    /// Process every queued socket event, returning the first decoded packet.
    ///
    /// Non-packet events are handled (peer removal) and skipped rather than
    /// ending the drain, so a disconnect queued before a packet is not lost.
    fn poll_events(&mut self) -> Option<InboundPacket> {
        self.socket.manual_poll(Instant::now());

        while let Some(event) = self.socket.recv() {
            match event {
                SocketEvent::Packet(packet) => {
                    let peer = self.peer_for(packet.addr());
                    if let Ok(decoded) = postcard::from_bytes::<GamePacket>(packet.payload()) {
                        return Some(InboundPacket {
                            peer,
                            packet: decoded,
                        });
                    }
                }
                SocketEvent::Disconnect(addr) | SocketEvent::Timeout(addr) => self.forget(addr),
                SocketEvent::Connect(_) => {}
            }
        }

        None
    }

    /// Encode once, enqueue one packet, then flush the UDP socket.
    fn enqueue(
        &mut self,
        addr: SocketAddr,
        packet: &GamePacket,
        bytes: &[u8],
    ) -> Result<(), TransportError> {
        let bytes = bytes.to_vec();
        let laminar_packet = if is_reliable(packet) {
            Packet::reliable_ordered(addr, bytes, None)
        } else {
            Packet::unreliable(addr, bytes)
        };
        self.socket.send(laminar_packet).map_err(io_error)
    }
}

impl NetworkTransport for LaminarTransport {
    fn send(&mut self, peer: PeerId, packet: &GamePacket) -> Result<(), TransportError> {
        let addr = *self
            .peer_to_addr
            .get(&peer)
            .ok_or(TransportError::Disconnected)?;
        let bytes = postcard::to_allocvec(packet).map_err(encode_error)?;

        self.enqueue(addr, packet, &bytes)?;
        self.socket.manual_poll(Instant::now());
        Ok(())
    }

    fn recv(&mut self) -> Option<InboundPacket> {
        self.poll_events()
    }

    fn peers(&self) -> &[PeerId] {
        &self.peers
    }

    fn broadcast(&mut self, packet: &GamePacket) -> Result<(), TransportError> {
        let bytes = postcard::to_allocvec(packet).map_err(encode_error)?;

        // Encode once; each addressed packet only clones the bytes.
        for index in 0..self.peers.len() {
            let peer = self.peers[index];
            let Some(&addr) = self.peer_to_addr.get(&peer) else {
                continue;
            };
            self.enqueue(addr, packet, &bytes)?;
        }
        self.socket.manual_poll(Instant::now());
        Ok(())
    }
}

/// Preserve the legacy reliability channels: state snapshots and inputs are
/// unreliable; handshake/event/ack packets are reliable-ordered.
fn is_reliable(packet: &GamePacket) -> bool {
    !matches!(
        packet,
        GamePacket::PlayerPos { .. } | GamePacket::PlayerInput { .. }
    )
}

fn io_error(error: laminar::ErrorKind) -> TransportError {
    TransportError::Io(error.to_string())
}

fn encode_error(error: postcard::Error) -> TransportError {
    TransportError::Io(error.to_string())
}
