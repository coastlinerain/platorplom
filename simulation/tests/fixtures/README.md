# Characterization fixtures (`simulation/tests/fixtures`)

These files are the **fixed legacy oracle** for the `simulation::World` /
`step` refactor (spec `docs/specs/370-architecture-refactor.md`, AC-30).

They are recorded **once** from the pre-refactor `ServerWorld` (Box 3.1) and are
**never re-recorded**. Box 4.1 deletes the recorder instead of running it again:
once `ServerWorld` delegates to `World`/`step`, a re-record would only transcribe
the new implementation, and the documented room-transition difference makes a
byte-identical re-record impossible by construction. The provenance of each file
is the `recorded_from <git-sha>` header — metadata only, never compared by a gate.

`simulation/tests/parity.rs` replays each fixture against
`World::new(Config::default())` staged through `apply_snapshot`, and compares the
produced state lines with the recorded ones.

## Files

One file per scenario, named `<scenario>.txt`, with the eleven scenarios:
the spec's ten "Characterization fixtures" plus `death_resets_room` (room
change + death ordering, recorded as a valuable extra case before the legacy
recorder is deleted in Box 4.1).

| File | Scenario |
|------|----------|
| `move_right_flat.txt` | move right on flat ground for 60 ticks |
| `move_left_into_wall.txt` | move left into a wall; no penetration |
| `jump_arc.txt` | jump while grounded; gravity arc |
| `shoot_miss.txt` | shoot and miss; spawn at the origin, persists |
| `shoot_hit_and_respawn.txt` | shoot and hit; spawn at the impact X, hit, respawn |
| `two_shooters_one_victim.txt` | two shooters, one victim; lowest shooter id credited |
| `room_change_accepted.txt` | accepted; canonical entry, cooldown armed |
| `room_change_rejected.txt` | rejected; unchanged state, cooldown armed |
| `room_cooldown_suppresses_second_request.txt` | request inside the cooldown; no event |
| `disconnect_leaves_no_dangling_state.txt` | disconnect removes player; no dangling `shoot_cooldown`/`bullets` |
| `death_resets_room.txt` | room change + death in one tick; respawn to `(0,0)` |

## Format (version 1)

Plain UTF-8, one record per line, `#` lines are comments. All floats are
formatted with `{:.6}` on both sides, so the comparison is a text comparison.

```text
scenario <name>
recorded_from <git-sha>
# transition_tick <tick>: spec phase-4 ordering      (zero or more lines)
stage <id> <x> <y> <vx> <vy> <w> <h> <dir> <grounded> <rx>,<ry> <last_seq> <shoot_cd> <room_cd>
next_bullet_id <id>
input <tick> <player_id> <seq> <left> <right> <jump> <shoot> <room|none>
state <tick> <player tokens> |<spawns> |<hits> |<rooms>
```

* `stage` — one per initially spawned player, before the first `input` line. It
  is the pre-tick state: `apply_snapshot` on the replay side uses it verbatim
  (there is no `players_mut` in `World`). `grounded` is `1`/`0`.
* `next_bullet_id` — the allocator position before tick 1.
* `input` — one line **per player per tick**, in ascending player id. This is
  the frame the server adapter would build: held `left`/`right`, this tick's
  `jump`/`shoot` edges, and the one-shot `room` request (`none` when absent).
  `tick` is 1-based and equals `SimulationOutput.tick` after the step.
* `state` — one line per tick, four `|`-separated sections:
  * the state section: `state <tick>` followed by one player token each:
    `p<id> <x> <y> <vx> <vy> <dir> <grounded> <rx>,<ry> <last_seq> <shoot_cd> <room_cd>`
    (11 whitespace tokens per player: the label plus 10 values);
  * `spawns`: `bullet_id:x,y:dir:owner:seq`, ascending `bullet_id`;
  * `hits`: `shooter>victim`, ascending `victim_id`;
  * `rooms`: `p<id>:<accepted>:<rx>,<ry>:<x>,<y>`, ascending `player_id`.
  Empty sections are empty (the separator stays: `| | |`).

Bullets are not part of the state line: the legacy shard kept them per player
(`Player.bullets`) and `World` keeps them globally, so only the `spawns` events
are comparable. Bullet motion is pinned by `simulation/tests/step.rs`
(`bullet_advances_deactivates_and_drops`).

## Documented deviations from a byte-for-byte dump (AC-30)

1. **Formatted dump, not `WorldSnapshot` postcard bytes.** The legacy
   `ServerWorld` has no snapshot and no `postcard`; this format is the
   `{:.6}`-stable projection of the same state. `simulation/tests/parity.rs`
   adds per-tick FNV-1a digests over the produced lines, and *those* are the
   byte-level lock (plan Box 3.8, Open Questions #5).
2. **Room-tick alignment.** The legacy server applied `apply_room_change`
   between ticks (before the next movement); `step` resolves it in phase 4,
   after movement. On the tick named by `# transition_tick N`, the legacy dump
   therefore shows the door entry plus one tick of movement and one less
   cooldown tick, while the replayed state ends the tick exactly at the
   canonical entry with the cooldown freshly armed. `parity.rs` excuses only
   that one-tick displacement (≤ `move_speed * TICK_DT` ≈ 6.67 px) and asserts
   the canonical entry explicitly.

   Because every door entry sits about 1 px above a floor tile boundary, the
   teleport leaves the two implementations one gravity tick out of phase: for
   the next few ticks `y`/`vel.y` may differ by up to `gravity * TICK_DT`
   (0.333 px) until both settle on the floor. `x`, direction, `grounded`, room
   and the cooldowns never drift. A scenario may name more than one transition
   tick (for example the second accepted door in the cooldown scenario).
3. **Cooldown encoding.** The legacy tick armed a cooldown and decremented it in
   the same pass (`5` became `4`; a pre-tick room arm of `6` became `5`), while
   `step` arms in phase 5/4 and decrements in phase 1 of the next tick. The
   firing cadence is identical (fire at `N`, again at `N+5`; one room response
   per 6 ticks), so the recorded cooldown columns are exactly one lower while a
   cooldown is running. `parity.rs` accepts `recorded == produced` or
   `recorded + 1 == produced` and nothing else; `step::shoot_cooldown_is_five_ticks`
   and `step::room_change_accepted_rejected_silent_in_cooldown` pin the real
   values.
4. **A rejected room response position.** The legacy `apply_room_change` ran
   before `update`, so a rejection's `RoomChangeInfo.pos` is the pre-tick
   position; `step` phase 4 reports the post-movement one. Player id,
   acceptance and room still match exactly, and an *accepted* response is the
   exact canonical entry. Only the rejection `x`/`y` carries the same
   one-`move_speed * TICK_DT` bound as deviation 2.

## Recording

```console
cargo test -p metroidvania-server --test record_parity_fixtures -- --ignored
git status
```

The recorder writes exactly ten files plus this README's neighbours — no other
file changes. It asserts the target directory is absolute and inside the
workspace before the first write, so a working-directory bug fails the recorder
instead of scattering files.
