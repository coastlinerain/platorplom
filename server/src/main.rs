use crossbeam_channel::Sender;
use laminar::{Packet, Socket, SocketEvent};
use metroidvania_server::ServerWorld;
use protocol::GamePacket;
use serde_json::json;
use std::{
    collections::HashMap,
    net::SocketAddr,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

fn log_packet(dir: &str, packet: &GamePacket) {
    if std::env::var("RUSTVANIA_PACKET_LOG").is_err() {
        return;
    }
    let ts_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();

    let entry = json!({
        "ts_ms": ts_ms,
        "dir": dir,
        "type": packet_type_name(packet),
        "id": packet_id(packet),
        "seq": packet_seq(packet),
        "server_tick": packet_server_tick(packet),
        "server_time_ms": packet_server_time_ms(packet),
        "key_fields": packet_key_fields(packet),
    });
    println!("{}", entry);
}

fn packet_type_name(p: &GamePacket) -> &'static str {
    match p {
        GamePacket::JoinRequest => "JoinRequest",
        GamePacket::JoinResponse { .. } => "JoinResponse",
        GamePacket::PlayerInput { .. } => "PlayerInput",
        GamePacket::PlayerPos { .. } => "PlayerPos",
        GamePacket::Leave { .. } => "Leave",
        GamePacket::PlayerDied { .. } => "PlayerDied",
        GamePacket::BulletSpawn { .. } => "BulletSpawn",
        GamePacket::RequestRoomChange { .. } => "RequestRoomChange",
        GamePacket::RoomChangeResponse { .. } => "RoomChangeResponse",
    }
}

fn packet_id(p: &GamePacket) -> Option<u8> {
    match p {
        GamePacket::JoinResponse { assigned_id } => Some(*assigned_id),
        GamePacket::PlayerInput { id, .. } => Some(*id),
        GamePacket::PlayerPos { id, .. } => Some(*id),
        GamePacket::Leave { id } => Some(*id),
        GamePacket::PlayerDied { id } => Some(*id),
        GamePacket::BulletSpawn { owner_id, .. } => Some(*owner_id),
        GamePacket::RequestRoomChange { id, .. } => Some(*id),
        _ => None,
    }
}

fn packet_seq(p: &GamePacket) -> Option<u16> {
    match p {
        GamePacket::PlayerInput { seq, .. } => Some(*seq),
        GamePacket::PlayerPos { last_seq, .. } => Some(*last_seq),
        GamePacket::BulletSpawn { seq, .. } => Some(*seq),
        _ => None,
    }
}

fn packet_server_tick(p: &GamePacket) -> Option<u64> {
    match p {
        GamePacket::PlayerPos { server_tick, .. } => Some(*server_tick),
        _ => None,
    }
}

fn packet_server_time_ms(p: &GamePacket) -> Option<u64> {
    match p {
        GamePacket::PlayerPos { server_time_ms, .. } => Some(*server_time_ms),
        _ => None,
    }
}

fn packet_key_fields(p: &GamePacket) -> serde_json::Value {
    match p {
        GamePacket::JoinRequest => json!({}),
        GamePacket::JoinResponse { assigned_id } => json!({ "assigned_id": assigned_id }),
        GamePacket::PlayerInput {
            id,
            move_left,
            move_right,
            jump,
            shoot,
            seq,
        } => json!({
            "id": id,
            "move_left": move_left,
            "move_right": move_right,
            "jump": jump,
            "shoot": shoot,
            "seq": seq,
        }),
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
        } => json!({
            "id": id,
            "pos": [x, y],
            "dir": dir,
            "level": [level_x, level_y],
            "last_seq": last_seq,
            "server_tick": server_tick,
            "server_time_ms": server_time_ms,
        }),
        GamePacket::Leave { id } => json!({ "id": id }),
        GamePacket::PlayerDied { id } => json!({ "id": id }),
        GamePacket::BulletSpawn {
            bullet_id,
            x,
            y,
            dir,
            owner_id,
            seq,
        } => json!({
            "bullet_id": bullet_id,
            "pos": [x, y],
            "dir": dir,
            "owner_id": owner_id,
            "seq": seq,
        }),
        GamePacket::RequestRoomChange { id, direction } => {
            json!({ "id": id, "direction": direction })
        }
        GamePacket::RoomChangeResponse {
            accepted,
            level_x,
            level_y,
            x,
            y,
        } => json!({
            "accepted": accepted,
            "level": [level_x, level_y],
            "pos": [x, y],
        }),
    }
}

fn main() {
    let mut socket = Socket::bind("127.0.0.1:12345").unwrap();
    let packet_sender = socket.get_packet_sender();
    let event_receiver = socket.get_event_receiver();

    let _thread = std::thread::spawn(move || socket.start_polling());

    let mut next_id: u8 = 1;
    let mut addrs: HashMap<SocketAddr, u8> = HashMap::new();

    // Build the authoritative simulation world from the shared map data.
    let mut world = ServerWorld::new();

    let tick_interval = std::time::Duration::from_secs_f64(1.0 / game::config::TICK_HZ as f64);
    let tick_dt = 1.0 / game::config::TICK_HZ as f32;
    let mut next_tick = Instant::now() + tick_interval;

    println!(
        "Rustvania server running on port 12345 ({} Hz)",
        game::config::TICK_HZ
    );

    loop {
        // Drain all pending events (non-blocking).
        while let Ok(event) = event_receiver.try_recv() {
            match event {
                SocketEvent::Packet(packet) => {
                    let addr = packet.addr();

                    if let Ok(decoded) = postcard::from_bytes::<GamePacket>(packet.payload()) {
                        log_packet("recv", &decoded);
                        match decoded {
                            GamePacket::JoinRequest => {
                                let id = next_id;
                                addrs.insert(addr, id);
                                next_id += 1;

                                world.spawn(id);

                                let response = GamePacket::JoinResponse { assigned_id: id };
                                let bytes = postcard::to_allocvec(&response).unwrap();
                                log_packet("sent", &response);
                                let _ =
                                    packet_sender.send(Packet::reliable_ordered(addr, bytes, None));
                                println!("Player {} joined from {}", id, addr);
                            }
                            GamePacket::PlayerInput {
                                id,
                                move_left,
                                move_right,
                                jump,
                                shoot,
                                seq,
                            } => {
                                // Resolve the id from the transport map (do not trust
                                // the packet id for state lookup).
                                let resolved = addrs.get(&addr).copied();
                                if resolved != Some(id) {
                                    // Mismatched id — ignore.
                                    continue;
                                }

                                // Box 4.1: the shim latches the `simulation`
                                // `PlayerInput` type.
                                world.apply_input(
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
                            GamePacket::RequestRoomChange {
                                id: packet_id,
                                direction,
                            } => {
                                // Resolve the id from the transport map, exactly as
                                // `PlayerInput` does; the packet id must agree.
                                let Some(&resolved) = addrs.get(&addr) else {
                                    continue;
                                };
                                if resolved != packet_id {
                                    continue;
                                }

                                if let Some(info) = world.apply_room_change(resolved, direction) {
                                    let response = GamePacket::RoomChangeResponse {
                                        accepted: info.accepted,
                                        level_x: info.room.0,
                                        level_y: info.room.1,
                                        x: info.pos.0,
                                        y: info.pos.1,
                                    };
                                    log_packet("sent", &response);
                                    if let Ok(bytes) = postcard::to_allocvec(&response) {
                                        // Per-requester ack only: never broadcast
                                        // another player's room to everyone.
                                        let _ = packet_sender
                                            .send(Packet::reliable_ordered(addr, bytes, None));
                                    }
                                }
                            }
                            GamePacket::Leave { id } => {
                                println!("Player {} left voluntarily", id);
                                addrs.remove(&addr);
                                world.remove(id);
                                broadcast_leave(&addrs, &packet_sender, id);
                            }
                            // Server→client only: a client must never report a
                            // death. Ignore it (defense in depth: no state
                            // change, no broadcast).
                            GamePacket::PlayerDied { .. } => {}
                            // Client-sent PlayerPos is no longer accepted — the server is authoritative.
                            GamePacket::PlayerPos { .. } => {}
                            // Server→client only: a client must never send a room
                            // ack. Ignore it (defense in depth).
                            GamePacket::RoomChangeResponse { .. } => {}
                            _ => {}
                        }
                    }
                }
                SocketEvent::Timeout(addr) => {
                    if let Some(id) = addrs.remove(&addr) {
                        println!("Player {} disconnected", id);
                        world.remove(id);
                        broadcast_leave(&addrs, &packet_sender, id);
                    }
                }
                _ => {}
            }
        }

        // Run one authoritative tick when it's time (fixed step, not wall-clock).
        // Catch up if the event drain stole too much time (rare, but safe).
        //
        // Verified for Phase 2g (spec decision D3):
        // - `tick_interval` is exact (`Duration::from_secs_f64(1.0 / 60.0)`).
        // - `while now >= next_tick` runs one tick per missed interval, catching
        //   up when the event drain was slow.
        // - After catch-up we sleep `remaining.min(5ms)`, so we never busy-spin.
        // - `next_tick += tick_interval` keeps ticks deterministically aligned
        //   (no drift); if the server is consistently behind, it is overloaded
        //   and the tick rate simply degrades rather than spiraling.
        let now = Instant::now();
        while now >= next_tick {
            let (shots, deaths) = world.update(tick_dt);

            // Broadcast one PlayerDied per kill to EVERY connected address
            // (including the victim), before PlayerPos/BulletSpawn so the
            // respawned position reaches clients in the same tick.
            for hit in &deaths {
                let packet = GamePacket::PlayerDied { id: hit.victim_id };
                let bytes = postcard::to_allocvec(&packet).unwrap();
                println!("Player {} was killed by {}", hit.victim_id, hit.shooter_id);
                log_packet("sent", &packet);
                for &dest_addr in addrs.keys() {
                    let _ = packet_sender.send(Packet::reliable_ordered(
                        dest_addr,
                        bytes.clone(),
                        None,
                    ));
                }
            }

            // Broadcast authoritative PlayerPos from EVERY player to EVERY
            // connected address (nested loop: dest × players). The own-player
            // echo is included — the client's reconciliation branch depends on it.
            //
            // Box 4.1 (M2): `players()`/`coords()`/`max_seq()` are deleted, so
            // the snapshot is the single read path. It is captured once per tick
            // so every destination sees the same state.
            let snapshot = world.snapshot();
            let server_tick = world.current_tick();
            let server_time_ms = world.wall_time_ms();
            for &dest_addr in addrs.keys() {
                for player in &snapshot.players {
                    let pos_packet = GamePacket::PlayerPos {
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
                    let bytes = postcard::to_allocvec(&pos_packet).unwrap();
                    log_packet("sent", &pos_packet);
                    let _ = packet_sender.send(Packet::unreliable(dest_addr, bytes));
                }
            }

            // Broadcast BulletSpawn to ALL clients (including shooter) via reliable_ordered
            for shot in &shots {
                let packet = GamePacket::BulletSpawn {
                    bullet_id: shot.bullet_id,
                    x: shot.x,
                    y: shot.y,
                    dir: shot.dir,
                    owner_id: shot.owner_id,
                    seq: shot.seq,
                };
                let bytes = postcard::to_allocvec(&packet).unwrap();
                log_packet("sent", &packet);
                for &dest_addr in addrs.keys() {
                    let _ = packet_sender.send(Packet::reliable_ordered(
                        dest_addr,
                        bytes.clone(),
                        None,
                    ));
                }
            }

            next_tick += tick_interval;
        }

        // Idle a few ms so we don't busy-spin.
        let remaining = next_tick
            .checked_duration_since(Instant::now())
            .unwrap_or_default();
        std::thread::sleep(remaining.min(std::time::Duration::from_millis(5)));
    }
}

fn broadcast_leave(addrs: &HashMap<SocketAddr, u8>, sender: &Sender<Packet>, dropped_id: u8) {
    let leave_msg = GamePacket::Leave { id: dropped_id };
    let bytes = postcard::to_allocvec(&leave_msg).expect("Error serializing Leave");
    log_packet("sent", &leave_msg);

    for &target_addr in addrs.keys() {
        let packet = Packet::reliable_ordered(target_addr, bytes.clone(), None);
        if let Err(e) = sender.send(packet) {
            eprintln!("Error broadcasting leave to {}: {}", target_addr, e);
        }
    }
}
