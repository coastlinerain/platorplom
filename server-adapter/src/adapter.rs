//! `ServerAdapter` — the authoritative tick loop and packet mapping (Box 6.4).
//!
//! `tick_once` is the only state-advancing entry point: it drains inbound
//! packets, drops vanished peers, builds one [`simulation::InputFrame`] per
//! spawned player, calls [`simulation::step`] exactly once and emits the
//! post-tick packet batch in the pinned order. It never sleeps and never reads
//! the wall clock for pacing; `run` owns that.

use std::collections::{BTreeMap, BTreeSet};

use protocol::GamePacket;
use simulation::config::{Config, PlayerId};
use simulation::entities::player::PlayerInput;
use simulation::{
    InboundPacket, NetworkTransport, PeerId, SimulationOutput, TimeSource, TransportError, World,
    step,
};

use crate::accumulator::InputAccumulator;
use crate::packet_log::log_packet;

/// The server authority loop over the four adapter ports.
pub struct ServerAdapter {
    world: World,
    transport: Box<dyn NetworkTransport>,
    clock: Box<dyn TimeSource>,
    inputs: InputAccumulator,
    /// Ordered so peer bookkeeping and the disappearance scan are deterministic.
    peer_players: BTreeMap<PeerId, PlayerId>,
    /// The peer that sent the last door request for this player, consumed when
    /// `step` answers it with a `RoomChangeResponse`.
    room_requesters: BTreeMap<PlayerId, PeerId>,
    next_player_id: PlayerId,
    last_output: SimulationOutput,
    /// Players dropped this tick, so a `Leave` packet plus the same peer
    /// vanishing in one tick announces once.
    removed: BTreeSet<PlayerId>,
}

impl ServerAdapter {
    pub fn new(
        config: Config,
        transport: Box<dyn NetworkTransport>,
        clock: Box<dyn TimeSource>,
    ) -> Self {
        Self {
            world: World::new(config),
            transport,
            clock,
            inputs: InputAccumulator::new(),
            peer_players: BTreeMap::new(),
            room_requesters: BTreeMap::new(),
            next_player_id: 1,
            last_output: empty_output(),
            removed: BTreeSet::new(),
        }
    }

    /// Run the tick loop forever, pacing to `TimeSource::tick_dt`. Exits the
    /// process when the transport reports an error (e.g. `Closed`).
    pub fn run(mut self) -> ! {
        let period = std::time::Duration::from_secs_f32(self.clock.tick_dt().max(f32::EPSILON));
        let mut next_tick = std::time::Instant::now() + period;

        loop {
            if let Err(error) = self.tick_once() {
                eprintln!("server adapter stopped: {error}");
                std::process::exit(1);
            }

            if let Some(remaining) = next_tick.checked_duration_since(std::time::Instant::now()) {
                std::thread::sleep(remaining);
            }
            next_tick += period;
        }
    }

    /// One tick: drain packets, drop vanished peers, latch, `step`, emit.
    /// Never sleeps and never advances or paces on a clock.
    pub fn tick_once(&mut self) -> Result<(), TransportError> {
        self.removed.clear();

        // 1. Apply every inbound packet.
        while let Some(inbound) = self.transport.recv() {
            self.handle_inbound(inbound)?;
        }

        // 2. A known peer missing from `peers()` had its socket time out (F-M4):
        //    take the same drop path as an inbound `Leave`.
        let vanished: Vec<PeerId> = self
            .peer_players
            .keys()
            .copied()
            .filter(|peer| !self.transport.peers().contains(peer))
            .collect();
        for peer in vanished {
            self.drop_peer(peer);
        }

        // 3. One frame per spawned player (ascending id), then exactly one step.
        let player_ids: Vec<PlayerId> = self
            .world
            .snapshot()
            .players
            .iter()
            .map(|player| player.id)
            .collect();

        let mut frames = Vec::with_capacity(player_ids.len());
        for player_id in player_ids {
            let seq = self.inputs.max_seq(player_id);
            frames.push(self.inputs.consume(player_id, seq));
        }

        let output = step(&mut self.world, &frames);

        // A death drops the victim's held input, matching the legacy respawn.
        for victim in &output.respawns {
            self.inputs.reset(*victim);
        }
        self.last_output = output;

        // 4. Emit in the load-bearing order: deaths, room answers, positions,
        //    bullet spawns.
        self.emit()
    }

    /// Drop one peer exactly as a vanished peer is dropped: remove the player,
    /// reset the latch and send `Leave { id }` to the remaining peers.
    /// Idempotent; the e2e `disconnect_client` routes through this (R4-M4).
    pub fn disconnect(&mut self, peer: PeerId) {
        self.drop_peer(peer);
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn world_mut(&mut self) -> &mut World {
        &mut self.world
    }

    /// Last `SimulationOutput`, so `e2e` can observe shots/deaths the wire
    /// cannot carry (a `PlayerDied` packet has only the victim id).
    pub fn last_output(&self) -> &SimulationOutput {
        &self.last_output
    }

    /// Map one inbound packet. Server→client packets are ignored outright: a
    /// client must never mutate or echo authoritative state.
    fn handle_inbound(&mut self, inbound: InboundPacket) -> Result<(), TransportError> {
        let peer = inbound.peer;
        log_packet("recv", &inbound.packet);

        match inbound.packet {
            GamePacket::JoinRequest => {
                if let Some(&player_id) = self.peer_players.get(&peer) {
                    // Duplicate handshake: answer idempotently, never spawn a
                    // second player for the same socket.
                    self.transport.send(
                        peer,
                        &GamePacket::JoinResponse {
                            assigned_id: player_id,
                        },
                    )?;
                } else if let Some(player_id) = self.allocate_player_id() {
                    if self.world.spawn_player(player_id) {
                        self.peer_players.insert(peer, player_id);
                        self.transport.send(
                            peer,
                            &GamePacket::JoinResponse {
                                assigned_id: player_id,
                            },
                        )?;
                    }
                }
            }
            GamePacket::PlayerInput {
                id,
                move_left,
                move_right,
                jump,
                shoot,
                seq,
            } => {
                // Resolve the id from the transport map; never trust the packet
                // id for state lookup.
                if self.peer_players.get(&peer).copied() != Some(id) {
                    return Ok(());
                }
                self.inputs.apply_input(
                    id,
                    PlayerInput {
                        move_left,
                        move_right,
                        jump,
                        shoot,
                    },
                    seq,
                );
            }
            GamePacket::RequestRoomChange { id, direction } => {
                if self.peer_players.get(&peer).copied() != Some(id) {
                    return Ok(());
                }
                self.inputs.request_room(id, direction);
                self.room_requesters.insert(id, peer);
            }
            GamePacket::Leave { id } => {
                if self.peer_players.get(&peer).copied() == Some(id) {
                    self.drop_peer(peer);
                }
            }
            GamePacket::JoinResponse { .. }
            | GamePacket::PlayerPos { .. }
            | GamePacket::PlayerDied { .. }
            | GamePacket::BulletSpawn { .. }
            | GamePacket::RoomChangeResponse { .. } => {}
        }

        Ok(())
    }

    /// The single drop path for an inbound `Leave`, a vanished peer and the e2e
    /// `disconnect_client`. `removed` keeps it a single announcement per tick.
    fn drop_peer(&mut self, peer: PeerId) {
        let Some(player_id) = self.peer_players.remove(&peer) else {
            return;
        };

        self.world.remove_player(player_id);
        self.inputs.reset(player_id);
        self.room_requesters.remove(&player_id);

        if !self.removed.insert(player_id) {
            return;
        }

        // Per-peer `send`, never a broadcast: the dropped peer is still in
        // `peers()` on the inbound-`Leave` path and must not be addressed.
        let remaining: Vec<PeerId> = self.transport.peers().to_vec();
        let packet = GamePacket::Leave { id: player_id };
        log_packet("sent", &packet);
        for remaining_peer in remaining {
            if remaining_peer == peer {
                continue;
            }
            let _ = self.transport.send(remaining_peer, &packet);
        }
    }

    /// Emit the post-tick batch. Order is load-bearing (M7, R4-m11): death is
    /// the first event, the room answer follows so a client adopts the new room
    /// before this tick's `PlayerPos`, and `BulletSpawn` is last because the
    /// victim clears its bullets on `PlayerDied`.
    fn emit(&mut self) -> Result<(), TransportError> {
        // 1. `PlayerDied` for every victim, broadcast.
        for hit in &self.last_output.player_hits {
            let packet = GamePacket::PlayerDied { id: hit.victim_id };
            log_packet("sent", &packet);
            self.transport.broadcast(&packet)?;
        }

        // 2. `RoomChangeResponse` for every room event, to the requester only.
        for index in 0..self.last_output.room_changes.len() {
            let change = self.last_output.room_changes[index];
            let Some(peer) = self.room_requesters.remove(&change.player_id) else {
                continue;
            };
            let packet = GamePacket::RoomChangeResponse {
                accepted: change.accepted,
                level_x: change.room.0,
                level_y: change.room.1,
                x: change.pos.0,
                y: change.pos.1,
            };
            log_packet("sent", &packet);
            self.transport.send(peer, &packet)?;
        }

        // 3. `PlayerPos` for every player, built from one snapshot, broadcast.
        let snapshot = self.world.snapshot();
        let server_tick = self.world.tick();
        let server_time_ms = self.clock.now_ms();
        for player in &snapshot.players {
            let packet = GamePacket::PlayerPos {
                id: player.id,
                x: player.pos.x,
                y: player.pos.y,
                dir: player.dir,
                level_x: player.room.0,
                level_y: player.room.1,
                last_seq: player.last_input_seq,
                server_tick,
                server_time_ms,
            };
            log_packet("sent", &packet);
            self.transport.broadcast(&packet)?;
        }

        // 4. `BulletSpawn` for every spawn, broadcast.
        for spawn in &self.last_output.bullet_spawns {
            let packet = GamePacket::BulletSpawn {
                bullet_id: spawn.bullet_id,
                x: spawn.x,
                y: spawn.y,
                dir: spawn.dir,
                owner_id: spawn.owner_id,
                seq: spawn.seq,
            };
            log_packet("sent", &packet);
            self.transport.broadcast(&packet)?;
        }

        Ok(())
    }

    /// Deterministic `u8` allocator; skips ids still owned by a peer. Returns
    /// `None` only when every one of the 256 ids is in use.
    fn allocate_player_id(&mut self) -> Option<PlayerId> {
        for _ in 0..=u8::MAX {
            let id = self.next_player_id;
            self.next_player_id = self.next_player_id.wrapping_add(1);
            if !self.peer_players.values().any(|&taken| taken == id) {
                return Some(id);
            }
        }
        None
    }
}

fn empty_output() -> SimulationOutput {
    SimulationOutput {
        tick: 0,
        acked_inputs: Vec::new(),
        bullet_spawns: Vec::new(),
        player_hits: Vec::new(),
        respawns: Vec::new(),
        room_changes: Vec::new(),
    }
}
