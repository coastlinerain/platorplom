//! Box 3.6 — determinism properties (AC-10, AC-11, AC-12, AC-14, AC-19, AC-22).
//!
//! The contract compares canonical state, not internals: `common::canonical_text`
//! renders every float as its `f32` bit pattern (so `0.0` and `-0.0` differ) and
//! every id-keyed collection in ascending id order, and `common::fnv1a64`
//! digests that text (spec "Canonical bytes and digest"). `simulation` has no
//! dev-dependencies, so postcard is deliberately not used here (ADR-0005).

mod common;

use glam::Vec2;
use simulation::World;
use simulation::config::Config;
use simulation::input::InputFrame;
use simulation::{snapshot, step};

const PLAYERS: [u8; 2] = [0, 1];
const SAMPLE_EVERY: u64 = 250;

fn staged_world() -> World {
    let mut world = common::world();
    common::stage_player(&mut world, 0, Vec2::new(100.0, 100.0), 1.0, false, (0, 0));
    common::stage_player(&mut world, 1, Vec2::new(400.0, 200.0), -1.0, false, (0, 0));
    world
}

/// AC-10: 10,000 identical ticks produce identical canonical bytes, sampled
/// every 250 ticks so a divergence is reported at the tick it appears.
#[test]
fn ten_thousand_ticks_identical_bytes() {
    let mut left = staged_world();
    let mut right = staged_world();

    for tick in 1..=10_000u64 {
        let frames = common::scripted_frames(tick, &PLAYERS, tick as u16);
        let out_left = step(&mut left, &frames);
        let out_right = step(&mut right, &frames);

        assert_eq!(out_left, out_right, "outputs diverged at tick {tick}");

        if tick % SAMPLE_EVERY == 0 {
            assert_eq!(
                common::canonical_text(&left),
                common::canonical_text(&right),
                "canonical bytes diverged at tick {tick}"
            );
        }
    }

    let digest_left = common::fnv1a64(common::canonical_text(&left).as_bytes());
    let digest_right = common::fnv1a64(common::canonical_text(&right).as_bytes());
    assert_eq!(digest_left, digest_right);
    assert_eq!(left.tick(), 10_000);
}

/// AC-11: the input slice order must not matter — `step` sorts by player id.
#[test]
fn permutation_invariance() {
    let mut canonical = staged_world();
    let mut reversed = staged_world();

    for tick in 1..=600u64 {
        let frames = common::scripted_frames(tick, &PLAYERS, tick as u16);
        let mut shuffled = frames.clone();
        shuffled.reverse();

        step(&mut canonical, &frames);
        step(&mut reversed, &shuffled);

        assert_eq!(
            common::canonical_text(&canonical),
            common::canonical_text(&reversed),
            "the caller's frame order changed the state at tick {tick}"
        );
    }
}

/// AC-12: duplicates are last-wins, so `[first, last]` equals `[last]`.
#[test]
fn duplicates_match_last_only() {
    let mut duplicated = staged_world();
    let mut single = staged_world();

    let first = InputFrame {
        move_right: true,
        ..common::frame(0, 1)
    };
    let last = InputFrame {
        move_left: true,
        jump: true,
        ..common::frame(0, 2)
    };

    step(&mut duplicated, &[first, last]);
    step(&mut single, &[last]);

    assert_eq!(
        common::canonical_text(&duplicated),
        common::canonical_text(&single),
        "a duplicate frame must leave exactly the last occurrence's effect"
    );
}

/// AC-14: `seq` is metadata — only `last_input_seq` may change.
#[test]
fn seq_only_variation_leaves_physics_identical() {
    let mut low = staged_world();
    let mut high = staged_world();

    for tick in 1..=600u64 {
        let flags = common::scripted_frames(tick, &PLAYERS, 0);
        let low_frames: Vec<InputFrame> = flags
            .iter()
            .map(|frame| InputFrame {
                seq: tick as u16,
                ..*frame
            })
            .collect();
        let high_frames: Vec<InputFrame> = flags
            .iter()
            .map(|frame| InputFrame {
                seq: (tick as u16).wrapping_add(40_000),
                ..*frame
            })
            .collect();

        step(&mut low, &low_frames);
        step(&mut high, &high_frames);

        assert_eq!(
            common::physics_text(&low),
            common::physics_text(&high),
            "seq must not affect position/velocity/room/bullets at tick {tick}"
        );
    }

    assert_ne!(
        snapshot(&low).players[0].last_input_seq,
        snapshot(&high).players[0].last_input_seq,
        "the seq did reach the bookkeeping, so the test compared real variation"
    );
}

/// AC-19: no float goes non-finite in 10,000 ticks (gravity, walls and gravity
/// are the only float producers).
#[test]
fn all_floats_finite_after_10k() {
    let mut world = staged_world();

    for tick in 1..=10_000u64 {
        // Occasionally teleport into an out-of-range room (R7-MA): the fallback
        // level must keep every float finite instead of panicking or producing
        // NaN coordinates.
        if tick == 5_000 {
            world.teleport_player(0, (99, 99), Vec2::new(100.0, 100.0));
        }
        let frames = common::scripted_frames(tick, &PLAYERS, tick as u16);
        step(&mut world, &frames);
    }

    let snapshot = snapshot(&world);
    for player in &snapshot.players {
        for (label, value) in [
            ("pos.x", player.pos.x),
            ("pos.y", player.pos.y),
            ("vel.x", player.vel.x),
            ("vel.y", player.vel.y),
            ("w", player.w),
            ("h", player.h),
            ("dir", player.dir),
        ] {
            assert!(
                value.is_finite(),
                "player {} {label} is not finite: {value}",
                player.id
            );
        }
        let expected_room = if player.id == 0 { (99, 99) } else { (0, 0) };
        assert_eq!(
            player.room, expected_room,
            "the staged room is preserved, not clamped"
        );
    }

    for bullet in &snapshot.bullets {
        assert!(
            bullet.pos.is_finite(),
            "bullet {} pos is not finite",
            bullet.id
        );
        assert!(
            bullet.vel.is_finite(),
            "bullet {} vel is not finite",
            bullet.id
        );
    }
}

/// AC-22: snapshot and output ordering are ascending by id, independent of the
/// spawn/insert order and of the caller's frame order.
#[test]
fn snapshot_and_output_order() {
    let mut world = World::new(Config::default());

    for id in [9, 3, 7] {
        world.spawn_player(id);
    }
    for (bullet_id, x) in [(40, 300.0), (4, 130.0)] {
        world.spawn_bullet(&simulation::output::BulletSpawn {
            bullet_id,
            x,
            y: 130.0,
            dir: 1.0,
            owner_id: 3,
            seq: 0,
        });
    }

    let snapshot = snapshot(&world);
    let player_ids: Vec<u8> = snapshot.players.iter().map(|p| p.id).collect();
    let bullet_ids: Vec<u16> = snapshot.bullets.iter().map(|b| b.id).collect();
    assert_eq!(player_ids, vec![3, 7, 9]);
    assert_eq!(bullet_ids, vec![4, 40]);

    let out = step(
        &mut world,
        &[
            common::frame(9, 3),
            common::frame(3, 1),
            common::frame(7, 2),
        ],
    );
    let acked: Vec<u8> = out.acked_inputs.iter().map(|ack| ack.player_id).collect();
    assert_eq!(acked, vec![3, 7, 9], "outputs are sorted after the step");
}
