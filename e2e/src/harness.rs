// Task 4 (Box 4.1, R6-M1/R7-m1): this file-level name stays the *client*
// `game` type for as long as the client prediction block below calls `game`'s
// `Player::update`. The server shim call site names the `simulation` type
// fully qualified, and the prediction block names `GamePlayerInput`, so no
// local `use` shadows either one. Box 5.1 deletes the alias with that block.
use game::entities::player::PlayerInput as GamePlayerInput;
use game::maps::Map;
use metroidvania_rust::network::prediction;
use metroidvania_rust::network::world::handle_packet;
use metroidvania_rust::world::game::World;
use metroidvania_rust::world::lib::request_room_change;
use metroidvania_server::{PlayerHitInfo, ServerWorld};
use protocol::GamePacket;
use simulation::config::TICK_HZ;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::transport::LoopbackTransport;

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

/// Headless client wrapper for a single player.
pub struct TestClient {
    pub handle: ClientHandle,
    pub world: World,
    pub player_id: u8,
    pub hold_right_frames: u32,
    pub hold_left_frames: u32,
    pub jump_queued: bool,
    pub shoot_queued: bool,
}

pub struct TestHarness {
    pub server: ServerWorld,
    pub clients: Vec<TestClient>,
    pub clock: VirtualClock,
    pub from_clients: Vec<mpsc::Receiver<Vec<u8>>>,
    pub to_clients: Vec<mpsc::Sender<Vec<u8>>>,
    pub next_handle: u8,
    pub next_player_id: u8,
    pub last_shots: Vec<(u8, f32)>,
    pub last_deaths: Vec<PlayerHitInfo>,
    /// Number of client→server `PlayerDied` packets observed. Must stay 0:
    /// death is server-authoritative.
    pub client_death_reports: usize,
    pub last_broadcasts: Vec<(ClientHandle, u8, f32, f32)>,
    pub last_actions: Vec<(ClientHandle, String, f32)>,
    /// Cumulative shot count per player (incremented each tick from
    /// server.world.update's return value).  Used by server_bullet_count
    /// because the server never stores Bullet objects (D6).
    pub total_shots: std::collections::HashMap<u8, usize>,
    /// Cumulative client→server `RequestRoomChange` packets observed in Step 3.
    pub client_room_change_requests: usize,
    /// Cumulative `accepted: false` `RoomChangeResponse`s sent. Must stay 0 for
    /// the deterministic walk-in test.
    pub client_room_change_rejects: usize,
    /// Cumulative `RoomChangeResponse` packets delivered per client (proves
    /// per-requester routing, not a broadcast).
    room_change_response_counts: std::collections::HashMap<ClientHandle, usize>,
}

impl TestHarness {
    pub fn new() -> Self {
        Self {
            server: ServerWorld::new(),
            clients: Vec::new(),
            clock: VirtualClock::new(),
            from_clients: Vec::new(),
            to_clients: Vec::new(),
            next_handle: 0,
            next_player_id: 1,
            last_shots: Vec::new(),
            last_deaths: Vec::new(),
            client_death_reports: 0,
            last_broadcasts: Vec::new(),
            last_actions: Vec::new(),
            total_shots: std::collections::HashMap::new(),
            client_room_change_requests: 0,
            client_room_change_rejects: 0,
            room_change_response_counts: std::collections::HashMap::new(),
        }
    }

    fn player_id_for(&self, handle: ClientHandle) -> u8 {
        self.clients
            .iter()
            .find(|c| c.handle == handle)
            .map(|c| c.player_id)
            .unwrap_or(0)
    }

    pub fn connect_client(&mut self) -> ClientHandle {
        let handle = ClientHandle(self.next_handle);
        self.next_handle += 1;
        let player_id = self.next_player_id;
        self.next_player_id += 1;

        let (tx_to_server, rx_server_side) = mpsc::channel();
        let (tx_to_client, rx_client_side) = mpsc::channel();

        let loopback = LoopbackTransport {
            rx: rx_client_side,
            tx: tx_to_server,
        };

        let world_data = Map::new();
        let world = World::new(world_data, Box::new(loopback));

        self.server.spawn(player_id);

        let response = GamePacket::JoinResponse {
            assigned_id: player_id,
        };
        let bytes = postcard::to_allocvec(&response).expect("serialize JoinResponse");
        let _ = tx_to_client.send(bytes);
        // Note: Don't call handle_packet here — the client will process it during the first tick.

        let client = TestClient {
            handle,
            world,
            player_id,
            hold_right_frames: 0,
            hold_left_frames: 0,
            jump_queued: false,
            shoot_queued: false,
        };

        self.clients.push(client);
        self.from_clients.push(rx_server_side);
        self.to_clients.push(tx_to_client);
        self.room_change_response_counts.insert(handle, 0);

        handle
    }

    /// Cumulative `RoomChangeResponse` packets delivered to this client.
    pub fn room_change_responses(&self, handle: ClientHandle) -> usize {
        self.room_change_response_counts
            .get(&handle)
            .copied()
            .unwrap_or(0)
    }

    pub fn tick(&mut self) {
        let tick_dt = 1.0 / TICK_HZ as f32;
        self.last_deaths.clear();

        // Step 1: Apply queued inputs.
        for client in &mut self.clients {
            client.world.move_left = client.hold_left_frames > 0;
            client.world.move_right = client.hold_right_frames > 0;
            client.world.pressed_jump = client.jump_queued;
            client.world.pressed_shoot = client.shoot_queued;

            if client.hold_right_frames > 0 {
                client.hold_right_frames -= 1;
            }
            if client.hold_left_frames > 0 {
                client.hold_left_frames -= 1;
            }
            client.jump_queued = false;
            client.shoot_queued = false;
        }

        // Step 2: Build and send PlayerInput from each client via PacketIO.
        for client in &mut self.clients {
            let (jump, js) =
                prediction::advance_sticky(client.world.jump_sticky, client.world.pressed_jump);
            let (shoot, ss) =
                prediction::advance_sticky(client.world.shoot_sticky, client.world.pressed_shoot);
            client.world.jump_sticky = js;
            client.world.shoot_sticky = ss;

            let seq = client.world.input_seq.wrapping_add(1);
            client.world.input_seq = seq;

            let input = GamePacket::PlayerInput {
                id: client.player_id,
                move_left: client.world.move_left,
                move_right: client.world.move_right,
                jump,
                shoot,
                seq,
            };

            client.world.input_buffer.push(prediction::InputEntry {
                seq,
                move_left: client.world.move_left,
                move_right: client.world.move_right,
                jump,
            });

            client.world.network.send(input);
        }

        // Step 3: Drain client→server channels, feed server.apply_input and
        // handle room-change requests per requester (`i` indexes the paired
        // `to_clients`, so a response goes back to that client only).
        for (i, rx) in self.from_clients.iter().enumerate() {
            while let Ok(bytes) = rx.try_recv() {
                match postcard::from_bytes::<GamePacket>(&bytes) {
                    Ok(GamePacket::PlayerInput {
                        id,
                        move_left,
                        move_right,
                        jump,
                        shoot,
                        seq,
                    }) => {
                        // Box 4.1 (R7-m1): the shim takes the `simulation`
                        // type, spelled fully qualified so the file-level
                        // `GamePlayerInput` alias keeps its single client use.
                        self.server.apply_input(
                            id,
                            simulation::entities::player::PlayerInput {
                                move_left,
                                move_right,
                                jump,
                                shoot,
                            },
                            seq,
                        );
                    }
                    Ok(GamePacket::RequestRoomChange { direction, .. }) => {
                        // Resolve the requester from the client index, like the
                        // real server resolves from `addrs.get(&addr)`; the
                        // packet id is not trusted.
                        let player_id = self.clients[i].player_id;
                        self.client_room_change_requests += 1;

                        if let Some(info) = self.server.apply_room_change(player_id, direction) {
                            let response = GamePacket::RoomChangeResponse {
                                accepted: info.accepted,
                                level_x: info.room.0,
                                level_y: info.room.1,
                                x: info.pos.0,
                                y: info.pos.1,
                            };
                            let handle = self.clients[i].handle;
                            *self.room_change_response_counts.entry(handle).or_insert(0) += 1;
                            if !info.accepted {
                                self.client_room_change_rejects += 1;
                            }
                            if let Ok(bytes) = postcard::to_allocvec(&response) {
                                let _ = self.to_clients[i].send(bytes);
                            }
                        }
                    }
                    Ok(GamePacket::PlayerDied { .. }) => {
                        // Must stay 0: death is server-authoritative.
                        self.client_death_reports += 1;
                    }
                    _ => {}
                }
            }
        }

        // Step 4: Server update.
        let (shots, deaths) = self.server.update(tick_dt);
        // Accumulate shot counts (server never stores Bullet objects — D6).
        self.last_shots.clear();
        for shot in &shots {
            *self.total_shots.entry(shot.owner_id).or_insert(0) += 1;
            self.last_shots.push((shot.owner_id, shot.dir));
        }
        self.last_deaths.extend(deaths.iter().copied());

        // Step 4b: Broadcast PlayerDied to ALL clients (mirrors the server's
        // mandated tick order: update → PlayerDied → PlayerPos → BulletSpawn).
        // This must precede Step 5/6: the victim's `respawn_local` clears
        // `remote_bullets` via `load_current_level`, so the same tick's
        // BulletSpawn has to arrive afterwards (pinned by bullet_spawn.rs).
        for hit in &self.last_deaths {
            let packet = GamePacket::PlayerDied { id: hit.victim_id };
            let bytes = postcard::to_allocvec(&packet).expect("serialize PlayerDied");
            for tx in &self.to_clients {
                let _ = tx.send(bytes.clone());
            }
        }

        // Step 5: Broadcast PlayerPos to ALL clients.
        // Box 4.1 (M2): a snapshot is the only read path — `players()`,
        // `coords()` and `max_seq()` are deleted from the shim.
        self.last_broadcasts.clear();
        let snapshots: Vec<(u8, f32, f32, f32, u8, u8, u16)> = self
            .server
            .snapshot()
            .players
            .iter()
            .map(|player| {
                (
                    player.id,
                    player.pos.x,
                    player.pos.y,
                    player.dir,
                    player.room.0,
                    player.room.1,
                    player.last_input_seq,
                )
            })
            .collect();

        for (c_idx, tx) in self.to_clients.iter().enumerate() {
            let handle = self.clients[c_idx].handle;
            for &(pid, px, py, pdir, lx, ly, last_seq) in &snapshots {
                let packet = GamePacket::PlayerPos {
                    id: pid,
                    x: px,
                    y: py,
                    dir: pdir,
                    level_x: lx,
                    level_y: ly,
                    last_seq,
                    server_tick: self.clock.ticks(),
                    server_time_ms: self.clock.now_ms(),
                };
                let bytes = postcard::to_allocvec(&packet).expect("serialize PlayerPos");
                let _ = tx.send(bytes);
                self.last_broadcasts.push((handle, pid, px, py));
            }
        }

        // Step 6: Broadcast BulletSpawn to ALL clients (including shooter) via reliable_ordered.
        for shot in &shots {
            let packet = GamePacket::BulletSpawn {
                bullet_id: shot.bullet_id,
                x: shot.x,
                y: shot.y,
                dir: shot.dir,
                owner_id: shot.owner_id,
                seq: shot.seq,
            };
            let bytes = postcard::to_allocvec(&packet).expect("serialize BulletSpawn");
            for tx in &self.to_clients {
                let _ = tx.send(bytes.clone());
            }
        }

        // Step 7: Each client drains server→client channel, runs local
        // prediction, and cleans up bullets.
        // Order: reconcile → predict → transitions (matches plan spec).
        for client in &mut self.clients {
            // --- 7a: receive server packets (reconciliation) ---
            while let Some(packet) = client.world.network.try_recv() {
                handle_packet(&mut client.world, packet);
            }

            // --- 7b: local prediction ---
            let coords = client.world.current_coords;
            {
                let maybe_level = client
                    .world
                    .levels_matrix
                    .get(coords.1)
                    .and_then(|row| row.get(coords.0));
                if let Some(level) = maybe_level {
                    // Box 4.1 (R7-m1): this block still calls `game`'s
                    // `Player::update`, so it names the `game` type through the
                    // file-level alias. Box 5.1 deletes the block and the alias.
                    let local_input = GamePlayerInput {
                        move_left: client.world.move_left,
                        move_right: client.world.move_right,
                        jump: client.world.pressed_jump,
                        shoot: false,
                    };

                    client.world.player.update(tick_dt, level, &local_input);

                    // NOTE: Local bullet spawn on pressed_shoot is REMOVED (Phase 2e).
                    // Bullets are now spawned only when BulletSpawn packet arrives from server.

                    // Update own bullets (physics + wall collision).
                    for bullet in &mut client.world.bullets {
                        bullet.update(tick_dt, level);
                    }
                    for bullet in &mut client.world.remote_bullets {
                        bullet.update(tick_dt, level);
                    }
                }
                // else: bogus coords — skip prediction.
            }

            // --- 7c: room-change detection (predicted body → one request) ---
            request_room_change(&mut client.world);

            // --- 7d: cleanup ---
            client.world.bullets.retain(|b| b.active);
            client.world.remote_bullets.retain(|b| b.active);
        }

        // Step 8: Advance clock.
        self.clock.advance(17);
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

    /// Stage the authoritative position (Box 4.1, F-B2/R7-n1): `players_mut`
    /// is deleted, so the only legal write path is clone the snapshot, mutate
    /// one player and `apply_snapshot`. The clone preserves the tick and every
    /// other player, so staging stays local.
    pub fn set_server_player_pos(&mut self, handle: ClientHandle, x: f32, y: f32) {
        let player_id = self.player_id_for(handle);
        let mut snapshot = self.server.snapshot();
        snapshot
            .players
            .iter_mut()
            .find(|player| player.id == player_id)
            .expect("player in snapshot")
            .pos = glam::Vec2::new(x, y);
        self.server.apply_snapshot(&snapshot);
    }

    /// Room-only server teleport (`force_teleport`) that preserves the player's
    /// current position; replaces the old client-claimed-coords `apply_input`
    /// abuse. Door validation is intentionally bypassed for test setup.
    pub fn set_server_player_coords(&mut self, handle: ClientHandle, x: u8, y: u8) {
        let player_id = self.player_id_for(handle);
        let (px, py) = self.server_player_pos(handle);
        self.server.force_teleport(player_id, (x, y), (px, py));
    }

    pub fn set_server_player_grounded(&mut self, handle: ClientHandle, grounded: bool) {
        let player_id = self.player_id_for(handle);
        let mut snapshot = self.server.snapshot();
        snapshot
            .players
            .iter_mut()
            .find(|player| player.id == player_id)
            .expect("player in snapshot")
            .grounded = grounded;
        self.server.apply_snapshot(&snapshot);
    }

    pub fn set_client_player_pos(&mut self, handle: ClientHandle, x: f32, y: f32) {
        if let Some(client) = self.clients.iter_mut().find(|c| c.handle == handle) {
            client.world.player.pos = glam::Vec2::new(x, y);
        }
    }

    pub fn server_player_pos(&self, handle: ClientHandle) -> (f32, f32) {
        let player_id = self.player_id_for(handle);
        self.server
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
            .snapshot()
            .players
            .iter()
            .find(|player| player.id == player_id)
            .map(|player| player.room)
            .unwrap_or((0, 0))
    }

    pub fn client_player_pos(&self, handle: ClientHandle) -> (f32, f32) {
        if let Some(client) = self.clients.iter().find(|c| c.handle == handle) {
            (client.world.player.pos.x, client.world.player.pos.y)
        } else {
            (0.0, 0.0)
        }
    }

    pub fn client_player_coords(&self, handle: ClientHandle) -> (u8, u8) {
        if let Some(client) = self.clients.iter().find(|c| c.handle == handle) {
            (
                client.world.current_coords.0 as u8,
                client.world.current_coords.1 as u8,
            )
        } else {
            (0, 0)
        }
    }

    pub fn server_bullet_count(&self, handle: ClientHandle) -> usize {
        let player_id = self.player_id_for(handle);
        self.total_shots.get(&player_id).copied().unwrap_or(0)
    }

    pub fn client_bullet_count(&self, handle: ClientHandle) -> usize {
        if let Some(client) = self.clients.iter().find(|c| c.handle == handle) {
            client.world.bullets.len()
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

    /// Inject a server-to-client packet directly into a client's receive channel.
    /// Useful for testing server-originated packets like BulletSpawn, etc.
    pub fn inject_server_packet(&mut self, handle: ClientHandle, packet: GamePacket) {
        let idx = self
            .clients
            .iter()
            .position(|c| c.handle == handle)
            .expect("client not found");
        let bytes = postcard::to_allocvec(&packet).expect("serialize packet");
        let _ = self.to_clients[idx].send(bytes);
    }

    /// Disconnect a client: remove from server, broadcast Leave to remaining
    /// clients, and drop channels. Panics if handle is not found.
    pub fn disconnect_client(&mut self, handle: ClientHandle) {
        let player_id = self.player_id_for(handle);

        // Find the client index.
        let idx = self
            .clients
            .iter()
            .position(|c| c.handle == handle)
            .expect("client to disconnect not found");

        // Remove from server world.
        self.server.remove(player_id);

        // Broadcast Leave to all remaining clients.
        for (i, _client) in self.clients.iter().enumerate() {
            if i == idx {
                continue;
            }
            let packet = GamePacket::Leave { id: player_id };
            if let Ok(bytes) = postcard::to_allocvec(&packet) {
                let _ = self.to_clients[i].send(bytes);
            }
        }

        // Remove the client and its channels.
        self.clients.remove(idx);
        self.from_clients.remove(idx);
        self.to_clients.remove(idx);
        self.room_change_response_counts.remove(&handle);
    }

    pub fn advance_clock(&mut self, ms: u64) {
        self.clock.advance(ms);
    }

    pub fn clock_now(&self) -> Instant {
        self.clock.now()
    }
}

impl Default for TestHarness {
    fn default() -> Self {
        Self::new()
    }
}
