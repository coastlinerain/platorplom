//! The deterministic world state and the one update entry point, `step`.
//!
//! `World` owns only dynamic state plus the static map data (`levels`,
//! `room_graph`, `config`). ID-keyed collections are `BTreeMap`s so iteration
//! order is deterministic without a sort at every use (AC-7). The only way this
//! state advances is `step(world, inputs)`; the lifecycle methods are the
//! adapter-called edges (join/leave/respawn/teleport/spawn bullet), and
//! `apply_snapshot` is the test/staging hook.

use std::collections::BTreeMap;

use glam::Vec2;

use crate::config::{BulletId, Config, PlayerId, TICK_DT};
use crate::entities::bullet::Bullet;
use crate::entities::player::Player;
use crate::input::InputFrame;
use crate::level::Level;
use crate::maps::Map;
use crate::output::{BulletSpawn, InputAck, PlayerHit, RoomChange, SimulationOutput};
use crate::rect::Rect;
use crate::room_graph::{RoomCoords, RoomGraph};
use crate::snapshot::{BulletSnapshot, PlayerSnapshot, WorldSnapshot};

/// One spawned player plus its per-player tick bookkeeping.
struct PlayerState {
    player: Player,
    room: RoomCoords,
    last_input_seq: u16,
    shoot_cooldown: u8,
    room_change_cooldown: u8,
}

/// The whole simulation state. Fields are private on purpose: a snapshot is the
/// only state-transfer value, so there is no `&mut` view that could skip `step`.
pub struct World {
    players: BTreeMap<PlayerId, PlayerState>,
    bullets: BTreeMap<BulletId, Bullet>,
    levels: Vec<Vec<Level>>,
    room_graph: RoomGraph,
    config: Config,
    tick: u64,
    next_bullet_id: BulletId,
}

impl World {
    pub fn new(config: Config) -> Self {
        Self::with_map(Map::new(), config)
    }

    pub fn with_map(map: Map, config: Config) -> Self {
        let levels: Vec<Vec<Level>> = map
            .grids
            .into_iter()
            .zip(map.data)
            .map(|(grid_row, data_row)| {
                grid_row
                    .into_iter()
                    .zip(data_row)
                    .map(|(grid, data)| Level::new(grid, data))
                    .collect()
            })
            .collect();

        Self {
            players: BTreeMap::new(),
            bullets: BTreeMap::new(),
            levels,
            room_graph: RoomGraph::new(),
            config,
            tick: 0,
            next_bullet_id: 0,
        }
    }

    // -----------------------------------------------------------------------
    // Lifecycle (adapter-called, outside `step`)
    // -----------------------------------------------------------------------

    /// Insert a canonical player. Returns `false` for an already-spawned id.
    pub fn spawn_player(&mut self, id: PlayerId) -> bool {
        if self.players.contains_key(&id) {
            return false;
        }

        self.players.insert(
            id,
            PlayerState {
                player: Player::new(id),
                room: (0, 0),
                last_input_seq: 0,
                shoot_cooldown: 0,
                room_change_cooldown: 0,
            },
        );
        true
    }

    /// Remove a spawned player. Their bullets stay (they expire naturally).
    pub fn remove_player(&mut self, id: PlayerId) -> bool {
        self.players.remove(&id).is_some()
    }

    /// Canonical respawn: room `(0,0)`, spawn position/velocity/dir/grounded,
    /// the victim's bullets dropped. Cooldowns and the acked seq are preserved.
    pub fn respawn_player(&mut self, id: PlayerId) -> bool {
        let Some(state) = self.players.get_mut(&id) else {
            return false;
        };

        state.player = Player::new(id);
        state.room = (0, 0);
        // `last_input_seq` and both cooldowns are intentionally preserved.
        self.bullets.retain(|_, bullet| bullet.owner_id != id);
        true
    }

    /// Insert an authoritative bullet spawn. Dedupe is by id: re-applying a
    /// spawn (a `reliable_ordered` duplicate) is a no-op, and a *different*
    /// position for a known id is ignored. That is accepted because the server
    /// sends each spawn exactly once, there is no bullet-position packet to
    /// resync from, and bullets are cosmetic.
    pub fn spawn_bullet(&mut self, spawn: &BulletSpawn) {
        let speed = self.config.bullet_speed;
        self.bullets.entry(spawn.bullet_id).or_insert_with(|| {
            Bullet::new(
                spawn.bullet_id,
                Vec2::new(spawn.x, spawn.y),
                spawn.dir,
                spawn.owner_id,
                speed,
            )
        });
    }

    pub fn clear_bullets(&mut self) {
        self.bullets.clear();
    }

    /// Adopt `room`/`pos` even when `room` is outside the matrix; `grounded` is
    /// recomputed through the `level` fallback, so this never index-panics.
    /// Unknown ids are a no-op. Direction, cooldowns, seq and bullets are kept.
    pub fn teleport_player(&mut self, id: PlayerId, room: RoomCoords, pos: Vec2) {
        let Some((w, h)) = self
            .players
            .get(&id)
            .map(|state| (state.player.w, state.player.h))
        else {
            return;
        };

        let grounded = self.level(room).grounded(Rect::new(pos.x, pos.y, w, h));

        if let Some(state) = self.players.get_mut(&id) {
            state.player.pos = pos;
            state.player.vel = Vec2::ZERO;
            state.player.grounded = grounded;
            state.room = room;
        }
    }

    // -----------------------------------------------------------------------
    // State transfer
    // -----------------------------------------------------------------------

    pub fn snapshot(&self) -> WorldSnapshot {
        WorldSnapshot {
            tick: self.tick,
            players: self
                .players
                .values()
                .map(|state| PlayerSnapshot {
                    id: state.player.id,
                    pos: state.player.pos,
                    vel: state.player.vel,
                    w: state.player.w,
                    h: state.player.h,
                    dir: state.player.dir,
                    grounded: state.player.grounded,
                    room: state.room,
                    last_input_seq: state.last_input_seq,
                    shoot_cooldown: state.shoot_cooldown,
                    room_change_cooldown: state.room_change_cooldown,
                })
                .collect(),
            bullets: self
                .bullets
                .values()
                .filter(|bullet| bullet.active)
                .map(|bullet| BulletSnapshot {
                    id: bullet.id,
                    pos: bullet.pos,
                    vel: bullet.vel,
                    owner_id: bullet.owner_id,
                })
                .collect(),
            next_bullet_id: self.next_bullet_id,
        }
    }

    /// Replace the whole dynamic state (players, bullets, tick, allocator).
    /// The static map/config stay this world's, so a snapshot is portable.
    pub fn apply_snapshot(&mut self, snapshot: &WorldSnapshot) {
        self.tick = snapshot.tick;
        self.next_bullet_id = snapshot.next_bullet_id;

        self.players = snapshot
            .players
            .iter()
            .map(|player| {
                (
                    player.id,
                    PlayerState {
                        player: Player {
                            id: player.id,
                            pos: player.pos,
                            vel: player.vel,
                            w: player.w,
                            h: player.h,
                            grounded: player.grounded,
                            dir: player.dir,
                        },
                        room: player.room,
                        last_input_seq: player.last_input_seq,
                        shoot_cooldown: player.shoot_cooldown,
                        room_change_cooldown: player.room_change_cooldown,
                    },
                )
            })
            .collect();

        self.bullets = snapshot
            .bullets
            .iter()
            .map(|bullet| {
                (
                    bullet.id,
                    Bullet {
                        id: bullet.id,
                        pos: bullet.pos,
                        vel: bullet.vel,
                        active: true,
                        owner_id: bullet.owner_id,
                    },
                )
            })
            .collect();
    }

    pub fn from_snapshot(snapshot: &WorldSnapshot, config: Config) -> Self {
        let mut world = Self::new(config);
        world.apply_snapshot(snapshot);
        world
    }

    // -----------------------------------------------------------------------
    // Accessors and crate-private helpers
    // -----------------------------------------------------------------------

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// The room a bullet advances in, by the B8 precedence: the owner's room,
    /// else the lowest-id spawned player's room, else `None` (drop the bullet).
    /// Returns a `RoomCoords` value, not a `&Level`, so the borrow ends before
    /// phase 7 takes `&mut self.bullets`.
    pub(crate) fn bullet_level(&self, bullet: &Bullet) -> Option<RoomCoords> {
        if let Some(owner) = self.players.get(&bullet.owner_id) {
            return Some(owner.room);
        }
        self.players.values().next().map(|state| state.room)
    }

    /// Room→level resolution with the legacy fallback: an out-of-range room
    /// resolves to `levels[0][0]` instead of index-panicking.
    pub(crate) fn level(&self, room: RoomCoords) -> &Level {
        level_at(&self.levels, room)
    }

    /// Reconcile application: adopt a correction unless its rect is solid in the
    /// target level (R7-MA fallback included). Returns whether it was applied.
    pub(crate) fn apply_correction(
        &mut self,
        id: PlayerId,
        room: RoomCoords,
        pos: Vec2,
        dir: f32,
    ) -> bool {
        let Some((w, h)) = self
            .players
            .get(&id)
            .map(|state| (state.player.w, state.player.h))
        else {
            return false;
        };

        if self
            .level(room)
            .solid_in_rect(Rect::new(pos.x, pos.y, w, h))
        {
            return false;
        }

        if let Some(state) = self.players.get_mut(&id) {
            state.room = room;
            state.player.pos = pos;
            state.player.dir = dir;
        }
        true
    }

    /// Deterministic global bullet-id allocator: start at `next_bullet_id` and
    /// scan forward, wrapping, for a free id. `None` only if all 65,536 ids are
    /// occupied (practically impossible).
    fn allocate_bullet_id(&mut self) -> Option<BulletId> {
        let start = self.next_bullet_id;
        let mut id = start;

        loop {
            if !self.bullets.contains_key(&id) {
                self.next_bullet_id = id.wrapping_add(1);
                return Some(id);
            }
            id = id.wrapping_add(1);
            if id == start {
                return None;
            }
        }
    }
}

/// Free room→level resolver so phase 3 and phase 7 can borrow `&world.levels`
/// alongside `&mut world.players`/`&mut world.bullets` (disjoint fields). A
/// `&self` method would borrow all of `World` and conflict with the mutable
/// iteration.
pub(crate) fn level_at(levels: &[Vec<Level>], room: RoomCoords) -> &Level {
    levels
        .get(room.1 as usize)
        .and_then(|row| row.get(room.0 as usize))
        .unwrap_or(&levels[0][0])
}

/// The one update entry point. See the spec's exact phase table; phases are
/// ordered and each borrow is released before the next mutable pass.
pub fn step(world: &mut World, inputs: &[InputFrame]) -> SimulationOutput {
    // Phase 1 — tick cooldowns, players ascending id.
    for state in world.players.values_mut() {
        state.shoot_cooldown = state.shoot_cooldown.saturating_sub(1);
        state.room_change_cooldown = state.room_change_cooldown.saturating_sub(1);
    }

    // Phase 2 — normalize inputs: stable sort by player id, duplicates
    // last-wins, unknown ids dropped. No implicit spawn.
    let mut ordered: Vec<InputFrame> = inputs.to_vec();
    ordered.sort_by_key(|frame| frame.player_id);

    let mut frames: BTreeMap<PlayerId, InputFrame> = BTreeMap::new();
    for frame in ordered {
        if world.players.contains_key(&frame.player_id) {
            frames.insert(frame.player_id, frame);
        }
    }

    // `seq` is metadata: it updates `last_input_seq` via the wrapping-aware
    // comparison and never affects physics (AC-14).
    for (&id, frame) in &frames {
        if let Some(state) = world.players.get_mut(&id) {
            if crate::is_newer_seq(frame.seq, state.last_input_seq) {
                state.last_input_seq = frame.seq;
            }
        }
    }

    // Phase 3 — movement, players ascending id.
    for (&id, state) in &mut world.players {
        let input = frames
            .get(&id)
            .map(|frame| frame.to_player_input())
            .unwrap_or_default();
        let level = level_at(&world.levels, state.room);
        state.player.update(TICK_DT, level, input, &world.config);
    }

    // Phase 4 — room changes, players ascending id.
    let mut room_changes: Vec<RoomChange> = Vec::new();
    for (&id, frame) in &frames {
        let Some(direction) = frame.room else {
            continue;
        };
        let Some((from, rect, cooldown)) = world.players.get(&id).map(|state| {
            (
                state.room,
                Rect::new(
                    state.player.pos.x,
                    state.player.pos.y,
                    state.player.w,
                    state.player.h,
                ),
                state.room_change_cooldown,
            )
        }) else {
            continue;
        };

        if cooldown > 0 {
            // Silently dropped: no event, no re-arm.
            continue;
        }

        let armed = world.config.room_change_cooldown_ticks;
        let door = if world
            .room_graph
            .can_enter(from, direction, rect, &world.config)
        {
            world.room_graph.door(from, direction)
        } else {
            None
        };

        match door {
            Some(door) => {
                world.teleport_player(id, door.target, Vec2::new(door.entry.0, door.entry.1));
                if let Some(state) = world.players.get_mut(&id) {
                    state.room_change_cooldown = armed;
                }
                room_changes.push(RoomChange {
                    player_id: id,
                    accepted: true,
                    room: door.target,
                    pos: door.entry,
                });
            }
            None => {
                if let Some(state) = world.players.get_mut(&id) {
                    state.room_change_cooldown = armed;
                }
                room_changes.push(RoomChange {
                    player_id: id,
                    accepted: false,
                    room: from,
                    pos: (rect.x, rect.y),
                });
            }
        }
    }

    // Phase 5 — shots, requests ascending player id.
    struct ShootRequest {
        player_id: PlayerId,
        spawn_x: f32,
        spawn_y: f32,
        dir: f32,
        seq: u16,
        room: RoomCoords,
    }

    let mut requests: Vec<ShootRequest> = Vec::new();
    for (&id, frame) in &frames {
        if !frame.shoot {
            continue;
        }
        let Some(state) = world.players.get(&id) else {
            continue;
        };
        if state.shoot_cooldown > 0 {
            continue;
        }

        requests.push(ShootRequest {
            player_id: id,
            spawn_x: state.player.pos.x + state.player.w / 2.0,
            spawn_y: state.player.pos.y + state.player.h / 2.0,
            dir: state.player.dir,
            seq: frame.seq,
            room: state.room,
        });
    }

    let armed = world.config.shoot_cooldown_ticks;
    for request in &requests {
        if let Some(state) = world.players.get_mut(&request.player_id) {
            // Armed at fire time and not decremented this tick; phase 1 of the
            // next tick starts the countdown (fire at N, again at N+5).
            state.shoot_cooldown = armed;
        }
    }

    let mut bullet_spawns: Vec<BulletSpawn> = Vec::new();
    let mut player_hits: Vec<PlayerHit> = Vec::new();
    let bullet_speed = world.config.bullet_speed;

    for request in &requests {
        let hit = raycast_player(
            &world.players,
            &world.levels,
            request.player_id,
            request.room,
            request.spawn_x,
            request.spawn_y,
            request.dir,
        );

        let Some(bullet_id) = world.allocate_bullet_id() else {
            continue;
        };
        let x = hit.map_or(request.spawn_x, |(_, hit_x)| hit_x);

        bullet_spawns.push(BulletSpawn {
            bullet_id,
            x,
            y: request.spawn_y,
            dir: request.dir,
            owner_id: request.player_id,
            seq: request.seq,
        });

        match hit {
            Some((victim_id, _)) => {
                // One death per victim per tick, credited to the lowest
                // shooter id (requests are already ascending).
                if !player_hits.iter().any(|hit| hit.victim_id == victim_id) {
                    player_hits.push(PlayerHit {
                        shooter_id: request.player_id,
                        victim_id,
                    });
                }
            }
            None => {
                // A miss persists the bullet at the origin; phase 7 advances it
                // in the same tick.
                world.bullets.entry(bullet_id).or_insert_with(|| {
                    Bullet::new(
                        bullet_id,
                        Vec2::new(request.spawn_x, request.spawn_y),
                        request.dir,
                        request.player_id,
                        bullet_speed,
                    )
                });
            }
        }
    }

    // Phase 6 — respawn victims (last state-mutating phase).
    let mut respawns: Vec<PlayerId> = player_hits.iter().map(|hit| hit.victim_id).collect();
    for &victim in &respawns {
        world.respawn_player(victim);
    }

    // Phase 7 — advance active bullets, ascending bullet id.
    let bullet_ids: Vec<BulletId> = world.bullets.keys().copied().collect();
    for id in bullet_ids {
        let room = match world.bullets.get(&id) {
            Some(bullet) => world.bullet_level(bullet),
            None => continue,
        };

        match room {
            Some(room) => {
                let level = level_at(&world.levels, room);
                if let Some(bullet) = world.bullets.get_mut(&id) {
                    bullet.update(TICK_DT, level);
                }
            }
            None => {
                if let Some(bullet) = world.bullets.get_mut(&id) {
                    bullet.active = false;
                }
            }
        }
    }
    world.bullets.retain(|_, bullet| bullet.active);

    // Phase 8 — tick increment.
    world.tick = world.tick.wrapping_add(1);

    // Phase 9 — output, every vector sorted by its id.
    let acked_inputs: Vec<InputAck> = frames
        .iter()
        .map(|(&player_id, frame)| InputAck {
            player_id,
            seq: frame.seq,
        })
        .collect();

    bullet_spawns.sort_by_key(|spawn| spawn.bullet_id);
    player_hits.sort_by_key(|hit| hit.victim_id);
    respawns.sort_unstable();
    room_changes.sort_by_key(|change| change.player_id);

    SimulationOutput {
        tick: world.tick,
        acked_inputs,
        bullet_spawns,
        player_hits,
        respawns,
        room_changes,
    }
}

/// The adapter-facing snapshot wrapper (`simulation::snapshot(&world)`).
pub fn snapshot(world: &World) -> WorldSnapshot {
    world.snapshot()
}

/// Horizontal hitscan from a shooter's post-movement bullet origin. Victims in
/// the shooter's room are visited ascending id; nearest distance wins and a
/// strict `<` keeps the lower victim id on a tie. Walls occlude.
fn raycast_player(
    players: &BTreeMap<PlayerId, PlayerState>,
    levels: &[Vec<Level>],
    shooter_id: PlayerId,
    shooter_room: RoomCoords,
    spawn_x: f32,
    spawn_y: f32,
    dir: f32,
) -> Option<(PlayerId, f32)> {
    let level = level_at(levels, shooter_room);

    let mut victims: Vec<PlayerId> = players
        .iter()
        .filter(|(id, state)| **id != shooter_id && state.room == shooter_room)
        .map(|(id, _)| *id)
        .collect();
    victims.sort_unstable();

    let mut best: Option<(PlayerId, f32, f32)> = None; // (victim, distance, hit_x)

    for victim_id in victims {
        let Some(state) = players.get(&victim_id) else {
            continue;
        };
        let victim = &state.player;

        let cx = victim.pos.x + victim.w / 2.0;
        let cy = victim.pos.y + victim.h / 2.0;
        let left = cx - victim.w / 2.0;
        let right = cx + victim.w / 2.0;

        // Inclusive vertical overlap with the ray `y = spawn_y`.
        if spawn_y < cy - victim.h / 2.0 || spawn_y > cy + victim.h / 2.0 {
            continue;
        }

        let (near_edge, far_edge) = if dir >= 0.0 {
            (left, right)
        } else {
            (right, left)
        };
        let d_near = (near_edge - spawn_x) * dir;
        let d_far = (far_edge - spawn_x) * dir;

        // The whole rect is behind the origin.
        if d_far < 0.0 {
            continue;
        }

        // Overlapping the victim clamps to distance 0 -> hit at the origin.
        let distance = d_near.max(0.0);
        let hit_x = spawn_x + dir * distance;

        if level.solid_between(spawn_x, hit_x, spawn_y) {
            continue;
        }

        let replace = match best {
            Some((_, best_distance, _)) => distance < best_distance,
            None => true,
        };
        if replace {
            best = Some((victim_id, distance, hit_x));
        }
    }

    best.map(|(victim_id, _, hit_x)| (victim_id, hit_x))
}

#[cfg(test)]
mod tests {
    use super::World;
    use crate::config::Config;
    use crate::entities::bullet::Bullet;
    use crate::rect::Rect;
    use glam::Vec2;

    /// The B8 helper, including the branch only `step` cannot reach from a
    /// public test: a world with no players resolves no room (`None`).
    #[test]
    fn bullet_level_uses_owner_room_then_lowest_id() {
        let mut world = World::new(Config::default());
        let bullet = Bullet::new(0, Vec2::new(0.0, 0.0), 1.0, 99, 400.0);

        // Branch 3: no players at all.
        assert_eq!(world.bullet_level(&bullet), None);

        world.spawn_player(4);
        world.teleport_player(4, (1, 0), Vec2::new(100.0, 100.0));

        // Branch 2: an absent owner falls back to the lowest-id player.
        assert_eq!(world.bullet_level(&bullet), Some((1, 0)));

        world.spawn_player(0);
        world.teleport_player(0, (0, 1), Vec2::new(100.0, 100.0));

        // The lowest-id spawned player is now 0.
        assert_eq!(world.bullet_level(&bullet), Some((0, 1)));

        // Branch 1: a spawned owner always wins over the lowest id.
        let owned = Bullet::new(1, Vec2::new(0.0, 0.0), 1.0, 4, 400.0);
        assert_eq!(world.bullet_level(&owned), Some((1, 0)));
    }

    /// R7-MA: an out-of-range room resolves to `levels[0][0]` by pointer, and
    /// the teleport recomputes `grounded` from that fallback instead of
    /// index-panicking.
    #[test]
    fn out_of_range_room_falls_back_to_origin() {
        let mut world = World::new(Config::default());
        world.spawn_player(0);

        world.teleport_player(0, (255, 255), Vec2::new(100.0, 100.0));

        let snapshot = world.snapshot();
        assert_eq!(snapshot.players[0].room, (255, 255));
        assert!(std::ptr::eq(world.level((255, 255)), world.level((0, 0))));
        assert_eq!(
            snapshot.players[0].grounded,
            world
                .level((0, 0))
                .grounded(Rect::new(100.0, 100.0, 30.0, 38.0))
        );
    }
}
