# Lane 024-live-speed: an attached agent's edit is instant

Branch `024-live-speed` from `024-tokens` (`0c1ce19240`), box kelvin-c-6, `--profile perf`. Code commit `1452d73337` plus the observe change.

**Target not met.** A checked move on `pic_programmer` went from 488 to 285 ms in Review (221 ms in Auto-apply), not to under 100 ms. The largest boards take 3.5 to 4.6 s, not under 1 s.

## What changed

1. **Each wire line is one write, with `TCP_NODELAY`** (`attach/wire.rs`, `session/remote.rs`). `writeln!` on a socket wrote a line in pieces, and Nagle with the delayed ACK held each request and each reply for about 40 ms.
2. **The saved and the live check of one `observe` run at the same time** (`attach/observe.rs`). Same findings, same order.
3. **The refill reach no longer builds the board's connectivity** (`pcb_zone_damage.rs`, `clearance_reach`). It only reads the largest rule values. 40 ms to 3 ms on `pic_programmer`; agents without the app and hand edits share this.
4. **Bench host bug**: `--mode auto` and `trusted` ran as Review, because opening the project reset the mode. Earlier "auto" numbers in `021-attach-live.md` are Review numbers.

## Times

`cargo xtask bench-attach`, wall ms, minimum of 5 (small board) or 3 (large boards). Before = `024-tokens`.

`pic_programmer` (63 parts, 370 tracks, 643 KB board):

| step | before (Review) | after (Review) | after (Auto) |
| --- | ---: | ---: | ---: |
| summary | 6 | 1 | 2 |
| part summary (U1) | 85 | 5 | 5 |
| script that changes nothing | 47 | 2 | 2 |
| move, `verify: "none"` | 308 | 172 | 138 |
| move with its check | 488 | 285 | 221 |
| four moves | 444 | 271 | 206 |
| route one net | 628 | 519 | 381 |
| text look | 48 | 2 | 3 |
| picture, warm | 315 | 264 | 259 |
| save | 630 | 359 | 354 |

Large boards (Review):

| board | step | before | after |
| --- | --- | ---: | ---: |
| vme-wren (70 MB) | move, `verify: "none"` | 548 | 374 |
| vme-wren | move with its check | 5489 | 4033 |
| jetson-agx-thor-baseboard (85 MB) | move, `verify: "none"` | 1080 | 839 |
| jetson-agx-thor-baseboard | move with its check | 4236 | 3553 |

Peak memory: vme-wren about 150 MiB (5 %) higher with two checks at once, jetson unchanged.

## Same results

16 demo folders, the same calls (three moves, a track delete, a check, a save) on `024-tokens` and on this branch: saved boards byte-identical on 15 (`sonde xilinx` does not open in the bench host on either). Replies identical except random handle ids, and `job:` lines that a call gets only when it runs long.

Tests on the box: `kelvin-cli session::remote`, `kelvin-app shell::attach` (65), engine `zone_damage` (12) pass. `comments`, `dead-pub`, `file-size`, `dup-fn`, `swallow`, `test-bar`, `network-check` pass. No new test: each change is speed only and the existing tests cover the replies.

## Where the rest of the time is (profile, `pic_programmer`)

- Zone refill of the one board-sized GND pour: 75 to 200 ms, the largest part. Only damaged zones are refilled already; going lower needs a fill that reuses its own earlier polygons.
- Merging the fill: 20 to 60 ms. Parking the draft and committing it again: 30 to 60 ms. Both swap the pour, and each swap triangulates it again for connectivity.
- Script start 4 to 20 ms, the app's redraw after the edit about 30 ms (it delays the next call).

## Not done

- **Kept baseline of the saved files.** It needs the set of library files a check reads; `021-attach-live.md` decision 2 still stands. On large boards it decides the wall time now, because the two checks run side by side.
- **Incremental live check** (`check_after_edit`): saves nothing while the saved check runs beside it for the same time.
- **Commit without parking in Auto-apply**: touches the run card and undo grouping.
- **Agents without the app** still run their two checks one after the other (`do_tool.rs`); they get change 3 only.
- **Picture under 50 ms**: a warm `render` is about 260 ms; not profiled.
- **Dropped frames**: the benchmark host has no window, so nothing here measures them. The refill and the commit still run on the window's thread in this host.
