use crate::network::packet_io::PacketIO;
use crate::world::game::World;
use game::entities::nemesis::Nemesis;
use glam::Vec2;
use protocol::GamePacket;
use simulation::prediction::PlayerCorrection;

/// The `App` playing tick: capture the render interpolation source, predict one
/// fixed step, drain/reconcile inbound packets, then send the server-bound frame
/// plus any door request detected during prediction.
pub fn update_network(world: &mut World) {
    world.capture_prev_state();

    let intent = world.staged_intent();
    let (frame, _output) = world.advance_local_input(intent);

    recv_and_process(world);
    world.send_frame(&frame);

    if let Some(direction) = world.take_pending_room() {
        world.network.send(GamePacket::RequestRoomChange {
            id: world.player_id,
            direction,
        });
    }

    world.refresh_camera();
}

/// Receive half: drain every pending packet and apply the mapping. Public so
/// `Paused` can receive/process packets without stepping or sending.
pub fn recv_and_process(world: &mut World) {
    while let Some(decoded) = world.network.try_recv() {
        handle_packet(world, decoded);
    }
}

pub fn handle_packet(world: &mut World, decoded: GamePacket) {
    match decoded {
        GamePacket::JoinResponse { .. } => {
            // The `client::World` is constructed only after the handshake, so
            // the id is already stamped; nothing to adopt here.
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

            if id == world.player_id {
                apply_own_player_pos(
                    world,
                    x,
                    y,
                    dir,
                    level_x,
                    level_y,
                    last_seq,
                    server_tick,
                    server_time_ms,
                );
            } else {
                apply_remote_player_pos(
                    world,
                    id,
                    Vec2::new(x, y),
                    dir,
                    (level_x, level_y),
                    server_tick,
                );
            }
        }
        GamePacket::BulletSpawn {
            bullet_id,
            x,
            y,
            dir,
            owner_id,
            seq,
        } => {
            // Own and remote bullets are unified in the local `World`; dedupe is
            // by bullet id inside `World::spawn_bullet` (Box 5.1).
            world.local_world.spawn_bullet(&simulation::BulletSpawn {
                bullet_id,
                x,
                y,
                dir,
                owner_id,
                seq,
            });
        }
        GamePacket::Leave { id } => {
            if id != world.player_id {
                world.other_players.remove(&id);
                world.other_interp.remove(&id);
            }
        }
        GamePacket::PlayerDied { id } if id == world.player_id => {
            world.respawn_local();
        }
        GamePacket::PlayerDied { id } => {
            // The server respawns the victim; drop the stale remote body so
            // nothing is drawn at the death position until the next PlayerPos.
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
            let pos = Vec2::new(x, y);

            if accepted {
                world.adopt_room(room, pos);
            } else {
                // Defensive: the server does not mutate state on a rejection,
                // but if it reports a different room, adopt it first. Adoption
                // resets the retry, so the backoff is armed afterwards.
                if room != world.snapshot_room() {
                    world.adopt_room(room, pos);
                }
                world.snap_back(pos);
            }
        }
        // Server→client only: a client must never receive a request. Ignore it
        // (defense in depth).
        GamePacket::RequestRoomChange { .. } => {}
        _ => {}
    }
}

/// Own `PlayerPos`: clock sync, stale guard, then `simulation::prediction::
/// reconcile`. A correction that adopts a new room clears the old-room ring.
#[allow(clippy::too_many_arguments)]
fn apply_own_player_pos(
    world: &mut World,
    x: f32,
    y: f32,
    dir: f32,
    level_x: u8,
    level_y: u8,
    last_seq: u16,
    server_tick: u64,
    server_time_ms: u64,
) {
    // Clock synchronization (unchanged from the legacy client).
    let local_time_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    world.clock_offset_ms = server_time_ms as i64 - local_time_ms;
    world.server_tick_offset = server_tick as i64 - world.client_tick as i64;
    world.last_acked_server_tick = server_tick;
    world.last_server_time_ms = server_time_ms;
    world.last_server_tick = server_tick;

    // Stale packets are ignored before building a correction, so a pre-
    // transition `PlayerPos` cannot drag the client back to the old room.
    if !simulation::is_newer_seq(last_seq, world.last_acked_seq) {
        return;
    }

    let before_room = world.snapshot_room();
    let room_changed = before_room != (level_x, level_y);
    if room_changed {
        // Clear the old-room ring *before* replay so stale inputs aren't
        // replayed into the new room (Box 5.2 intent / MINOR-3 fix).
        world.input_buffer.clear();
    }

    let correction = PlayerCorrection {
        player_id: world.player_id,
        room: (level_x, level_y),
        pos: Vec2::new(x, y),
        dir,
        last_acked_seq: last_seq,
    };
    simulation::prediction::reconcile(
        &mut world.local_world,
        &mut world.input_buffer,
        &mut world.last_acked_seq,
        &correction,
    );

    if room_changed {
        world.on_local_room_changed();
    }
}

/// Remote `PlayerPos`: push a remote view + interpolation snapshot. Remote
/// bodies are never simulated.
fn apply_remote_player_pos(
    world: &mut World,
    id: u8,
    pos: Vec2,
    dir: f32,
    room: (u8, u8),
    server_tick: u64,
) {
    let (level_x, level_y) = room;
    let viewer_room = world.snapshot_room();
    // Compute the viewer bounds before borrowing a map entry mutably.
    let (viewer_w, viewer_h) = {
        let level = world.level_ref(viewer_room);
        (level.pixel_width(), level.pixel_height())
    };

    let nemesis = world.other_players.entry(id).or_insert_with(|| {
        let mut nemesis = Nemesis::new(id, pos);
        nemesis.last_dir = dir;
        nemesis.coords = (level_x as usize, level_y as usize);
        nemesis
    });

    // Only update the raw position when the server-reported position is inside
    // the viewer's current room; after a transition the server's position may
    // still be at the old room boundary and would render off-screen.
    let same_room = (level_x, level_y) == viewer_room;
    let pos_in_viewer_bounds = if same_room {
        pos.x >= 0.0 && pos.y >= 0.0 && pos.x < viewer_w && pos.y < viewer_h
    } else {
        true
    };
    if pos_in_viewer_bounds {
        nemesis.pos = pos;
        nemesis.last_dir = dir;
    }
    nemesis.coords = (level_x as usize, level_y as usize);

    let interp = world.other_interp.entry(id).or_default();
    interp.push(nemesis, pos.x, pos.y, dir);
    interp.set_anchor(server_tick);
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
