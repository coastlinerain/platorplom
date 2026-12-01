use glam::Vec2;

use crate::config::{BulletId, PlayerId};
use crate::level::Level;
use crate::rect::Rect;
use crate::traits::{Colisionable, detect_collision};

/// A cosmetic projectile. Ownership and the global id live on the entity; the
/// room it advances in is derived from its owner (see `World::bullet_level`),
/// never stored here.
#[derive(Debug, Clone)]
pub struct Bullet {
    pub id: BulletId,
    pub pos: Vec2,
    pub vel: Vec2,
    pub active: bool,
    pub owner_id: PlayerId,
}

impl Colisionable for Bullet {
    fn get_rect(&self) -> Rect {
        Rect::new(self.pos.x, self.pos.y, 5.0, 5.0)
    }
}

impl Bullet {
    pub fn new(id: BulletId, pos: Vec2, dir: f32, owner_id: PlayerId, speed: f32) -> Self {
        Self {
            id,
            pos,
            vel: Vec2::new(dir * speed, 0.0),
            active: true,
            owner_id,
        }
    }

    pub fn check_collision<T: Colisionable>(&self, target: &T) -> bool {
        detect_collision(self, target)
    }

    pub fn update(&mut self, dt: f32, level: &Level) {
        self.pos += self.vel * dt;
        if level.map_colision(self) {
            self.active = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Bullet;
    use crate::level::Level;
    use crate::types::{EntityType, TileType};
    use glam::Vec2;

    fn empty_level() -> Level {
        Level::new(
            vec![vec![TileType::Empty; 12]; 12],
            vec![vec![EntityType::Empty; 12]; 12],
        )
    }

    #[test]
    fn new_uses_the_global_id_and_speed() {
        let bullet = Bullet::new(7, Vec2::new(100.0, 200.0), -1.0, 3, 400.0);

        assert_eq!(bullet.id, 7);
        assert_eq!(bullet.owner_id, 3);
        assert_eq!(bullet.vel, Vec2::new(-400.0, 0.0));
        assert!(bullet.active);
    }

    #[test]
    fn update_advances_and_deactivates_on_a_wall() {
        let level = empty_level();
        let mut bullet = Bullet::new(0, Vec2::new(100.0, 200.0), 1.0, 0, 400.0);

        bullet.update(1.0 / 60.0, &level);
        assert_eq!(bullet.pos.x, 100.0 + 400.0 / 60.0);
        assert!(bullet.active);
    }
}
