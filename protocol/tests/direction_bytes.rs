//! Task 0 (Phase 0) — the wire format must not change when `Direction` moves
//! from `game::room_graph` to `protocol` (AC-5, D8).
//!
//! The expected literals below are **recorded**, not hand-derived. They were
//! dumped from the pre-move implementation (`game::room_graph::Direction`)
//! with postcard 1.2.0 using `dump_recorded_bytes`; the bytes are identical
//! under postcard 1.1.3. The helper reproduces the same output after the move:
//!
//! ```text
//! cargo test -p protocol --test direction_bytes -- --ignored --nocapture
//! ```
//!
//! `postcard` encodes a fieldless enum as the varint of its variant index, so
//! these bytes pin the N/S/E/W order (0/1/2/3) as well as the encoding.

use protocol::{Direction, GamePacket};

/// Postcard bytes for one `Direction` value.
fn direction_bytes(direction: Direction) -> Vec<u8> {
    postcard::to_allocvec(&direction).expect("a fieldless enum always serializes")
}

/// Postcard bytes for one `GamePacket` value.
fn packet_bytes(packet: &GamePacket) -> Vec<u8> {
    postcard::to_allocvec(packet).expect("the fixture packet always serializes")
}

/// AC-5 — each of the four variants encodes to its recorded literal, in the
/// recorded N/S/E/W order, and decodes back to the same variant.
#[test]
fn direction_variants_bytes() {
    let recorded: [(Direction, &[u8]); 4] = [
        (Direction::North, &[0x00]),
        (Direction::South, &[0x01]),
        (Direction::East, &[0x02]),
        (Direction::West, &[0x03]),
    ];

    for (direction, expected) in recorded {
        let bytes = direction_bytes(direction);
        assert_eq!(
            bytes, expected,
            "{direction:?} must encode to its recorded bytes"
        );

        let decoded: Direction =
            postcard::from_bytes(expected).expect("recorded bytes must decode");
        assert_eq!(
            decoded, direction,
            "recorded bytes must decode back to {direction:?}"
        );
    }
}

/// AC-5 — `RequestRoomChange { id: 7, direction: East }` keeps the pre-move
/// bytes `07 07 02` (packet variant 7, id 7, direction variant 2).
#[test]
fn request_room_change_bytes() {
    let packet = GamePacket::RequestRoomChange {
        id: 7,
        direction: Direction::East,
    };

    let bytes = packet_bytes(&packet);
    assert_eq!(
        bytes,
        vec![0x07, 0x07, 0x02],
        "RequestRoomChange {{ id: 7, East }} must keep the pre-move bytes"
    );

    let decoded: GamePacket = postcard::from_bytes(&bytes).expect("packet bytes must decode");
    assert_eq!(decoded, packet);
}

/// AC-5 — variant indices are exactly North=0, South=1, East=2, West=3.
/// Reordering the enum (a plausible accident when moving it) turns this red.
#[test]
fn variant_indices_are_north_south_east_west() {
    let variants = [
        Direction::North,
        Direction::South,
        Direction::East,
        Direction::West,
    ];

    for (index, direction) in variants.iter().enumerate() {
        assert_eq!(
            direction_bytes(*direction),
            vec![index as u8],
            "{direction:?} must have variant index {index}"
        );
    }
}

/// Recording helper. Not a test: it prints postcard hex so the fixture
/// literals above can be copied from output instead of derived by hand.
#[test]
#[ignore = "recording helper: prints postcard hex and asserts nothing"]
fn dump_recorded_bytes() {
    fn hex(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    for (name, direction) in [
        ("North", Direction::North),
        ("South", Direction::South),
        ("East", Direction::East),
        ("West", Direction::West),
    ] {
        println!("{name}: [{}]", hex(&direction_bytes(direction)));
    }

    let packet = GamePacket::RequestRoomChange {
        id: 7,
        direction: Direction::East,
    };
    println!(
        "RequestRoomChange {{ id: 7, East }}: [{}]",
        hex(&packet_bytes(&packet))
    );
}
