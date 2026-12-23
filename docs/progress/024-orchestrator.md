# 0.2.4: orchestrator's state

The owner's order (23 December 2026): clean the code without losing a function, then raise token efficiency and speed. The release of 0.2.4 needs the owner's own word.

Branch `024-main` collects everything. Nothing is on `main` until the full gate passed on it.

## Cleanup lanes (Opus 5.6, effort low)

| Lane | State | Lines |
| --- | --- | --- |
| core-rest, agent, core-pcb, shell, rest | merged | -1,438, -607, -1,027, -742, -1,024 |
| pcb, import, app | running | |

After the last lane: one of `sch_embedded::read_embedded_file` and `pcb_embedded::read_file` goes, the pairs in the lanes' `cross.md`, the warnings of `cargo check --all-targets`.

Removed on purpose, back from git when needed: the uncalled pad-array numbering (`Create Array`).

## Speed

`023-speed` is merged: fat LTO, DRC, zone fill, board save, schematic SVG. 962 outputs were the same before and after. Open: autoroute of the stripped `interf_u` (466 s) and `video` (over 10 min), the check after an edit (1.2 to 1.45 s), the X-ray update (1.2 s), the build time of fat LTO on Windows and macOS.

## Tokens

Branch `024-tokens`. Three tasks, three runs each:

| Build | Passed | Tokens | Turns | Errors | Cost |
| --- | --- | --- | --- | --- | --- |
| 0.2.3 | 9 of 9 | 2,412,662 | 112 | 18 | $1.61 |
| t4 | 9 of 9 | 933,642 | 57 | 8 | $0.88 |

KiCad with its own tools passed 4 of 6. Four sets of five tasks that nobody tuned against (hold-a to hold-d) wait for the holdout runs.

## Waits for the owner

- The MCP registry entry of 0.2.3: `mcp-publisher login github`, then `mcp-publisher publish server.json` in the release folder.
- The documents to archive: the proposal of the rest lane (`plans/2026-12-09-release`, 20 MB of mockups, and older audits and lane notes).
