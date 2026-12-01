use glam::Vec2;

use crate::config::Config;
use crate::level::Level;
use crate::rect::Rect;
use crate::traits::Colisionable;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlayerInput {
    /// held
    pub move_left: bool,
    /// held
    pub move_right: bool,
    /// pressed (edge)
    pub jump: bool,
    /// pressed (edge). Ignored by `Player::update`; `step` owns shooting.
    pub shoot: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Player {
    pub id: u8,
    pub pos: Vec2,
    pub vel: Vec2,
    pub w: f32,
    pub h: f32,
    pub grounded: bool,
    pub dir: f32,
}

impl Colisionable for Player {
    fn get_rect(&self) -> Rect {
        Rect::new(self.pos.x, self.pos.y, self.w, self.h)
    }
}

impl Player {
    pub fn new(id: u8) -> Self {
        Self {
            id,
            pos: Vec2::new(100.0, 100.0),
            vel: Vec2::new(0.0, 0.0),
            w: 30.0,
            h: 38.0,
            grounded: false,
            dir: 1.0,
        }
    }

    /// The canonical spawn state. `World::respawn_player` keeps the per-player
    /// bookkeeping (cooldowns, acked seq) on the `PlayerState` wrapper.
    pub fn reset(&mut self) {
        *self = Self::new(self.id);
    }

    /// Movement only. `input.shoot` is ignored here: shooting is a `step`
    /// concern (phase 5), so a replayed prediction frame never spawns a bullet.
    ///
    /// Operation order is the legacy one and is load-bearing for parity: zero
    /// `vel.x`, apply held move, edge jump, update `dir`, gravity, X
    /// move/collide, Y move/collide, recompute `grounded`.
    pub fn update(&mut self, dt: f32, level: &Level, input: PlayerInput, config: &Config) {
        self.vel.x = 0.0;
        if input.move_right {
            self.vel.x = config.move_speed * dt;
        }
        if input.move_left {
            self.vel.x = -config.move_speed * dt;
        }

        if input.jump && self.grounded {
            self.vel.y = config.jump_force * dt;
        }

        // direction
        if input.move_right {
            self.dir = 1.0;
        }
        if input.move_left {
            self.dir = -1.0;
        }

        self.vel.y += config.gravity * dt;

        // X axis
        self.pos.x += self.vel.x;
        if level.colision(self.pos.x, self.pos.y, self.w, self.h) {
            self.pos.x -= self.vel.x;
        }

        // Y axis
        self.pos.y += self.vel.y;
        if level.colision(self.pos.x, self.pos.y, self.w, self.h) {
            self.pos.y -= self.vel.y;
            self.vel.y = 0.0;
        }

        self.grounded = level.grounded(self.get_rect());
    }
}

#[cfg(test)]
mod tests {
    use super::{Player, PlayerInput};
    use crate::config::Config;
    use crate::level::Level;
    use crate::types::{EntityType, TileType};

    // NOTE: the fixture uses a 12x12 empty grid (480x480 px) so the player's
    // (100,100) spawn with w=30/h=38 is fully in bounds. A 3x3 grid (120x120 px)
    // would leave the player out of bounds, which `colision` (via `solid_point`)
    // treats as solid — permanently stuck, rolling back every move/jump/shoot.
    fn empty_level() -> Level {
        Level::new(
            vec![vec![TileType::Empty; 12]; 12],
            vec![vec![EntityType::Empty; 12]; 12],
        )
    }

    #[test]
    fn player_input_move_right_moves_right() {
        let mut player = Player::new(0);
        let level = empty_level();
        let input = PlayerInput {
            move_right: true,
            ..Default::default()
        };
        player.update(1.0 / 60.0, &level, input, &Config::default());

        assert!(player.pos.x > 100.0);
        assert_eq!(player.dir, 1.0);
    }

    #[test]
    fn player_input_move_left_moves_left() {
        let mut player = Player::new(0);
        let level = empty_level();
        let input = PlayerInput {
            move_left: true,
            ..Default::default()
        };
        player.update(1.0 / 60.0, &level, input, &Config::default());

        assert_eq!(player.dir, -1.0);
        assert!(player.pos.x < 100.0);
    }

    #[test]
    fn player_input_jump_when_grounded_moves_up() {
        let mut player = Player::new(0);
        player.grounded = true;
        let level = empty_level();
        let input = PlayerInput {
            jump: true,
            ..Default::default()
        };
        player.update(1.0 / 60.0, &level, input, &Config::default());

        assert!(player.pos.y < 100.0);
    }

    #[test]
    fn player_input_jump_ignored_when_airborne() {
        let mut player = Player::new(0);
        player.grounded = false;
        let level = empty_level();
        let input = PlayerInput {
            jump: true,
            ..Default::default()
        };
        player.update(1.0 / 60.0, &level, input, &Config::default());

        assert!(player.pos.y > 100.0);
    }

    #[test]
    fn player_input_shoot_does_not_move_horizontally() {
        let mut player = Player::new(0);
        let level = empty_level();
        let input = PlayerInput {
            shoot: true,
            ..Default::default()
        };
        player.update(1.0 / 60.0, &level, input, &Config::default());

        assert_eq!(player.pos.x, 100.0);
        assert_eq!(player.vel.x, 0.0);
    }

    #[test]
    fn reset_restores_the_canonical_spawn() {
        let mut player = Player::new(3);
        player.pos = glam::Vec2::new(500.0, 300.0);
        player.vel = glam::Vec2::new(-10.0, 20.0);
        player.dir = -1.0;
        player.grounded = true;

        player.reset();

        assert_eq!(player.id, 3);
        assert_eq!(player.pos, glam::Vec2::new(100.0, 100.0));
        assert_eq!(player.vel, glam::Vec2::ZERO);
        assert_eq!(player.dir, 1.0);
        assert!(!player.grounded);
    }
}
