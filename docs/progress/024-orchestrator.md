# 0.2.4: orchestrator's state

The owner's order (23 December 2026): clean the code without losing a function, then raise token efficiency and speed. The release of 0.2.4 needs the owner's own word.

Branch `024-main` collects everything. It goes to `main` each time the full gate passed on it.

## Cleanup lanes (Opus 5.6, effort low)

All eight area lanes are merged: core-rest, agent, core-pcb, shell, rest, pcb, import, app. The code is 13,199 lines shorter than 0.2.3. Lane `024-c-cross` does what crosses areas, `024-bugs` the faults the lanes found.

Proof at `2861e59e71`, against 0.2.3 (`359465b49c`):

- Linux: 4,670 tests in 48 programs, all passed. macOS: the check of all targets passed.
- Windows: the full round passed except three tests, which passed alone three times in a row; they fail under load (`contract_stop_ai_off...`, `migrating_a_legacy_library...`, `a_kill_in_the_middle...`).
- 5,362 exports of the KiCad corpus with the 0.2.3 program and with this one (DRC, ERC, Gerber, drill, position, IPC-2581, IPC-D-356, GenCAD, SVG, PDF, DXF, iBOM, netlists, BOM): no difference in content. Three DRC reports of files without ids list their rows in a random order in both programs. The scripts are in `~/kelvin-build/024/bytes/`.

Removed on purpose, back from git when needed: the uncalled pad-array numbering (`Create Array`).

## Speed

Merged into `024-main`:

| Lane | Result |
| --- | --- |
| `023-speed` | fat LTO, DRC, zone fill, board save, schematic SVG; 962 outputs the same before and after |
| `024-speed-checks` | the check after a move on the jetson board 1.50 to 0.90 s |
| `024-speed-app` | a drag step 836 to 6.7 ms; launch 2,370 to 1,821 ms |
| `024-speed-route` (first part) | pic_programmer 18.4 to 15.0 s, StickHub 168 to 150 s, multichannel 144 to 127 s; same routes |

Running: `024-speed-route` on Opus 5.5 high, which changes the route search itself (goal: 3 times faster on multichannel and StickHub, 2 times on pic_programmer; interf_u, coldfire, CM5, video and tiny_tapeout are held out).

Open: `Router::move_to` on jetson, p95 101 ms; the X-ray's peak memory grew (3,232 to 3,449 MB on vme-wren); the build time of fat LTO on Windows and macOS.

## Tokens

Branch `024-tokens`, with `024-ax-diff`, `024-ax-copper` and `024-ax-access` merged. Practice is three tasks, three runs each. A set of five unseen tasks is opened only when practice stops improving; after that it counts as seen.

| Build | Practice (9 runs) | Unseen set | 0.2.3 on that set |
| --- | --- | --- | --- |
| 0.2.3 | 9 of 9, 2,412,662 | | |
| t8 | | hold-a: 5 of 5, 1,528,940 | 5 of 5, 1,864,463 |
| t23 | 9 of 9, 318,684 | hold-c: 1.45 M a run | 1,710,107 |
| t24 | 9 of 9, 435,934 | hold-c, second look: 10 of 10, 804 k a run | |

`hold-d` is still unseen. The harness is `~/kelvin-build/024/tok/`.

## Waits for the owner

- The MCP registry entry of 0.2.3: `mcp-publisher login github`, then `mcp-publisher publish server.json` in the release folder.
- The documents to archive: the proposal of the rest lane (`plans/2026-12-09-release`, 20 MB of mockups, and older audits and lane notes).
