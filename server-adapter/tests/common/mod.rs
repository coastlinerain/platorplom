//! Shared test doubles for the `server-adapter` Task 6 RED tests.
//!
//! This file is **not** an integration-test target (`tests/common/` is only
//! reachable through `mod common;`), so `adapter.rs` and `time_source.rs` can
//! share the scripted transport and the staging helpers.
//!
//! Every recorded packet is stored as `postcard` bytes, exactly like the
//! production transport: `GamePacket` does not derive `Clone` at this task
//! boundary (it gains it in Box 7.4), and re-encoding keeps this mock on the
//! same serialization path as `LaminarTransport`.

#![allow(dead_code)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use glam::Vec2;
use protocol::GamePacket;
use server_adapter::ServerAdapter;
use simulation::config::{Config, PlayerId, TICK_DT};
use simulation::{
    InboundPacket, NetworkTransport, PeerId, PlayerSnapshot, TimeSource, TransportError,
};

/// One outbound call, in call order. `Send` = a targeted
/// `NetworkTransport::send`, `Broadcast` = `NetworkTransport::broadcast`.
#[derive(Debug)]
pub enum Op {
    Send(PeerId, Vec<u8>),
    Broadcast(Vec<u8>),
}

impl Op {
    /// Decode the recorded packet (the mock stores wire bytes, not a copy).
    pub fn decode(&self) -> GamePacket {
        let bytes = match self {
            Op::Send(_, bytes) | Op::Broadcast(bytes) => bytes,
        };
        postcard::from_bytes(bytes).expect("recorded packet is valid postcard")
    }

    /// The addressed peer, or `None` for a broadcast.
    pub fn peer(&self) -> Option<PeerId> {
        match self {
            Op::Send(peer, _) => Some(*peer),
            Op::Broadcast(_) => None,
        }
    }
}

/// Everything the adapter can observe from the transport.
#[derive(Debug, Default)]
pub struct MockState {
    /// What `NetworkTransport::peers()` reports for the next call.
    pub peers: Vec<PeerId>,
    /// Scripted inbound packets, drained in FIFO order by `recv`.
    pub inbound: VecDeque<InboundPacket>,
    /// Every outbound call, in call order.
    pub ops: Vec<Op>,
    /// When true, `send`/`broadcast` report `TransportError::Closed`.
    pub closed: bool,
}

/// Handle kept by the test after the transport itself is boxed into the adapter.
pub type Shared = Arc<Mutex<MockState>>;

/// Scripted `NetworkTransport`. The adapter owns one; the test keeps `state`.
#[derive(Default)]
pub struct MockTransport {
    state: Shared,
}

impl MockTransport {
    /// Returns the transport (to box) plus the handle the test reads.
    pub fn new() -> (Self, Shared) {
        let state = Arc::new(Mutex::new(MockState::default()));
        (
            Self {
                state: Arc::clone(&state),
            },
            state,
        )
    }
}

/// Lock the scripted state, panicking with a clear message on poisoning.
fn lock(state: &Shared) -> MutexGuard<'_, MockState> {
    state.lock().expect("mock transport state is not poisoned")
}

impl NetworkTransport for MockTransport {
    fn send(&mut self, peer: PeerId, packet: &GamePacket) -> Result<(), TransportError> {
        let bytes = postcard::to_allocvec(packet).expect("test packet encodes");
        let mut state = lock(&self.state);
        if state.closed {
            return Err(TransportError::Closed);
        }
        state.ops.push(Op::Send(peer, bytes));
        Ok(())
    }

    fn recv(&mut self) -> Option<InboundPacket> {
        lock(&self.state).inbound.pop_front()
    }

    fn peers(&self) -> &[PeerId] {
        // `NetworkTransport::peers` returns a borrow, but the scripted peer set
        // lives behind a `Mutex` because the test mutates it between ticks (the
        // peer-disappearance scenario). A lock guard cannot be returned, so the
        // mock leaks one small copy per call; a scripted test makes a handful of
        // calls, and `peers()` always reflects the current script.
        Box::leak(lock(&self.state).peers.clone().into_boxed_slice())
    }

    fn broadcast(&mut self, packet: &GamePacket) -> Result<(), TransportError> {
        let bytes = postcard::to_allocvec(packet).expect("test packet encodes");
        let mut state = lock(&self.state);
        if state.closed {
            return Err(TransportError::Closed);
        }
        state.ops.push(Op::Broadcast(bytes));
        Ok(())
    }
}

/// A clock whose wall time never moves on its own (AC-27).
pub struct FixedClock(pub u64);

impl TimeSource for FixedClock {
    fn now_ms(&self) -> u64 {
        self.0
    }

    fn tick_dt(&self) -> f32 {
        TICK_DT
    }
}

/// `ServerAdapter` over a scripted transport. Returns the state handle.
pub fn new_adapter(clock: Box<dyn TimeSource>) -> (ServerAdapter, Shared) {
    let (transport, state) = MockTransport::new();
    let adapter = ServerAdapter::new(Config::default(), Box::new(transport), clock);
    (adapter, state)
}

/// Replace the set `peers()` reports (used to simulate a socket time-out).
pub fn set_peers(state: &Shared, peers: &[PeerId]) {
    lock(state).peers = peers.to_vec();
}

/// Queue one inbound packet from `peer`.
pub fn push_inbound(state: &Shared, peer: PeerId, packet: GamePacket) {
    lock(state)
        .inbound
        .push_back(InboundPacket { peer, packet });
}

/// Make every outbound call report `TransportError::Closed`.
pub fn close_transport(state: &Shared) {
    lock(state).closed = true;
}

/// Take (and clear) every outbound call since the last read.
pub fn ops(state: &Shared) -> Vec<Op> {
    std::mem::take(&mut lock(state).ops)
}

/// Drain and drop outbound traffic (used between scripted ticks).
pub fn clear_ops(state: &Shared) {
    lock(state).ops.clear();
}

/// Register `peers` and send one `JoinRequest` from each, then run one tick.
///
/// Returns the server-assigned `PlayerId` per peer, in `peers` order, read back
/// from the `JoinResponse { assigned_id }` packets the adapter sent.
pub fn join_peers(adapter: &mut ServerAdapter, state: &Shared, peers: &[PeerId]) -> Vec<PlayerId> {
    set_peers(state, peers);
    for &peer in peers {
        push_inbound(state, peer, GamePacket::JoinRequest);
    }
    adapter.tick_once().expect("join tick");

    let mut assigned: Vec<(PeerId, PlayerId)> = Vec::new();
    for op in ops(state) {
        if !matches!(op, Op::Send(..)) {
            continue;
        }
        if let GamePacket::JoinResponse { assigned_id } = op.decode() {
            let peer = op.peer().expect("JoinResponse is a targeted send");
            assigned.push((peer, assigned_id));
        }
    }

    peers
        .iter()
        .map(|&peer| {
            assigned
                .iter()
                .find(|(assigned_peer, _)| *assigned_peer == peer)
                .map(|(_, id)| *id)
                .unwrap_or_else(|| panic!("peer {peer} received no JoinResponse"))
        })
        .collect()
}

/// Stage one player through the only write path: clone the snapshot, mutate
/// that player, `apply_snapshot`.
pub fn stage(
    adapter: &mut ServerAdapter,
    id: PlayerId,
    room: (u8, u8),
    pos: (f32, f32),
    dir: f32,
    grounded: bool,
) {
    let mut snapshot = adapter.world().snapshot();
    let player = snapshot
        .players
        .iter_mut()
        .find(|player| player.id == id)
        .expect("staged player is in the snapshot");
    player.room = room;
    player.pos = Vec2::new(pos.0, pos.1);
    player.vel = Vec2::ZERO;
    player.dir = dir;
    player.grounded = grounded;
    adapter.world_mut().apply_snapshot(&snapshot);
}

/// One player's snapshot entry, cloned so the assertion owns the value.
pub fn player(adapter: &ServerAdapter, id: PlayerId) -> PlayerSnapshot {
    adapter
        .world()
        .snapshot()
        .players
        .into_iter()
        .find(|player| player.id == id)
        .unwrap_or_else(|| panic!("player {id} is not in the snapshot"))
}

/// The identical input script both clock adapters replay in
/// `time_source.rs::fake_and_real_clock_identical_snapshot`.
///
/// Two joins, one staged shooter, then thirty ticks of held movement and
/// periodic jump/shoot edges. Nothing here reads time, so the two snapshots
/// must be equal.
pub fn drive_clock_parity_script(adapter: &mut ServerAdapter, state: &Shared) {
    let ids = join_peers(adapter, state, &[10, 20]);
    stage(adapter, ids[0], (0, 0), (100.0, 200.0), 1.0, true);

    for seq in 0..30u16 {
        push_inbound(
            state,
            10,
            GamePacket::PlayerInput {
                id: ids[0],
                move_left: false,
                move_right: true,
                jump: seq % 5 == 0,
                shoot: seq % 7 == 0,
                seq,
            },
        );
        push_inbound(
            state,
            20,
            GamePacket::PlayerInput {
                id: ids[1],
                move_left: seq % 3 == 0,
                move_right: false,
                jump: false,
                shoot: false,
                seq,
            },
        );
        adapter.tick_once().expect("script tick");
        clear_ops(state);
    }
}
