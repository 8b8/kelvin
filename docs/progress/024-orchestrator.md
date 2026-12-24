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

`023-speed` is merged: fat LTO, DRC, zone fill, board save, schematic SVG. 962 outputs were the same before and after. Open: autoroute of the stripped `interf_u` (466 s) and `video` (over 10 min), the check after an edit (1.2 to 1.45 s), the X-ray update (1.2 s), the build time of fat LTO on Windows and macOS.

## Tokens

Branch `024-tokens`. Three tasks, three runs each:

| Build | Passed | Tokens | Turns | Errors | Cost |
| --- | --- | --- | --- | --- | --- |
| 0.2.3 | 9 of 9 | 2,412,662 | 112 | 18 | $1.61 |
| t4 | 9 of 9 | 933,642 | 57 | 8 | $0.88 |
| t7 | 9 of 9 | 607,805 | 44 | | |

First unseen set (hold-a, five tasks, one run): 0.2.3 5 of 5, 1,864,463 tokens; t8 5 of 5, 1,528,940.

KiCad with its own tools passed 4 of 6. Three more unseen sets (hold-b to hold-d) wait.

## Waits for the owner

- The MCP registry entry of 0.2.3: `mcp-publisher login github`, then `mcp-publisher publish server.json` in the release folder.
- The documents to archive: the proposal of the rest lane (`plans/2026-12-09-release`, 20 MB of mockups, and older audits and lane notes).
