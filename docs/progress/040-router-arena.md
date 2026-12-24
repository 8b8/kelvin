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
| 3 lost `.kicad_dru`, cache by name, zones removed with rule areas | Taken for the arena: rules travel with the board, the cache key is the content, no zone is ever removed except teardrops. Counterexample with a custom rule in `check-judge`. The DSN side is open until Freerouting runs in the arena |
| 4 cap of four threads behind the 16-core claim | Holds: `auto_job.rs` caps a route run at 4 threads. The arena pins a run to its cores and reports wall and CPU seconds; `--repeat-cores 1,4,16` compares the copper. No 16-core claim can be made before core lifts the cap |
| 5 time stops before refill and save | Taken. Time is the router's whole process, input file to saved board. Vias and length come from the judged file |
| 6 looks reward leaving nets out | Partly taken. Vias and length compare only the nets that both the original and the router closed. Pairs, return paths and corners still come from the old scorer: they are in the record, not in the table, until they are rewritten |
| 7 blind and sealed | Open |
| 20 replay gate passes without the strict comparison | Open |

## State

See the end of this file for numbers.
