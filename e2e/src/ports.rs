//! Scripted input + frame capture for the e2e harness.
//!
//! Task 5 (Box 5.1) moves the sticky-edge algorithm out of the deleted legacy
//! client predictor into this harness-owned script. The behaviour is the legacy
//! one verbatim: a single press produces exactly three `true` frames.
//!
//! The `InputSource` adapter wrappers (`SharedInput`, `RecordingRenderer`) land
//! in Box 7.5 together with the `client-adapter` port implementations; this
//! module stays adapter-free through Task 5.

use protocol::Direction;
use simulation::input::InputIntent;

/// Sticky edge helper for unreliable input transport.
///
/// Models the inline sticky logic:
///   1. If pressed: set sticky = 3.
///   2. flag = sticky > 0.
///   3. If sticky > 0: decrement.
///
/// Returns `(should_send, new_sticky)`. Produces exactly 3 frames of `true` per
/// press.
pub fn advance_sticky(sticky: u8, pressed: bool) -> (bool, u8) {
    let sticky = if pressed { 3 } else { sticky };
    let flag = sticky > 0;
    let next = if sticky > 0 { sticky - 1 } else { 0 };
    (flag, next)
}

/// Per-client scripted input state. The harness stages held keys and one-shot
/// presses, then asks for the next tick's `InputIntent` in the prediction step.
#[derive(Debug, Default)]
pub struct ScriptedInput {
    held_left: bool,
    held_right: bool,
    jump_sticky: u8,
    shoot_sticky: u8,
    jump_pressed: bool,
    shoot_pressed: bool,
    pending_room: Option<Direction>,
}

impl ScriptedInput {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_held(&mut self, left: bool, right: bool) {
        self.held_left = left;
        self.held_right = right;
    }

    pub fn press_jump(&mut self) {
        self.jump_pressed = true;
    }

    pub fn press_shoot(&mut self) {
        self.shoot_pressed = true;
    }

    pub fn request_room(&mut self, direction: Direction) {
        self.pending_room = Some(direction);
    }

    /// Produce this tick's intent and advance the sticky edges. One-shot
    /// presses are consumed; held flags persist until `set_held` changes them.
    pub fn next_intent(&mut self) -> InputIntent {
        let (jump, jump_sticky) = advance_sticky(self.jump_sticky, self.jump_pressed);
        let (shoot, shoot_sticky) = advance_sticky(self.shoot_sticky, self.shoot_pressed);
        self.jump_sticky = jump_sticky;
        self.shoot_sticky = shoot_sticky;
        self.jump_pressed = false;
        self.shoot_pressed = false;

        InputIntent {
            move_left: self.held_left,
            move_right: self.held_right,
            jump,
            shoot,
            room: self.pending_room.take(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ScriptedInput, advance_sticky};

    /// Task 5 keeps the legacy sticky behaviour verbatim: three frames per press.
    #[test]
    fn advance_sticky_press_produces_three_frames() {
        let (first, sticky) = advance_sticky(0, true);
        assert!(first);
        let (second, sticky) = advance_sticky(sticky, false);
        assert!(second);
        let (third, sticky) = advance_sticky(sticky, false);
        assert!(third);
        let (fourth, _) = advance_sticky(sticky, false);
        assert!(!fourth);
    }

    #[test]
    fn scripted_input_consumes_a_press_once_and_keeps_held_flags() {
        let mut input = ScriptedInput::new();
        input.set_held(false, true);
        input.press_jump();

        let first = input.next_intent();
        assert!(first.move_right);
        assert!(first.jump);

        let second = input.next_intent();
        assert!(second.move_right, "held flags persist");
        assert!(second.jump, "the sticky window keeps the edge alive");

        let fourth = {
            input.next_intent();
            input.next_intent()
        };
        assert!(!fourth.jump, "the sticky window expires after three frames");
    }
}
