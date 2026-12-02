// Task 6 (Box 6.5, M3/R5-A): the harness drives `ServerAdapter::tick_once`
// through the boxed `NetworkTransport`/`TimeSource` ports. The old
// `LoopbackTransport`/mpsc channel pairs, the harness-side `apply_input`/
// `apply_room_change`/`update` calls and the manual broadcast loops are gone;
// the adjacent `SharedLoopback` hub owns the queues, the peer set, the
// delivery log and the counters, and the adapter owns the authoritative tick.
use metroidvania_rust::network::world::handle_packet;
use metroidvania_rust::world::game::World;
use protocol::GamePacket;
use server_adapter::ServerAdapter;
use simulation::config::{Config, TICK_DT, TICK_HZ};
use simulation::maps::Map;
use simulation::{PeerId, PlayerHit, TimeSource};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::ports::ScriptedInput;
use crate::transport::{SERVER_PEER, SharedLoopback};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ClientHandle(pub u8);

pub struct VirtualClock {
    pub us: u64,
    pub anchor: Instant,
}

impl VirtualClock {
    pub fn new() -> Self {
        Self {
            us: 0,
            anchor: Instant::now(),
        }
    }

    pub fn now(&self) -> Instant {
        self.anchor + Duration::from_micros(self.us)
    }

    pub fn now_ms(&self) -> u64 {
        self.us / 1000
    }

    pub fn ticks(&self) -> u64 {
        // Assuming 60Hz: 1 tick = 1/60 sec = ~16667 microseconds
        self.us / 16667
    }

    pub fn advance(&mut self, ms: u64) {
        self.us += ms * 1000;
    }
}

impl Default for VirtualClock {
    fn default() -> Self {
        Self::new()
    }
}

/// The **only** `TimeSource` implementation the harness hands to an adapter
/// (F-minor/R4-m7).
///
/// `VirtualClock` stays a plain struct so the state-machine tests can keep using
/// it directly; `SharedClock` locks the same `Arc<Mutex<VirtualClock>>` the
/// harness holds, so `advance()` is visible to the boxed adapter.
pub struct SharedClock(pub Arc<Mutex<VirtualClock>>);

impl SharedClock {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(VirtualClock::new())))
    }

    pub fn advance(&self, ms: u64) {
        self.0.lock().expect("clock poisoned").advance(ms);
    }

    pub fn now(&self) -> Instant {
        self.0.lock().expect("clock poisoned").now()
    }
}

impl Default for SharedClock {
    fn default() -> Self {
        Self::new()
    }
}

impl TimeSource for SharedClock {
    fn now_ms(&self) -> u64 {
        self.0.lock().expect("clock poisoned").now_ms()
    }

    fn tick_dt(&self) -> f32 {
        TICK_DT
    }
}

/// Headless client wrapper for a single player.
pub struct TestClient {
    pub handle: ClientHandle,
    /// The hub peer this client's queues are keyed by (R5-A).
    pub peer: PeerId,
    pub world: World,
    /// The **server-assigned** id, a plain `u8` (R4-m5). Never `Option`.
    pub player_id: u8,
    /// Whether the join handshake completed. `connect_client` returns only a
    /// joined client, so this is `true` for every client the harness hands out.
    pub joined: bool,
    /// Scripted keys + sticky edges for this client.
    pub input: ScriptedInput,
    pub hold_right_frames: u32,
    pub hold_left_frames: u32,
    pub jump_queued: bool,
    pub shoot_queued: bool,
}

pub struct TestHarness {
    /// The authoritative server loop, driven through boxed ports.
    pub server: ServerAdapter,
    pub clients: Vec<TestClient>,
    /// Shared queues + counters + delivery log (Box 6.5).
    pub hub: SharedLoopback,
    /// The same clock the boxed adapter holds a `SharedClock` view of.
    pub clock: Arc<Mutex<VirtualClock>>,
    pub next_handle: u8,
    pub last_shots: Vec<(u8, f32)>,
    pub last_deaths: Vec<PlayerHit>,
    /// Number of client→server `PlayerDied` packets observed. Must stay 0:
    /// death is server-authoritative.
    pub client_death_reports: usize,
    pub last_broadcasts: Vec<(ClientHandle, u8, f32, f32)>,
    pub last_actions: Vec<(ClientHandle, String, f32)>,
    /// Cumulative shot count per player, accumulated from
    /// `ServerAdapter::last_output().bullet_spawns` (the adapter never stores
    /// `Bullet` objects — D6).
    pub total_shots: HashMap<u8, usize>,
    /// Cumulative client→server `RequestRoomChange` packets (hub counter).
    pub client_room_change_requests: usize,
    /// Cumulative `accepted: false` `RoomChangeResponse`s sent (hub counter).
    pub client_room_change_rejects: usize,
    /// Cumulative client→server `JoinRequest` packets (hub counter, R6-m4).
    pub client_join_requests: usize,
}

impl TestHarness {
    pub fn new() -> Self {
        let hub = SharedLoopback::new();
        let clock = Arc::new(Mutex::new(VirtualClock::new()));
        let server = ServerAdapter::new(
            Config::default(),
            hub.server(),
            Box::new(SharedClock(clock.clone())),
        );

        Self {
            server,
            clients: Vec::new(),
            hub,
            clock,
            next_handle: 0,
            last_shots: Vec::new(),
            last_deaths: Vec::new(),
            client_death_reports: 0,
            last_broadcasts: Vec::new(),
            last_actions: Vec::new(),
            total_shots: HashMap::new(),
            client_room_change_requests: 0,
            client_room_change_rejects: 0,
            client_join_requests: 0,
        }
    }

    fn player_id_for(&self, handle: ClientHandle) -> u8 {
        self.clients
            .iter()
            .find(|c| c.handle == handle)
            .map(|c| c.player_id)
            .unwrap_or(0)
    }

    /// Refresh the five hub-owned counters (R5-A).
    ///
    /// The fields stay plain `usize` caches so no scenario file changes an
    /// assertion; they are refreshed at the end of `tick`, `connect_client` and
    /// `inject_server_packet`.
    fn refresh_hub_counters(&mut self) {
        self.client_room_change_requests = self.hub.room_change_requests();
        self.client_room_change_rejects = self.hub.room_change_rejects();
        self.client_death_reports = self.hub.death_reports();
        self.client_join_requests = self.hub.join_requests();
    }

    /// Connect a client with a **real** join handshake (R5-A).
    ///
    /// The server assigns the id inside `tick_once`, so the returned client is
    /// already joined: no fabricated `JoinResponse`, no pre-spawn.
    pub fn connect_client(&mut self) -> ClientHandle {
        let handle = ClientHandle(self.next_handle);
        self.next_handle += 1;
        let peer = self.hub.alloc_peer();

        // 2. Handshake send through a temporary peer view.
        let mut handshake = self.hub.client(peer);
        handshake
            .send(SERVER_PEER, &GamePacket::JoinRequest)
            .expect("send JoinRequest");

        // 3–4. Tick until the adapter answers, polling before ticking again.
        let mut assigned_id = None;
        for _ in 0..TICK_HZ {
            self.server.tick_once().expect("server tick");
            while let Some(inbound) = handshake.recv() {
                if let GamePacket::JoinResponse { assigned_id: id } = inbound.packet {
                    assigned_id = Some(id);
                    break;
                }
            }
            if assigned_id.is_some() {
                break;
            }
        }
        let assigned_id = assigned_id.expect("join handshake did not complete");

        // 5. The client world starts at local tick 0; the handshake tick was
        //    the server's, and its `JoinResponse` was consumed above.
        let world = World::new(Map::new(), self.hub.client_io(peer), assigned_id);

        self.clients.push(TestClient {
            handle,
            peer,
            world,
            player_id: assigned_id,
            joined: true,
            input: ScriptedInput::new(),
            hold_right_frames: 0,
            hold_left_frames: 0,
            jump_queued: false,
            shoot_queued: false,
        });

        // 7. The join tick's `PlayerPos` deliveries must not leak into the next
        //    `tick`'s `last_broadcasts` (multiplayer.rs c7).
        let _ = self.hub.take_server_log();
        self.refresh_hub_counters();

        handle
    }

    /// Cumulative `RoomChangeResponse` packets delivered to this client
    /// (per-requester routing).
    pub fn room_change_responses(&self, handle: ClientHandle) -> usize {
        self.clients
            .iter()
            .find(|c| c.handle == handle)
            .map(|c| self.hub.room_change_responses(c.peer))
            .unwrap_or(0)
    }

    /// Cumulative client→server `JoinRequest` packets (R6-m4).
    pub fn join_requests(&self) -> usize {
        self.client_join_requests
    }

    pub fn tick(&mut self) {
        // Step 1: stage each client's scripted input (sticky edges live in
        // `ports::ScriptedInput`).
        for client in &mut self.clients {
            client
                .input
                .set_held(client.hold_left_frames > 0, client.hold_right_frames > 0);
            if client.jump_queued {
                client.input.press_jump();
            }
            if client.shoot_queued {
                client.input.press_shoot();
            }

            if client.hold_right_frames > 0 {
                client.hold_right_frames -= 1;
            }
            if client.hold_left_frames > 0 {
                client.hold_left_frames -= 1;
            }
            client.jump_queued = false;
            client.shoot_queued = false;
        }

        // Step 2: predict locally and send the real frame. `advance_local_input`
        // owns the `seq` increment, the ring-buffer push and the single `step`.
        for client in &mut self.clients {
            let intent = client.input.next_intent();
            let (frame, _output) = client.world.advance_local_input(intent);

            client.world.network.send(GamePacket::PlayerInput {
                id: client.player_id,
                move_left: frame.move_left,
                move_right: frame.move_right,
                jump: frame.jump,
                shoot: frame.shoot,
                seq: frame.seq,
            });

            if let Some(direction) = client.world.take_pending_room() {
                client.world.network.send(GamePacket::RequestRoomChange {
                    id: client.player_id,
                    direction,
                });
            }
        }

        // Step 3: one authoritative tick through the boxed ports. `tick_once`
        // absorbs the old drain, update and manual `PlayerDied`/`PlayerPos`/
        // `BulletSpawn` broadcast loops (R6-m2).
        self.server.tick_once().expect("server tick");

        // Step 4: read this tick's events from the adapter output (a `PlayerDied`
        // packet carries only the victim id, so the wire cannot report the
        // shooter).
        self.last_shots.clear();
        let output = self.server.last_output().clone();
        for spawn in &output.bullet_spawns {
            *self.total_shots.entry(spawn.owner_id).or_insert(0) += 1;
            self.last_shots.push((spawn.owner_id, spawn.dir));
        }
        self.last_deaths = output.player_hits.clone();

        // Step 5: rebuild `last_broadcasts` from the hub log drained after the
        // tick (only `take_server_log` resets it).
        self.last_broadcasts.clear();
        for (peer, packet) in self.hub.take_server_log() {
            if let GamePacket::PlayerPos { id, x, y, .. } = packet {
                if let Some(handle) = self
                    .clients
                    .iter()
                    .find(|client| client.peer == peer)
                    .map(|client| client.handle)
                {
                    self.last_broadcasts.push((handle, id, x, y));
                }
            }
        }

        // Step 6: each client drains server→client packets and reconciles.
        for client in &mut self.clients {
            while let Some(packet) = client.world.network.try_recv() {
                if matches!(&packet, GamePacket::JoinResponse { .. }) {
                    client.joined = true;
                }
                handle_packet(&mut client.world, packet);
            }
        }

        // Step 7: advance the virtual wall clock (17 ms per tick, as before).
        self.clock.lock().expect("clock poisoned").advance(17);
        self.refresh_hub_counters();
    }

    pub fn tick_n(&mut self, n: u32) {
        for _ in 0..n {
            self.tick();
        }
    }

    pub fn hold_right(&mut self, handle: ClientHandle, frames: u32) {
        if let Some(client) = self.clients.iter_mut().find(|c| c.handle == handle) {
            client.hold_right_frames = frames;
        }
    }

    pub fn hold_left(&mut self, handle: ClientHandle, frames: u32) {
        if let Some(client) = self.clients.iter_mut().find(|c| c.handle == handle) {
            client.hold_left_frames = frames;
        }
    }

    pub fn press_jump(&mut self, handle: ClientHandle) {
        if let Some(client) = self.clients.iter_mut().find(|c| c.handle == handle) {
            client.jump_queued = true;
        }
    }

    pub fn press_shoot(&mut self, handle: ClientHandle) {
        if let Some(client) = self.clients.iter_mut().find(|c| c.handle == handle) {
            client.shoot_queued = true;
        }
    }

    pub fn release_all(&mut self, handle: ClientHandle) {
        if let Some(client) = self.clients.iter_mut().find(|c| c.handle == handle) {
            client.hold_left_frames = 0;
            client.hold_right_frames = 0;
            client.jump_queued = false;
            client.shoot_queued = false;
        }
    }

    /// Stage the authoritative position through the adapter's `world_mut()` +
    /// `snapshot()`/`apply_snapshot()` hooks (R4-B2). The clone preserves the
    /// tick and every other player, so staging stays local.
    pub fn set_server_player_pos(&mut self, handle: ClientHandle, x: f32, y: f32) {
        let player_id = self.player_id_for(handle);
        let mut snapshot = self.server.world().snapshot();
        snapshot
            .players
            .iter_mut()
            .find(|player| player.id == player_id)
            .expect("player in snapshot")
            .pos = glam::Vec2::new(x, y);
        self.server.world_mut().apply_snapshot(&snapshot);
    }

    /// Room-only server teleport that preserves the player's current position;
    /// door validation is intentionally bypassed for test setup. Routed through
    /// `World::teleport_player` (the shim's `force_teleport` is gone).
    pub fn set_server_player_coords(&mut self, handle: ClientHandle, x: u8, y: u8) {
        let player_id = self.player_id_for(handle);
        let (px, py) = self.server_player_pos(handle);
        self.server
            .world_mut()
            .teleport_player(player_id, (x, y), glam::Vec2::new(px, py));
    }

    pub fn set_server_player_grounded(&mut self, handle: ClientHandle, grounded: bool) {
        let player_id = self.player_id_for(handle);
        let mut snapshot = self.server.world().snapshot();
        snapshot
            .players
            .iter_mut()
            .find(|player| player.id == player_id)
            .expect("player in snapshot")
            .grounded = grounded;
        self.server.world_mut().apply_snapshot(&snapshot);
    }

    /// Stage the predicted local body: clone/mutate/`apply_snapshot` inside the
    /// client `World` (Box 5.1 `stage_local`; no public `player` field anymore).
    pub fn set_client_player_pos(&mut self, handle: ClientHandle, x: f32, y: f32) {
        if let Some(client) = self.clients.iter_mut().find(|c| c.handle == handle) {
            client.world.stage_local(glam::Vec2::new(x, y));
        }
    }

    pub fn server_player_pos(&self, handle: ClientHandle) -> (f32, f32) {
        let player_id = self.player_id_for(handle);
        self.server
            .world()
            .snapshot()
            .players
            .iter()
            .find(|player| player.id == player_id)
            .map(|player| (player.pos.x, player.pos.y))
            .unwrap_or((0.0, 0.0))
    }

    pub fn server_player_coords(&self, handle: ClientHandle) -> (u8, u8) {
        let player_id = self.player_id_for(handle);
        self.server
            .world()
            .snapshot()
            .players
            .iter()
            .find(|player| player.id == player_id)
            .map(|player| player.room)
            .unwrap_or((0, 0))
    }

    pub fn client_player_pos(&self, handle: ClientHandle) -> (f32, f32) {
        if let Some(client) = self.clients.iter().find(|c| c.handle == handle) {
            client
                .world
                .snapshot()
                .players
                .first()
                .map(|player| (player.pos.x, player.pos.y))
                .unwrap_or((0.0, 0.0))
        } else {
            (0.0, 0.0)
        }
    }

    pub fn client_player_coords(&self, handle: ClientHandle) -> (u8, u8) {
        if let Some(client) = self.clients.iter().find(|c| c.handle == handle) {
            client.world.snapshot_room()
        } else {
            (0, 0)
        }
    }

    /// The assigned local player id (`u8`, never `Option`; Box 5.1/R4-m5).
    pub fn client_player_id(&self, handle: ClientHandle) -> u8 {
        self.client(handle).player_id
    }

    /// The hub peer for a client (R5-A).
    pub fn client_peer(&self, handle: ClientHandle) -> PeerId {
        self.client(handle).peer
    }

    /// Whether the join handshake completed (R4-m5/R6-m1).
    pub fn client_joined(&self, handle: ClientHandle) -> bool {
        self.client(handle).joined
    }

    pub fn server_bullet_count(&self, handle: ClientHandle) -> usize {
        let player_id = self.player_id_for(handle);
        self.total_shots.get(&player_id).copied().unwrap_or(0)
    }

    pub fn client_bullet_count(&self, handle: ClientHandle) -> usize {
        if let Some(client) = self.clients.iter().find(|c| c.handle == handle) {
            client.world.snapshot().bullets.len()
        } else {
            0
        }
    }

    /// Return a reference to the client with the given handle.
    pub fn client(&self, handle: ClientHandle) -> &TestClient {
        self.clients
            .iter()
            .find(|c| c.handle == handle)
            .expect("client not found")
    }

    /// Return a mutable reference to the client with the given handle.
    pub fn client_mut(&mut self, handle: ClientHandle) -> &mut TestClient {
        self.clients
            .iter_mut()
            .find(|c| c.handle == handle)
            .expect("client not found")
    }

    /// Inject a server-to-client packet directly through the hub (R5-A).
    pub fn inject_server_packet(&mut self, handle: ClientHandle, packet: GamePacket) {
        let peer = self.client(handle).peer;
        self.hub.inject_server_packet(peer, packet);
        self.refresh_hub_counters();
    }

    /// Send a packet through a client's transport, as if the client emitted it.
    pub fn inject_client_packet(&mut self, handle: ClientHandle, packet: GamePacket) {
        let peer = self.client(handle).peer;
        self.hub.inject_client_packet(peer, packet);
    }

    /// Disconnect a client through the adapter's single authoritative drop path
    /// (F-M4/R4-M4): remove the player, reset the latch and broadcast exactly one
    /// `Leave { id }` to the remaining peers. Idempotent.
    pub fn disconnect_client(&mut self, handle: ClientHandle) {
        let idx = self
            .clients
            .iter()
            .position(|c| c.handle == handle)
            .expect("client to disconnect not found");

        let peer = self.clients[idx].peer;
        self.server.disconnect(peer);
        self.hub.disconnect(peer);

        self.clients.remove(idx);
        self.refresh_hub_counters();
    }

    pub fn advance_clock(&mut self, ms: u64) {
        self.clock.lock().expect("clock poisoned").advance(ms);
    }

    pub fn clock_now(&self) -> Instant {
        self.clock.lock().expect("clock poisoned").now()
    }
}

impl Default for TestHarness {
    fn default() -> Self {
        Self::new()
    }
}
