//! Box 6.3 — `InputAccumulator` owns today's `ServerWorld::apply_input` /
//! `pending` / max-`seq` semantics (AC-34).
//!
//! RED signal: `server_adapter::InputAccumulator` does not exist yet, so this
//! target does not compile.
//!
//! The plan pins only `consume(player_id, seq) -> InputFrame` and `reset`
//! (Box 6.3). The rest of the surface below is the minimum the adapter needs to
//! reproduce the deleted shim, so it is pinned here for the implementer:
//!
//! ```text
//! InputAccumulator::new() -> Self
//! apply_input(&mut self, player_id: PlayerId, input: PlayerInput, seq: u16)
//! request_room(&mut self, player_id: PlayerId, direction: Direction)
//! max_seq(&self, player_id: PlayerId) -> u16            // 0 for an unknown id
//! consume(&mut self, player_id: PlayerId, seq: u16) -> InputFrame
//! reset(&mut self, player_id: PlayerId)                 // respawn / remove
//! ```
//!
//! Behaviour, verbatim from `ServerWorld::apply_input` (Box 4.1 body):
//! held flags overwrite (latest wins), jump/shoot OR-latch until the consuming
//! frame, only a newer seq replaces the acked one (`simulation::is_newer_seq`),
//! and one frame per player per tick carries the pending door request once.

use protocol::Direction;
use server_adapter::InputAccumulator;
use simulation::entities::player::PlayerInput;

fn held(move_left: bool, move_right: bool) -> PlayerInput {
    PlayerInput {
        move_left,
        move_right,
        ..PlayerInput::default()
    }
}

fn pressed(jump: bool, shoot: bool) -> PlayerInput {
    PlayerInput {
        jump,
        shoot,
        ..PlayerInput::default()
    }
}

#[test]
fn held_latest_wins() {
    let mut latch = InputAccumulator::new();

    latch.apply_input(7, held(true, false), 0);
    latch.apply_input(7, held(false, true), 0);

    let frame = latch.consume(7, 0);
    assert!(frame.move_right, "the latest held input wins");
    assert!(
        !frame.move_left,
        "held flags overwrite; they never OR together"
    );

    // A later packet can release the key: the latch follows the newest packet.
    latch.apply_input(7, held(false, false), 0);
    let released = latch.consume(7, 0);
    assert!(!released.move_right && !released.move_left);

    assert_eq!(released.player_id, 7);
}

#[test]
fn edges_or_latch() {
    let mut latch = InputAccumulator::new();

    // Two edges arriving before the tick OR into one consuming frame.
    latch.apply_input(7, pressed(true, false), 1);
    latch.apply_input(7, pressed(false, true), 2);

    let frame = latch.consume(7, 2);
    assert!(frame.jump, "a jump edge latches");
    assert!(frame.shoot, "a shoot edge latches in the same frame");

    let after = latch.consume(7, 2);
    assert!(
        !after.jump && !after.shoot,
        "consume clears the edges; a held edge never re-fires without a new press"
    );

    // Repeated presses of the same edge still collapse to one consumed frame.
    latch.apply_input(7, pressed(false, true), 3);
    latch.apply_input(7, pressed(false, true), 4);
    assert!(
        latch.consume(7, 4).shoot,
        "the edge is not lost between ticks"
    );
    assert!(!latch.consume(7, 4).shoot);

    // An edge latched between two ticks fires exactly on the next one.
    assert!(!latch.consume(7, 4).jump);
    latch.apply_input(7, pressed(true, false), 5);
    assert!(latch.consume(7, 5).jump);
}

#[test]
fn max_seq_uses_is_newer_seq() {
    let mut latch = InputAccumulator::new();
    assert_eq!(latch.max_seq(7), 0, "an unknown player acks seq 0");

    latch.apply_input(7, PlayerInput::default(), 5);
    assert_eq!(latch.max_seq(7), 5);

    // Older and equal sequences never overwrite the acked one.
    latch.apply_input(7, PlayerInput::default(), 3);
    latch.apply_input(7, PlayerInput::default(), 5);
    assert_eq!(latch.max_seq(7), 5);

    latch.apply_input(7, PlayerInput::default(), 10);
    assert_eq!(latch.max_seq(7), 10);

    // Wraparound uses the wrapping-aware comparison: climbing to 65534 then
    // wrapping to 1 are both "newer" by a small positive delta.
    latch.apply_input(7, PlayerInput::default(), 32_767);
    latch.apply_input(7, PlayerInput::default(), 65_534);
    assert_eq!(latch.max_seq(7), 65_534);
    latch.apply_input(7, PlayerInput::default(), 1);
    assert_eq!(latch.max_seq(7), 1, "0.. wraps past u16::MAX");

    let frame = latch.consume(7, 1);
    assert_eq!(frame.seq, 1, "the frame carries the accepted seq");
}

#[test]
fn room_request_attaches_once() {
    let mut latch = InputAccumulator::new();

    latch.request_room(7, Direction::East);

    let frame = latch.consume(7, 0);
    assert_eq!(
        frame.room,
        Some(Direction::East),
        "the pending door request rides on the next frame"
    );

    let next = latch.consume(7, 0);
    assert_eq!(next.room, None, "the request is cleared after one use");

    // The latest request wins when two arrive before the tick.
    latch.request_room(7, Direction::North);
    latch.request_room(7, Direction::South);
    assert_eq!(latch.consume(7, 0).room, Some(Direction::South));
}

#[test]
fn reset_on_respawn_and_remove() {
    let mut latch = InputAccumulator::new();

    latch.apply_input(
        7,
        PlayerInput {
            move_right: true,
            jump: true,
            shoot: true,
            ..PlayerInput::default()
        },
        5,
    );
    latch.request_room(7, Direction::East);
    assert_eq!(latch.max_seq(7), 5);

    latch.reset(7);

    let frame = latch.consume(7, 0);
    assert!(!frame.move_right, "reset drops the held flags");
    assert!(!frame.jump && !frame.shoot, "reset drops the latched edges");
    assert_eq!(frame.room, None, "reset drops the pending door request");

    // The player can latch fresh input immediately (respawn path).
    latch.apply_input(7, held(true, false), 0);
    assert!(latch.consume(7, 0).move_left);

    // Resetting an unknown player is a no-op: it must not create state.
    latch.reset(9);
    assert_eq!(latch.max_seq(9), 0);
}
