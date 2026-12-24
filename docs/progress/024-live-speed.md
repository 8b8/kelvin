# Lane 024-live-speed: an attached agent's edit is instant

Branch `024-live-speed` from `024-tokens` (`0c1ce19240`), box kelvin-c-6, `--profile perf`. Round 1: `1452d73337`. Round 2: `1b505f37e2` (saved check), `3ead0a83eb` (pour triangulations), `ee29240f12` (`cargo xtask refill-diff`).

**Target not met.** A checked move on `pic_programmer` now takes 124 to 230 ms, not under 100 ms. On `vme-wren` and `jetson-agx-thor-baseboard` it takes 2.4 to 3.0 s, not under 1 s. The live check (a full design-rules run) is most of what is left on the large boards.

## What changed

Round 1:

1. **Each wire line is one write, with `TCP_NODELAY`** (`attach/wire.rs`, `session/remote.rs`). Nagle and the delayed ACK held each request and each reply for about 40 ms.
2. **The saved and the live check of one `observe` run at the same time** (`attach/observe.rs`).
3. **The refill reach no longer builds the board's connectivity** (`pcb_zone_damage.rs`, `clearance_reach`).
4. **Bench host bug**: `--mode auto` and `trusted` ran as Review.

Round 2:

5. **The saved-files check answers again from its last read while every file it read is unchanged** (`ax/saved.rs`, `pcb/drc/incremental/outside.rs`). The kept report has a key over everything the check reads (list below). Each call hashes those files again; any changed byte, a new or a removed file, or a changed variable gives a fresh read. A stale answer needs a blake3 collision.
6. **The agent's refilled board finds its pour triangulations in the fill memo** (`core/draft.rs`, `connectivity/algo/triangulations.rs`). The draft's clone was filled with the memo, but the live board's triangulation cache had no link to it, so each merge, park and commit triangulated the board-sized pour again. On `pic_programmer` this halved the move: about 185 to 95 ms checked, in Auto-apply, measured on a quiet box with the `pic5.json` steps.

### The saved check: what it reads, and what the key holds

| input class | in the key as | test row |
| --- | --- | --- |
| the check's arguments | their JSON | (same call) |
| open project and board path, the expected board | the paths | (same call) |
| a default project when none is saved | one byte | (same call) |
| the board file | content hash (also at the same size and time) | "the board, at the same size and time" |
| every schematic sheet that the project opens | content hash | "a sheet of the schematic" |
| `.kicad_pro`, `.pro`, `.kicad_prl`, `.kicad_dru`, `.kicad_pcb`, `.kicad_sch` beside project and board | content hash, or "absent" | "the project file", "local settings that appear", "a custom rules file that appears" |
| `fp-lib-table`, `sym-lib-table`, `kicad_common.json` in the project and in the user settings folder | content hash, or "absent" | "the library table" |
| every `.kicad_mod` that a footprint of the board links to through the table, or the row's absence or disabled state | content hash | "a footprint of a linked library" |
| the drawing sheet (file or embedded) | content hash | "the drawing sheet" |
| the environment | every variable, sorted | (in the key, no row) |
| the library line of the reply | its text | (same call) |

No kept report if the read had load errors, a sheet that is not `.kicad_sch` (a legacy schematic opens through other files), or files that changed during the read. One test covers the eight classes: `ax::tests::saved::the_saved_check_answers_again_only_while_every_file_it_reads_says_what_it_said`. Broken twice to watch it fail: without the file hash the board row fails, and without the outside digest the footprint row fails. The saved part of the old `coverage.rs` test moved there; the test count did not change.

## Times

`cargo xtask bench-attach`, wall ms. **The box was loaded**: CPU steal during these runs was about 2.5 times the user time, and the 024-tokens build ran about 1.4 times slower than in round 1 (default suite, checked move: 676 now, 488 then). Only the two columns of one table were measured at the same time, alternating; each cell is the minimum, with the maximum in brackets. Saved boards are byte-identical between the two builds in every run.

`pic_programmer`, default suite, Review, 3 runs each:

| step | 024-tokens | this branch |
| --- | ---: | ---: |
| part summary (U1) | 88 (92) | 5 (6) |
| move | 753 (840) | 253 (567) |
| script that changes nothing | 47 (52) | 2 (11) |
| move, `verify: "none"` | 416 (488) | 138 (419) |
| move with its check | 676 (1017) | 124 (550) |
| four moves | 716 (835) | 201 (675) |
| route one net | 1200 (1447) | 425 (1686) |
| verify | 100 (109) | 25 (87) |
| picture, warm | 388 (441) | 285 (407) |
| save | 708 (769) | 355 (413) |

`pic_programmer`, 5 moves with `verify: "none"` then 8 checked moves of C1 and C2, each to a new place (`bench-tmp/pic-new.json`, nothing for the memo to find), 3 runs each, range of the per-step minimums:

| | 024-tokens Review | 024-tokens Auto | this branch Review | this branch Auto |
| --- | ---: | ---: | ---: | ---: |
| move, `verify: "none"` | 296 to 352 | 347 to 472 | 211 to 267 | 126 to 159 |
| move with its check | 448 to 600 | 440 to 628 | 233 to 392 | 176 to 228 |

Large boards, Review, 3 moves with `verify: "none"` then 5 checked moves, each to a new place (`bench-tmp/big-new.json`), 2 runs each (jetson `verify: "none"`: 3 more runs):

| board | step | 024-tokens | this branch |
| --- | --- | ---: | ---: |
| vme-wren | move, `verify: "none"` | 400 to 664 | 219 to 328 |
| vme-wren | first checked move | 4614 | 3869 |
| vme-wren | later checked moves | 4571 to 4832 | 2399 to 2697 |
| jetson-agx-thor-baseboard | move, `verify: "none"` | 604 to 1018 | 503 to 790 |
| jetson-agx-thor-baseboard | first checked move | 3736 | 4892 |
| jetson-agx-thor-baseboard | later checked moves | 3701 to 4044 | 2359 to 2988 |

The first checked move reads the saved files and hashes them for the key; on jetson it costs more than before (85 MB board, the hash on top of the read). Each later move hashes the files again (tens of ms) and reuses the report.

## Same results

- **Replies and saved files**: the previous head against this branch on all 15 demo boards (three moves, a track delete, a check, a save, an open): saved boards byte-identical on all 15, replies equal except pid, run path, per-run handle ids, and `job:` lines (each of these also differs between two runs of one build).
- **Refill against an empty memo**: `cargo xtask refill-diff` (`xtask/src/refill_diff.rs`). On every corpus board with a pour (159), it runs random steps (move a part, move a track or via, add a via at a track end, add a track, delete a track, a via or a part, undo, redo) through the agent's draft path in one engine. It runs the same step in a twin engine whose fill memo is released before each step, and compares the two boards item by item, plus undo and redo against the stored texts. Whole corpus: **159 boards, 1128 steps, 0 differences, 0 boards skipped**. Broken once to watch it fail: without `clearance_holes` in the zone-layer memo key (`copper.rs`), it fails on `pic_programmer` at step 1 and on `interf_u` at step 3.
- **Against a whole refill**: the same xtask also refills every pour of the board from scratch and counts the steps where a pour differs: 18 of 1128, all on four QA boards built for this case (`zone_refill_convergence_limit`, `notched_zones`, `issue22809`, `zone_refill_cascading_islands`). `024-tokens` gives the same 18. This is KiCad's behaviour: its after-edit refill (`board_commit.cpp` `propagateDamage`) refills only damaged pours, and its iterative refill (`Refill::run`, `MAX_REFILL_ITERATIONS`) depends on the fills it starts from. New teardrops get their outline as fill, as in `teardrop.cpp`; the comparison leaves them out.
- Engine tests (`ax::tests::saved`, `ax::tests::coverage`, `outside`, `zone_fill`, `zone_damage`, `triangulation`): 93 passed, 6 ignored. `kelvin-app` `shell::attach` and `zone_fill`: 15 passed. `comments`, `dead-pub`, `file-size`, `dup-fn`, `swallow`, `test-bar`: 0 problems. `network-check`: 0 attempts.

## Decisions

1. **The refill reuses whole shapes, not pieces of them.** On paper: a splice of a local change into an old fill is not byte-identical. Clipper's output order, start vertices, the fracture into one outline, and the order in which the fill is published all depend on the whole input. Knockouts, thermal spokes, island removal, hatch and the min-width pass reach across the zone. What is safe is what the fill already does: the content-addressed memo (each zone-layer job keyed by all its inputs) and the triangulations keyed by the fill, with the whole-zone booleans run again when an input changes.
2. **The gate is the twin with an empty memo, not a whole refill.** The brief asks for byte-identical to "a full refill"; on the four QA boards above KiCad itself does not give that after an edit. Making Kelvin refill every pour after each edit would differ from KiCad and cost the time this lane is about. A deviation would need the orchestrator, so none is made.
3. **The saved check keeps one report, not one per file set.** An agent works on one project at a time; the slot is replaced on a fresh read.

## Not done, and why

- **Incremental live check for the agent.** The agent's live check runs the full design-rules check with parity and `report_all_track_errors`. The Checks panel's incremental path (`check_after_edit`) has no parity mode. Making it give the agent's reply needs that mode, and the proof of the skill `verify-incremental-drc` (TLA+ models, scenario tests, corpus differential). It is about 2.1 to 2.4 s of each checked move on the large boards and the only way to their 1 s target. Not started: too large for this round.
- **Connectivity carried into the refill.** The refill clone builds connectivity again; on `pic_programmer` the fill is now 16 to 34 ms, so this is a few ms of the 100 ms target.
- **Under 100 ms on `pic_programmer`.** What is left of a checked move: the live check (about 50 ms), the refill (16 to 34 ms), the script start (4 to 20 ms), the app's redraw after the edit (about 30 ms), park and commit.
- **First checked move on jetson.** The key hashes an 85 MB board on top of the read. A stamp of size and time first would save the hash only where the stamp itself is trusted, and the test row "at the same size and time" shows that it is not.
- Round 1's list still stands for: commit without parking in Auto-apply, agents without the app, picture under 50 ms, dropped frames.

## Scratch

`bench-tmp/` in the worktree holds the step files of these runs; it is not committed.
