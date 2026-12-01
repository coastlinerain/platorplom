use crate::network::packet_io::PacketIO;
use crate::network::prediction::{self, InputEntry, InputRingBuffer};
use crate::world::game::{ConfirmedBullet, World};
use game::config::ROOM_CHANGE_RETRY_TICKS;
use game::entities::bullet::Bullet;
use game::entities::nemesis::Nemesis;
use protocol::GamePacket;

pub fn update_network(world: &mut World) {
    recv_and_process(world);
    send_input(world);
}

/// Receive half: drain all pending packets and run the (currently inert)
/// staleness check. Public so `Paused` can receive/process packets without
/// stepping the simulation or sending input.
pub fn recv_and_process(world: &mut World) {
    // Receive: drain all pending packets from the server.
    while let Some(decoded) = world.network.try_recv() {
        handle_packet(world, decoded);
    }

    // Staleness check: if we haven't received a PlayerPos for our own player
    // in STALENESS_THRESHOLD_TICKS server ticks, force reconciliation.
    if world.id.is_some() {
        // We need the current server tick estimate to compare against last_acked_server_tick
        // server_tick_estimate = client_tick + server_tick_offset
        let server_tick_estimate = world.client_tick as i64 + world.server_tick_offset;
        if server_tick_estimate > 0 {
            let estimated_server_tick = server_tick_estimate as u64;
            if estimated_server_tick.saturating_sub(world.last_acked_server_tick)
                > game::config::STALENESS_THRESHOLD_TICKS
            {
                // Force reconciliation with the last known server position
                // This is a fallback - the actual reconciliation happens in handle_packet
                // when PlayerPos arrives, but we can trigger a re-send of inputs or log a warning
                // For now, we just note the staleness; the next PlayerPos will trigger reconcile
                // TODO: Could implement input re-send or position query here
            }
        }
    }
}

/// Send half: send one `PlayerInput` if `world.id.is_some()`.
pub fn send_input(world: &mut World) {
    if let Some(id) = world.id {
        // --- Sticky edge handling (D6) ---
        // Read edge keys from World (sampled once in World::update — is_key_pressed is
        // stateful and consumed on first call).
        let (jump, jump_sticky) = prediction::advance_sticky(world.jump_sticky, world.pressed_jump);
        let (shoot, shoot_sticky) =
            prediction::advance_sticky(world.shoot_sticky, world.pressed_shoot);
        world.jump_sticky = jump_sticky;
        world.shoot_sticky = shoot_sticky;

        // --- Sequence number ---
        world.input_seq = world.input_seq.wrapping_add(1);
        let seq = world.input_seq;

        let move_left = world.move_left;
        let move_right = world.move_right;

        let input_msg = GamePacket::PlayerInput {
            id,
            move_left,
            move_right,
            jump,
            shoot, // still sent to server for cooldown/raycast
            seq,
        };

        // Store for reconciliation replay (shoot is NOT stored — D7).
        world.input_buffer.push(InputEntry {
            seq,
            move_left,
            move_right,
            jump,
        });

        world.network.send(input_msg);
    }
}

pub fn handle_packet(world: &mut World, decoded: GamePacket) {
    match decoded {
        GamePacket::JoinResponse { assigned_id } => {
            world.id = Some(assigned_id);
            world.player.id = assigned_id;
            // Reset ack state for the new session.
            world.input_seq = u16::MAX;
            world.last_acked_seq = u16::MAX;
            world.input_buffer = InputRingBuffer::new();
            world.jump_sticky = 0;
            world.shoot_sticky = 0;
            world.spawned_bullet_ids.clear();
            world.confirmed_bullets.clear();
            // Reset clock sync fields on new connection
            world.client_tick = 0;
            world.server_tick_offset = 0;
            world.clock_offset_ms = 0;
            world.last_server_tick = 0;
            world.last_server_time_ms = 0;
            world.last_acked_server_tick = 0;
            // A fresh session starts with no room request in flight, at the
            // canonical spawn (not inside any trigger band).
            world.pending_room_change = None;
            world.room_change_retry = 0;
            world.room_change_armed = true;
            println!("Connected! My ID is {}", assigned_id);
        }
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
        } => {
            // Any PlayerPos (own or remote) proves the link is alive — the
            // disconnect watchdog consumes this flag each frame.
            world.received_player_pos = true;

            if Some(id) == world.id {
                // --- PHASE 2f: CLOCK SYNCHRONIZATION ---
                // Update clock offset using server timestamp
                let local_time_ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as i64;

                // Calculate clock offset: server_time - local_time
                world.clock_offset_ms = server_time_ms as i64 - local_time_ms;

                // Update tick offset: server_tick - client_tick
                world.server_tick_offset = server_tick as i64 - world.client_tick as i64;

                world.last_acked_server_tick = server_tick;
                world.last_server_time_ms = server_time_ms;
                // Track last acknowledged server tick for staleness check
                world.last_acked_server_tick = server_tick;
                // --- END CLOCK SYNCHRONIZATION ---

                // --- ROOM ADOPTION for own player ---
                // Own `PlayerPos` is authoritative for room membership as well
                // as position: the reliable `RoomChangeResponse` and this
                // unreliable packet can arrive in either order. Gate on
                // `last_seq` so a stale pre-transition packet cannot drag the
                // client back to the old room.
                let stale = !game::is_newer_seq(last_seq, world.last_acked_seq);
                let server_room = (level_x, level_y);
                if !stale && server_room != world.current_room() {
                    crate::world::lib::apply_room_change_local(
                        world,
                        server_room,
                        glam::Vec2::new(x, y),
                    );
                }

                // --- RECONCILIATION for own player ---
                // Bounds-guard: a bogus (99,99) coords must not index-panic
                // levels_matrix. Only reconcile when the (adopted) current room
                // is valid for the matrix.
                let maybe_level = world
                    .levels_matrix
                    .get(world.current_coords.1)
                    .and_then(|row| row.get(world.current_coords.0));
                let Some(level) = maybe_level else {
                    // Coords out of range — skip reconciliation this frame.
                    return;
                };
                // Use solid_in_rect (handles OOB gracefully, as non-solid)
                // instead of colision (treats OOB as solid) so that
                // reconciliation works at room edges where the player rect
                // extends beyond the level boundary.
                let not_in_wall = !level.solid_in_rect(game::rect::Rect::new(
                    x,
                    y,
                    world.player.w,
                    world.player.h,
                ));
                if not_in_wall {
                    prediction::reconcile(
                        &mut world.player,
                        &mut world.input_buffer,
                        &mut world.last_acked_seq,
                        x,
                        y,
                        dir,
                        last_seq,
                        level,
                    );
                }
            } else {
                // --- Remote player: push interpolation snapshot ---
                let nemesis = world.other_players.entry(id).or_insert_with(|| {
                    let mut n = Nemesis::new(id, glam::Vec2::new(x, y));
                    n.last_dir = dir;
                    n.coords = (level_x as usize, level_y as usize);
                    n
                });
                // Only update raw pos when the server-reported position is
                // within the bounds of the VIEWER's current room. After a room
                // transition, the server's position may still be at the old
                // room boundary (e.g., x=790 in a 400 px-wide room) which
                // renders the nemesis off-screen.
                let same_room = level_x as usize == world.current_coords.0
                    && level_y as usize == world.current_coords.1;
                let pos_in_viewer_bounds = if same_room {
                    if let Some(viewer_level) = world
                        .levels_matrix
                        .get(world.current_coords.1)
                        .and_then(|row| row.get(world.current_coords.0))
                    {
                        x >= 0.0
                            && y >= 0.0
                            && x < viewer_level.pixel_width()
                            && y < viewer_level.pixel_height()
                    } else {
                        false
                    }
                } else {
                    true // different room — position doesn't affect viewer
                };
                if pos_in_viewer_bounds {
                    nemesis.pos = glam::Vec2::new(x, y);
                    nemesis.last_dir = dir;
                }
                nemesis.coords = (level_x as usize, level_y as usize);

                let interp = world.other_interp.entry(id).or_default();
                interp.push(nemesis, x, y, dir);
                // Set anchor for tick-based interpolation
                interp.set_anchor(server_tick);
            }
        }
        // NEW: Phase 2e - BulletSpawn from server (authoritative bullet spawn)
        GamePacket::BulletSpawn {
            bullet_id,
            x,
            y,
            dir,
            owner_id,
            seq,
        } => {
            // Deduplicate by bullet_id
            if world.spawned_bullet_ids.contains(&bullet_id) {
                return;
            }
            world.spawned_bullet_ids.insert(bullet_id);

            // Store confirmed bullet for reconciliation (keyed by input seq)
            world.confirmed_bullets.insert(
                seq,
                ConfirmedBullet {
                    bullet_id,
                    x,
                    y,
                    dir,
                },
            );

            let spawn_pos = glam::Vec2::new(x, y);
            if Some(owner_id) == world.id {
                // Own bullet: spawn at server-authoritative position
                world.bullets.push(Bullet::new(spawn_pos, dir, owner_id));
            } else {
                // Remote player's bullet: spawn as remote_bullet
                world
                    .remote_bullets
                    .push(Bullet::new(spawn_pos, dir, owner_id));
            }
        }
        GamePacket::Leave { id } => {
            if let Some(_removed) = world.other_players.remove(&id) {
                world.other_interp.remove(&id);
                println!("Player {} left. Removed from world.", id);
            } else {
                println!(
                    "DEBUG: Tried to remove ID {} that didn't exist on this client.",
                    id
                );
            }
        }
        GamePacket::PlayerDied { id } if Some(id) == world.id => {
            crate::world::lib::respawn_local(world);
        }
        GamePacket::PlayerDied { id } => {
            // The server already respawned the victim; drop the stale body and
            // interpolation so nothing is drawn at the death position. The next
            // PlayerPos re-creates the Nemesis at the respawn point.
            world.other_players.remove(&id);
            world.other_interp.remove(&id);
        }
        GamePacket::RoomChangeResponse {
            accepted,
            level_x,
            level_y,
            x,
            y,
        } => {
            let room = (level_x, level_y);
            let pos = glam::Vec2::new(x, y);

            if accepted {
                crate::world::lib::apply_room_change_local(world, room, pos);
            } else {
                // Defensive: the server does not mutate state on a rejection,
                // but if it reports a different room, adopt it first. Adoption
                // resets `room_change_retry`, so set the retry afterwards.
                if room != world.current_room() {
                    crate::world::lib::apply_room_change_local(world, room, pos);
                }

                // Snap the predicted body back to the authoritative position.
                world.player.pos = pos;
                world.player.vel = glam::Vec2::ZERO;
                world.prev_player_pos = pos;
                world.prev_player_dir = world.player.dir;

                // Drop unacknowledged old-position inputs so replay cannot undo
                // the snap-back on the next tick.
                world.input_buffer = InputRingBuffer::new();

                world.pending_room_change = None;
                world.room_change_retry = ROOM_CHANGE_RETRY_TICKS;
            }
        }
        // Server→client only: a client must never receive a request. Ignore it
        // (defense in depth).
        GamePacket::RequestRoomChange { .. } => {}
        _ => {}
    }
}

pub fn send_join_req(network: &mut dyn PacketIO) {
    let join_msg = GamePacket::JoinRequest;
    network.send(join_msg);
}

// Task 5 (Boxes 5.1–5.2) — client packet mapping and prediction wiring.
//
// The tests only use the public `client::World` shim from the plan; they do not
// reach into `local_world`/`input_buffer` (the old fields are removed).
#[cfg(test)]
mod tests {
    use super::handle_packet;
    use crate::network::packet_io::PacketIO;
    use crate::world::game::World;
    use protocol::GamePacket;
    use simulation::config::{Config, TICK_DT};
    use simulation::input::InputIntent;
    use simulation::maps::Map;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// Shared send log: the fake `PacketIO` pushes into it, the test reads it.
    #[derive(Clone, Default)]
    struct Sends(Rc<RefCell<Vec<GamePacket>>>);

    struct RecordingPacketIO {
        sent: Sends,
    }

    impl PacketIO for RecordingPacketIO {
        fn try_recv(&mut self) -> Option<GamePacket> {
            None
        }

        fn send(&mut self, packet: GamePacket) {
            self.sent.0.borrow_mut().push(packet);
        }
    }

    fn make_world(player_id: u8) -> (World, Sends) {
        let sends = Sends::default();
        let world = World::new(
            Map::new(),
            Box::new(RecordingPacketIO {
                sent: sends.clone(),
            }),
            player_id,
        );
        (world, sends)
    }

    fn player_pos(world: &World) -> glam::Vec2 {
        world
            .snapshot()
            .players
            .first()
            .expect("the local world holds the local player")
            .pos
    }

    fn own_player_pos(seq: u16, room: (u8, u8), x: f32, y: f32, dir: f32) -> GamePacket {
        GamePacket::PlayerPos {
            id: 1,
            x,
            y,
            dir,
            level_x: room.0,
            level_y: room.1,
            last_seq: seq,
            server_tick: 5,
            server_time_ms: 1_000,
        }
    }

    fn dirty_ring(world: &mut World, ticks: usize) -> u16 {
        let mut first_seq = None;
        for _ in 0..ticks {
            let (frame, _) = world.advance_local_input(InputIntent {
                move_right: true,
                ..InputIntent::default()
            });
            first_seq.get_or_insert(frame.seq);
        }
        first_seq.expect("at least one tick")
    }

    /// Box 5.2 / spec "Client prediction": the predicted frame clears `shoot`
    /// so a prediction tick can never invent a bullet, while the frame handed to
    /// the harness keeps the real intent for the server.
    #[test]
    fn advance_local_input_keeps_shoot_for_the_server_but_not_for_the_prediction() {
        let (mut world, _sent) = make_world(1);

        let (frame, _output) = world.advance_local_input(InputIntent {
            shoot: true,
            ..InputIntent::default()
        });

        assert!(
            frame.shoot,
            "the server-bound frame carries the shoot intent"
        );
        assert!(
            world.snapshot().bullets.is_empty(),
            "prediction must not spawn a bullet"
        );
    }

    /// C10 — an own `PlayerPos` naming a new room is adopted before reconciling
    /// (the reliable `RoomChangeResponse` may still be in flight).
    #[test]
    fn own_player_pos_with_new_room_adopts_it() {
        let (mut world, _sent) = make_world(1);
        world.stage_local(glam::Vec2::new(766.0, 320.0));

        handle_packet(&mut world, own_player_pos(11, (1, 0), 10.0, 321.0, -1.0));

        assert_eq!(world.snapshot_room(), (1, 0));
        assert_eq!(player_pos(&world), glam::Vec2::new(10.0, 321.0));
        assert_eq!(world.last_acked_seq(), 11);
    }

    /// C11 — a stale pre-transition own `PlayerPos` must not undo an accepted
    /// room change.
    #[test]
    fn stale_own_player_pos_does_not_undo_room_change() {
        let (mut world, _sent) = make_world(1);
        world.stage_local(glam::Vec2::new(766.0, 320.0));

        handle_packet(&mut world, own_player_pos(11, (1, 0), 10.0, 321.0, -1.0));
        assert_eq!(world.snapshot_room(), (1, 0));

        world.set_last_acked_seq(20);
        handle_packet(&mut world, own_player_pos(5, (0, 0), 766.0, 320.0, 1.0));

        assert_eq!(world.snapshot_room(), (1, 0));
        assert_eq!(player_pos(&world), glam::Vec2::new(10.0, 321.0));
    }

    /// Box 5.2 — the solid-rect guard lives inside
    /// `simulation::prediction::reconcile`: the stale/ack/drain step still runs,
    /// so the ack advances even when the letterboxed position is skipped. The
    /// old client-side `solid_in_rect` pre-check skipped the whole call.
    #[test]
    fn own_player_pos_solid_correction_still_advances_ack() {
        let (mut world, _sent) = make_world(1);
        world.stage_local(glam::Vec2::new(100.0, 100.0));
        world.set_last_acked_seq(0);

        handle_packet(&mut world, own_player_pos(7, (0, 0), 0.0, 0.0, -1.0));

        let snapshot = world.snapshot();
        assert_eq!(snapshot.players[0].pos, glam::Vec2::new(100.0, 100.0));
        assert_eq!(snapshot.players[0].dir, 1.0);
        assert_eq!(world.last_acked_seq(), 7);
    }

    /// Box 5.2 — the predicted input is stored in the ring buffer as an
    /// `InputEntry` (no shoot) and reconciled on the next own `PlayerPos`.
    #[test]
    fn own_player_pos_replays_unacknowledged_inputs() {
        let (mut world, _sent) = make_world(1);
        world.stage_local(glam::Vec2::new(100.0, 100.0));
        let ack = dirty_ring(&mut world, 3);

        handle_packet(&mut world, own_player_pos(ack, (0, 0), 100.0, 100.0, 1.0));

        let expected = 100.0 + 2.0 * Config::default().move_speed * TICK_DT;
        let actual = player_pos(&world).x;
        assert!(
            (actual - expected).abs() < 0.5,
            "two unacked entries replay from the corrected position; expected {expected}, got {actual}"
        );
    }

    /// C1 — a self `PlayerDied` respawns the local body at the canonical spawn,
    /// clears the local bullets and never sends a packet.
    #[test]
    fn player_died_for_self_respawns_local_player() {
        let (mut world, sent) = make_world(7);
        world.stage_local(glam::Vec2::new(500.0, 300.0));
        handle_packet(
            &mut world,
            GamePacket::BulletSpawn {
                bullet_id: 3,
                x: 150.0,
                y: 200.0,
                dir: 1.0,
                owner_id: 7,
                seq: 1,
            },
        );

        handle_packet(&mut world, GamePacket::PlayerDied { id: 7 });

        let snapshot = world.snapshot();
        assert_eq!(snapshot.players.len(), 1);
        assert_eq!(snapshot.players[0].id, 7);
        assert_eq!(snapshot.players[0].pos, glam::Vec2::new(100.0, 100.0));
        assert_eq!(snapshot.players[0].vel, glam::Vec2::ZERO);
        assert_eq!(snapshot.players[0].dir, 1.0);
        assert!(!snapshot.players[0].grounded);
        assert_eq!(snapshot.players[0].room, (0, 0));
        assert!(snapshot.bullets.is_empty(), "respawn clears the bullets");
        assert!(
            sent.0.borrow().is_empty(),
            "handle_packet never sends a packet"
        );
    }

    /// C2 — a remote `PlayerDied` drops the remote view until the next
    /// `PlayerPos`, leaving the local player alone.
    #[test]
    fn player_died_for_remote_removes_remote_view() {
        let (mut world, _sent) = make_world(1);
        handle_packet(
            &mut world,
            GamePacket::PlayerPos {
                id: 2,
                x: 400.0,
                y: 200.0,
                dir: -1.0,
                level_x: 0,
                level_y: 0,
                last_seq: 1,
                server_tick: 1,
                server_time_ms: 1,
            },
        );
        assert_eq!(world.remote_players().len(), 1);

        handle_packet(&mut world, GamePacket::PlayerDied { id: 2 });

        assert!(world.remote_players().is_empty());
        assert_eq!(world.remote_room(2), None);
        assert_eq!(player_pos(&world), glam::Vec2::new(100.0, 100.0));
        assert_eq!(world.player_id(), 1);
    }

    /// C3 — a remote bullet is cosmetic: it lives in the local `World`
    /// (`owner_id` is the only split), contact never kills, and the client
    /// never sends `PlayerDied`.
    #[test]
    fn remote_bullet_contact_does_not_kill_or_send() {
        let (mut world, sent) = make_world(1);
        handle_packet(
            &mut world,
            GamePacket::PlayerPos {
                id: 2,
                x: 400.0,
                y: 200.0,
                dir: -1.0,
                level_x: 0,
                level_y: 0,
                last_seq: 1,
                server_tick: 1,
                server_time_ms: 1,
            },
        );
        handle_packet(
            &mut world,
            GamePacket::BulletSpawn {
                bullet_id: 9,
                x: 110.0,
                y: 115.0,
                dir: 1.0,
                owner_id: 2,
                seq: 1,
            },
        );
        let before = player_pos(&world);

        let (frame, _) = world.advance_local_input(InputIntent::default());
        assert_eq!(frame.player_id, 1);

        assert!(
            (player_pos(&world) - before).length() < 2.0,
            "remote bullet contact must not teleport the local player"
        );
        assert_eq!(world.snapshot_room(), (0, 0));
        assert!(
            sent.0
                .borrow()
                .iter()
                .all(|packet| !matches!(packet, GamePacket::PlayerDied { .. })),
            "the client never sends PlayerDied"
        );
    }

    /// Box 5.1 — `BulletSpawn` is applied to the local `World` for both own and
    /// remote owners; dedupe is by bullet id.
    #[test]
    fn bullet_spawn_from_any_owner_lands_in_the_local_world() {
        let (mut world, _sent) = make_world(1);

        handle_packet(
            &mut world,
            GamePacket::BulletSpawn {
                bullet_id: 4,
                x: 150.0,
                y: 200.0,
                dir: 1.0,
                owner_id: 1,
                seq: 1,
            },
        );
        handle_packet(
            &mut world,
            GamePacket::BulletSpawn {
                bullet_id: 5,
                x: 300.0,
                y: 220.0,
                dir: -1.0,
                owner_id: 2,
                seq: 2,
            },
        );

        let snapshot = world.snapshot();
        assert_eq!(snapshot.bullets.len(), 2);
        assert_eq!(snapshot.bullets[0].owner_id, 1);
        assert_eq!(snapshot.bullets[1].owner_id, 2);

        handle_packet(
            &mut world,
            GamePacket::BulletSpawn {
                bullet_id: 4,
                x: 999.0,
                y: 999.0,
                dir: 1.0,
                owner_id: 1,
                seq: 1,
            },
        );
        assert_eq!(world.snapshot().bullets.len(), 2);
        assert_eq!(
            world.snapshot().bullets[0].pos,
            glam::Vec2::new(150.0, 200.0)
        );
    }

    /// F-M4 — an inbound `Leave` drops the remote view.
    #[test]
    fn leave_packet_removes_remote_view() {
        let (mut world, _sent) = make_world(1);
        handle_packet(
            &mut world,
            GamePacket::PlayerPos {
                id: 2,
                x: 400.0,
                y: 200.0,
                dir: -1.0,
                level_x: 0,
                level_y: 0,
                last_seq: 1,
                server_tick: 1,
                server_time_ms: 1,
            },
        );
        assert!(!world.remote_players().is_empty());

        handle_packet(&mut world, GamePacket::Leave { id: 2 });

        assert!(world.remote_players().is_empty());
        assert_eq!(world.remote_room(2), None);
    }

    /// C8 — an accepted `RoomChangeResponse` applies the room/entry and zeroes
    /// velocity.
    #[test]
    fn room_change_response_accepted_updates_room_and_pos() {
        let (mut world, _sent) = make_world(1);
        world.stage_local(glam::Vec2::new(766.0, 320.0));

        handle_packet(
            &mut world,
            GamePacket::RoomChangeResponse {
                accepted: true,
                level_x: 1,
                level_y: 0,
                x: 10.0,
                y: 321.0,
            },
        );

        let snapshot = world.snapshot();
        assert_eq!(world.snapshot_room(), (1, 0));
        assert_eq!(snapshot.players[0].pos, glam::Vec2::new(10.0, 321.0));
        assert_eq!(snapshot.players[0].vel, glam::Vec2::ZERO);
    }

    /// C9 — a rejected response snaps the body back to the authoritative
    /// position without changing room.
    #[test]
    fn room_change_response_rejected_snaps_back() {
        let (mut world, _sent) = make_world(1);
        world.stage_local(glam::Vec2::new(500.0, 300.0));

        handle_packet(
            &mut world,
            GamePacket::RoomChangeResponse {
                accepted: false,
                level_x: 0,
                level_y: 0,
                x: 760.0,
                y: 321.0,
            },
        );

        assert_eq!(world.snapshot_room(), (0, 0));
        assert_eq!(
            world.snapshot().players[0].pos,
            glam::Vec2::new(760.0, 321.0)
        );
        assert_eq!(world.snapshot().players[0].vel, glam::Vec2::ZERO);
    }
}
