//! Box 3.3/3.6 — AC-21, D10: a snapshot is complete enough to continue
//! deterministically.
//!
//! `from_snapshot` is `World::new(config)` + `apply_snapshot`, and the map is
//! rebuilt from `Map::new()`, so a restored world must produce the same future
//! as the uninterrupted one — byte for byte.

mod common;

use glam::Vec2;
use simulation::World;
use simulation::config::Config;
use simulation::{snapshot, step};

const PLAYERS: [u8; 2] = [0, 1];

fn staged_world() -> World {
    let mut world = common::world();
    common::stage_player(&mut world, 0, Vec2::new(100.0, 100.0), 1.0, false, (0, 0));
    common::stage_player(&mut world, 1, Vec2::new(400.0, 200.0), -1.0, false, (0, 0));
    // A bullet in flight, so the round-trip also covers bullet state.
    world.spawn_bullet(&simulation::output::BulletSpawn {
        bullet_id: 0,
        x: 300.0,
        y: 130.0,
        dir: 1.0,
        owner_id: 0,
        seq: 0,
    });
    world
}

#[test]
fn restore_and_continue_matches_uninterrupted() {
    let mut uninterrupted = staged_world();

    for tick in 1..=120u64 {
        let frames = common::scripted_frames(tick, &PLAYERS, tick as u16);
        step(&mut uninterrupted, &frames);
    }

    // `snapshot` is the adapter-facing free function; `World::snapshot` is the
    // method form. Both must agree before the transfer.
    let recorded = snapshot(&uninterrupted);
    assert_eq!(recorded, uninterrupted.snapshot());
    assert_eq!(recorded.tick, 120);

    let mut restored = World::from_snapshot(&recorded, Config::default());
    assert_eq!(restored.tick(), 120);
    assert_eq!(
        common::canonical_text(&restored),
        common::canonical_text(&uninterrupted),
        "the restored world starts from identical state"
    );

    for tick in 121..=240u64 {
        let frames = common::scripted_frames(tick, &PLAYERS, tick as u16);
        step(&mut uninterrupted, &frames);
        step(&mut restored, &frames);

        assert_eq!(
            common::canonical_text(&restored),
            common::canonical_text(&uninterrupted),
            "restored and uninterrupted worlds diverged at tick {tick}"
        );
    }

    assert_eq!(restored.tick(), 240);
    assert_eq!(
        common::fnv1a64(common::canonical_text(&restored).as_bytes()),
        common::fnv1a64(common::canonical_text(&uninterrupted).as_bytes())
    );
}

/// The same guarantee through `new` + `apply_snapshot`, the only staging hook
/// tests get (there is no public `players_mut`).
#[test]
fn apply_snapshot_matches_from_snapshot() {
    let mut original = staged_world();
    for tick in 1..=30u64 {
        step(
            &mut original,
            &common::scripted_frames(tick, &PLAYERS, tick as u16),
        );
    }

    let recorded = snapshot(&original);

    let mut from = World::from_snapshot(&recorded, Config::default());
    let mut applied = World::new(Config::default());
    applied.apply_snapshot(&recorded);

    assert_eq!(
        common::canonical_text(&from),
        common::canonical_text(&applied)
    );

    for tick in 31..=90u64 {
        let frames = common::scripted_frames(tick, &PLAYERS, tick as u16);
        step(&mut from, &frames);
        step(&mut applied, &frames);
        assert_eq!(
            common::canonical_text(&from),
            common::canonical_text(&applied)
        );
    }
}
