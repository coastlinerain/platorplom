//! Packet log helper moved out of the server binary (Box 6.6).
//!
//! When `RUSTVANIA_PACKET_LOG` is set, every sent or received [`GamePacket`] is
//! printed as one JSONL line. The fields are unchanged from the legacy
//! `server/src/main.rs` helper so existing log consumers keep working.

use protocol::GamePacket;
use serde_json::json;

/// Print one JSONL log line when `RUSTVANIA_PACKET_LOG` is set.
///
/// The helper is intentionally infallible: logging must never stop the
/// authoritative tick loop. A missing or invalid environment variable simply
/// disables logging.
pub fn log_packet(dir: &str, packet: &GamePacket) {
    if std::env::var("RUSTVANIA_PACKET_LOG").is_err() {
        return;
    }

    let ts_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();

    let entry = json!({
        "ts_ms": ts_ms,
        "dir": dir,
        "type": packet_type_name(packet),
        "id": packet_id(packet),
        "seq": packet_seq(packet),
        "server_tick": packet_server_tick(packet),
        "server_time_ms": packet_server_time_ms(packet),
        "key_fields": packet_key_fields(packet),
    });
    println!("{entry}");
}

fn packet_type_name(p: &GamePacket) -> &'static str {
    match p {
        GamePacket::JoinRequest => "JoinRequest",
        GamePacket::JoinResponse { .. } => "JoinResponse",
        GamePacket::PlayerInput { .. } => "PlayerInput",
        GamePacket::PlayerPos { .. } => "PlayerPos",
        GamePacket::Leave { .. } => "Leave",
        GamePacket::PlayerDied { .. } => "PlayerDied",
        GamePacket::BulletSpawn { .. } => "BulletSpawn",
        GamePacket::RequestRoomChange { .. } => "RequestRoomChange",
        GamePacket::RoomChangeResponse { .. } => "RoomChangeResponse",
    }
}

fn packet_id(p: &GamePacket) -> Option<u8> {
    match p {
        GamePacket::JoinResponse { assigned_id } => Some(*assigned_id),
        GamePacket::PlayerInput { id, .. } => Some(*id),
        GamePacket::PlayerPos { id, .. } => Some(*id),
        GamePacket::Leave { id } => Some(*id),
        GamePacket::PlayerDied { id } => Some(*id),
        GamePacket::BulletSpawn { owner_id, .. } => Some(*owner_id),
        GamePacket::RequestRoomChange { id, .. } => Some(*id),
        _ => None,
    }
}

fn packet_seq(p: &GamePacket) -> Option<u16> {
    match p {
        GamePacket::PlayerInput { seq, .. } => Some(*seq),
        GamePacket::PlayerPos { last_seq, .. } => Some(*last_seq),
        GamePacket::BulletSpawn { seq, .. } => Some(*seq),
        _ => None,
    }
}

fn packet_server_tick(p: &GamePacket) -> Option<u64> {
    match p {
        GamePacket::PlayerPos { server_tick, .. } => Some(*server_tick),
        _ => None,
    }
}

fn packet_server_time_ms(p: &GamePacket) -> Option<u64> {
    match p {
        GamePacket::PlayerPos { server_time_ms, .. } => Some(*server_time_ms),
        _ => None,
    }
}

fn packet_key_fields(p: &GamePacket) -> serde_json::Value {
    match p {
        GamePacket::JoinRequest => json!({}),
        GamePacket::JoinResponse { assigned_id } => json!({ "assigned_id": assigned_id }),
        GamePacket::PlayerInput {
            id,
            move_left,
            move_right,
            jump,
            shoot,
            seq,
        } => json!({
            "id": id,
            "move_left": move_left,
            "move_right": move_right,
            "jump": jump,
            "shoot": shoot,
            "seq": seq,
        }),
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
        } => json!({
            "id": id,
            "pos": [x, y],
            "dir": dir,
            "level": [level_x, level_y],
            "last_seq": last_seq,
            "server_tick": server_tick,
            "server_time_ms": server_time_ms,
        }),
        GamePacket::Leave { id } => json!({ "id": id }),
        GamePacket::PlayerDied { id } => json!({ "id": id }),
        GamePacket::BulletSpawn {
            bullet_id,
            x,
            y,
            dir,
            owner_id,
            seq,
        } => json!({
            "bullet_id": bullet_id,
            "pos": [x, y],
            "dir": dir,
            "owner_id": owner_id,
            "seq": seq,
        }),
        GamePacket::RequestRoomChange { id, direction } => {
            json!({ "id": id, "direction": direction })
        }
        GamePacket::RoomChangeResponse {
            accepted,
            level_x,
            level_y,
            x,
            y,
        } => json!({
            "accepted": accepted,
            "level": [level_x, level_y],
            "pos": [x, y],
        }),
    }
}
