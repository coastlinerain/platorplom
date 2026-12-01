//! Player input types.
//!
//! `InputIntent` is what an `InputSource` samples from the hardware;
//! `InputFrame` is what `step` receives. The frame is a pure, serializable
//! value with no float and no timestamp: sequence numbers order it, so the
//! deterministic core never reads a clock.

use protocol::Direction;

use crate::config::PlayerId;
use crate::entities::player::PlayerInput;

/// Raw, unsampled intent for one tick. The adapter assigns the sequence number
/// when it turns this into an `InputFrame`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputIntent {
    pub move_left: bool,
    pub move_right: bool,
    pub jump: bool,
    pub shoot: bool,
    /// Door request for this tick, if any. Not part of `PlayerInput`: a room
    /// change is a `step` concern, not a movement concern.
    pub room: Option<Direction>,
}

/// One player's input for exactly one tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InputFrame {
    pub player_id: PlayerId,
    pub seq: u16,
    pub move_left: bool,
    pub move_right: bool,
    pub jump: bool,
    pub shoot: bool,
    pub room: Option<Direction>,
}

impl InputFrame {
    pub fn from_intent(player_id: PlayerId, seq: u16, intent: InputIntent) -> Self {
        Self {
            player_id,
            seq,
            move_left: intent.move_left,
            move_right: intent.move_right,
            jump: intent.jump,
            shoot: intent.shoot,
            room: intent.room,
        }
    }

    /// The movement/jump/shoot projection `Player::update` consumes. The door
    /// request is intentionally dropped: movement never changes rooms.
    pub fn to_player_input(&self) -> PlayerInput {
        PlayerInput {
            move_left: self.move_left,
            move_right: self.move_right,
            jump: self.jump,
            shoot: self.shoot,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{InputFrame, InputIntent};
    use protocol::Direction;

    #[test]
    fn from_intent_copies_every_field() {
        let intent = InputIntent {
            move_left: true,
            move_right: false,
            jump: true,
            shoot: true,
            room: Some(Direction::North),
        };

        let frame = InputFrame::from_intent(7, 300, intent);

        assert_eq!(frame.player_id, 7);
        assert_eq!(frame.seq, 300);
        assert_eq!(frame.move_left, intent.move_left);
        assert_eq!(frame.move_right, intent.move_right);
        assert_eq!(frame.jump, intent.jump);
        assert_eq!(frame.shoot, intent.shoot);
        assert_eq!(frame.room, intent.room);
    }

    #[test]
    fn to_player_input_keeps_movement_and_drops_room() {
        let frame = InputFrame {
            player_id: 1,
            seq: 2,
            move_left: true,
            move_right: true,
            jump: true,
            shoot: true,
            room: Some(Direction::South),
        };

        let input = frame.to_player_input();

        assert!(input.move_left);
        assert!(input.move_right);
        assert!(input.jump);
        assert!(input.shoot);
    }
}
