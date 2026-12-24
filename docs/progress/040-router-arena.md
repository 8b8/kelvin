# 040 router arena: the judge

Branch `040-router-arena`, box kelvin-c-4. Brief: `~/kelvin-build/briefs/040-router-arena.md`. Code: `xtask/src/router_bench/arena.rs` and `arena/`.

## How a run is judged

1. KiCad opens a copy of the original, fills its zones, saves and checks it. That is the "original" side.
2. The tracks, vias, teardrops and tuning patterns are cut out of KiCad's file as text; KiCad fills and checks again. That is the input. It is kept in `~/arena/prepared/<hash of board, project, rules, variant, KiCad version>`.
3. The router gets a copy of the input and writes a board. Wall time, CPU time and peak memory are those of its whole process, from start to exit.
4. Only the tracks and vias of the router's board are put on the judge's own copy of the input. A router cannot change pads, nets, zones, rules or severities.
5. KiCad fills and checks that board. Errors are compared by kind, severity and the ids of the items, not by count.
6. A board without a result scores 0, it does not drop out.

Severities: a copper fault that the project ignores is raised to KiCad's default. KiCad stops at 499 open connections and 199 errors of one kind: opens over the limit are counted again in parts of the board with fewer nets; a capped error kind is named in the notes.

`router-arena check-judge` runs the counterexamples below through KiCad.

## Review of the old bench (astra-plan-review.md, findings 1 to 7 and 20)

| Finding | Answer |
| --- | --- |
| 1 equal counts hide a new error | Taken. Errors match by identity. Counterexample in `check-judge`: 1 clearance error before, 1 after on other items, reported as 1 new |
| 2 completion 1.0 for 0 to 1 opens; `{}` is a clean report; cap of 499 | Taken. All three in `check-judge`: completion 0; `{}`, a report without its list of opens and a report about another file are refused; 600 opens are counted as 600 by KiCad in parts and by Kelvin's connectivity. Regrouped pads (`{A,B},{C}` to `{A},{B,C}`) count as a broken join |
| 3 lost `.kicad_dru`, cache by name, zones removed with rule areas | Taken. Rules travel with the board, the cache key is the content, no zone is ever removed except teardrops. Counterexample with a custom rule in `check-judge`. Freerouting gets the DSN, the `.kicad_dru`, the `.kicad_pro` and the `.kicad_pcb`, its documented way to read what a DSN lacks; class widths, clearances and vias below the board's minimums are raised to them |
| 4 cap of four threads behind the 16-core claim | Holds: `auto_job.rs` caps a route run at 4 threads. The arena pins a run to its cores and reports wall and CPU seconds; `--repeat-cores 1,4,16` compares the copper. No 16-core claim can be made before core lifts the cap |
| 5 time stops before refill and save | Taken. Time is the router's whole process, input file to saved board. Vias and length come from the judged file |
| 6 looks reward leaving nets out | Taken. `looks.rs`, `return_path.rs`, `pairs.rs`, `liberties.rs` replace the old scorer in the arena. Corners, jogs, planes and detours compare only nets that both closed, original beside result. Straight pieces are merged first (ten pieces score like one, in `check-judge`). Wanted pairs come from the original's copper (half of it side by side), so a dropped leg counts as an open pair with 0 coupling; skew is the longest pin-to-pin path with via depth and die length. The planes are frozen from the input; a track on a plane layer without another plane beside it counts as without a plane |
| 7 blind and sealed | Sealed: taken, see below. Blind pages: open |
| 20 replay gate passes without the strict comparison | Open |

## Faults found in the judge itself

- **KiCad's solder mask check does not repeat.** On one board eight checks gave 11, 11, 11, 11, 11, 12, 15 and 17 bridges: it names whichever track its threads meet first. The openings are the same each time, so a bridge counts once for each opening. Limit: a second bridge at an opening that was already bridged is not seen as new.
- **Two arena runs at once used the same cores** (Freerouting got 79 CPU seconds in 300 s). Each core is now reserved with a lock file in `~/arena/cores`.
- **Our SES import lost the class drill**: a via with the class's own drill was written with 0.3 mm (`write_board` without the project), which gave Freerouting 5 false drill errors on sonde. The arena writes the class's drill. The same fault may hit users of `board.import_specctra_session` (not checked).

## Board sets

`open` and `sealed` have 20 boards each, 4 to 8 layers, 40 different authors, found by `~/kelvin-build/040/arena/tools/`: `find_boards.py` (1,152 repositories, 691 boards), `fetch_boards.py` (254 fetched, 156 fit), `check_boards.py` (one per author, no copy of a KiCad demo, no two boards with 60 % equal footprints, KiCad's own check), `split_boards.py` (nothing open and at most 10 errors in the original; pairs of similar size, a coin decides). Addresses, commits and licences stand in `boards.json` of each set. Names of `sealed` stand only in `~/kelvin-build/040/arena/sealed/` and on box kelvin-c-4. Whether a person or a router drew an original is not known.

## Freerouting

2.6.0, the newest release, jar with SHA-256 `a2929fe3…` (checked at each run), Java 25, 4 cores, the same time limit as Kelvin. Settings tried on mixer and stickhub, 300 s, 2 cores that other runs shared:

| Settings | mixer open | stickhub open |
| --- | --- | --- |
| defaults | 2 | 5 |
| planes first | 0 | 5 |
| 40 passes without gain, patient optimizer | 2 | 2 |
| both | 2 | 0 |
| planes first, no limit on passes without gain | 1 | 1 |

"Both" is the arena's setting for Freerouting; `-- ARGS` replaces it.

## State

See `~/kelvin-build/040/arena/results/` for tables.
