# 040-router-core

Branch `040-router-core`, box `kelvin-c-1`. Design: `docs/plans/040-router-core.md`. Harness: `~/kelvin-build/040/core/` (`bg`, `wait`, `arena`, `pic.py`), inputs on the box in `~/040/in`.

## State

- `core/pcb_route_mesh.rs` and `core/pcb_route_mesh/` hold the whole-board router. It runs for a whole-board request with vias and no repair; every other request takes the old path. Merged: 024-tokens (be3fae5805), `040-router-hand`, `040-router-arena`, `040-router-escape` (e9f4d7ceb9).
- Two commits are named to the arena: 66c527f597 (the clock state) and the merge with the escape lane on top.
- When the mesh leaves connections open and time is left, the old path runs from the mesh's copper, then from nothing (`one_by_one.rs::after_mesh`). The board with more joined connections wins, a tie goes to the mesh.
- The mesh leaves nets with a length window, a skew rule or a via-count rule to the old path, which checks those rules. A guarded analog net that the mesh lays more than 5 mm beside a clock is routed again by the old path, if no connection is lost.
- The pair stage gets a quarter of the time left. A set-up that uses the whole limit returns what the run holds.
- `places.rs`: nets, pads and tracks that no rule can tell apart share a rule answer. The key holds the net class, the match with every quoted name in the rules, same net, coupled pair, layers and the named courtyards and areas that the item touches. Re-check of cached answers against fresh ones on zynq7035: every 97th answer with free probes and pads, every 1,009th with laid tracks, no difference.
- No debug output and no switches are left.

## Numbers

The arena's judge, 757756ad25: 18 of 21 finished on `core`, 0 new KiCad errors on 41 boards (`~/kelvin-build/040/arena/results/kelvin-757756ad25/`). Old router 44464a067b: 1 of 21.

Own harness (`kicad-cli pcb drc` with refilled zones, stripped boards, 16 cores, two or three boards at a time), 66c527f597:

| Board | Open | Segments | Vias | Seconds |
| --- | ---: | ---: | ---: | ---: |
| cm5 | 0 | 1307 | 198 | 124.5 |
| coldfire | 0 | 2596 | 308 | 115.1 |
| onair | 0 | 1577 | 137 | 88.0 |
| qa14559 | 0 | 1033 | 170 | 45.0 |
| stickhub | 0 | 512 | 53 | 20.9 |
| mixer | 0 | 503 | 20 | 5.2 |
| thor, limit 240 s | 499 or more | 6799 | 410 | 240.0 |
| vme, limit 240 s | 499 or more | 5049 | 554 | 224.2 |
| zynq7035, limit 240 s | 499 or more | 18 | 6 | 231.6 |

KiCad's report stops at 499 open items.

## Refuted

| Idea | Evidence |
| --- | --- |
| Lift nets of one neighbourhood together in one batch | 3 times the expansions, more opens |
| Cut the sore piece of a path and reconnect locally | little speed, 15 % more vias |
| Greedy pass, then a corridor around it | same total effort |
| Look back of 20,000 to 100,000 nodes from the goal | no better than 3,000 |
| More patience or more checks | same opens |
| Weighted A* (1.1) | staircases, more conflicts later |
| The same repair pressure in every check | twice the opens of a rising pressure |
| Overlapping batches, also with an ordered commit | no gain |
| Tracks to the pad centre, haste in the search | no gain |
| Other via prices | 12 mm first, 6 mm in the polish won the sweep; on boards over 3,000 connections the first price is the plain one |
| Skew and via-count nets in the mesh | 31 new skew findings on zynq7035 at 900 s, two failing rule tests |

## Advice

`astra-plan-review.md`:

- 8 (false impossibility proofs): taken. The mesh gives no proof. "Unreachable" means only that no path exists on this lattice with these stubs, and the report must say that.
- 9 (no conflicts can mean no routes): taken. A check counts open parts of each net from its real components, and the best checked state is kept. A net without a path stays in `broken`.
- 10 (a plane is no sink): taken. A net joins a pour only at the island that the real fill made (`ground.rs`), and after each fill the parts are computed again.
- 11 (disjoint boxes are not independent): taken. Only the search runs in parallel. Copper is written in batch order, and the whole board is poured and judged at once.
- 12 (sampling is a filter): taken. The lattice walls are a filter, stubs use exact collision, and `Judge` runs the exact rules on the laid copper.
- 13 (budget the real graph): taken. Measured: 1824 x 1024 x 10 nodes on thor take 2.2 GB in the whole process.
- 14 (ordering and costs): taken in part. Costs are integers, keys are total. The bound counts a via only where a via is needed.
- 15 (the control has moved): not measured yet. The via rejoin was not measured alone.

`neon-core.md`: negotiation with history taken. The global plan stage (GCell, cuts) is not taken: the detailed lattice closes the boards without it. Pull-taut finish: open, see "Next".

## Next

1. zynq7035: the set-up takes 100 s after the pairs. Most of it is rule evaluation: 172 clearance and 104 hole rules per question.
2. vme: more than 500 open at every limit measured so far.
3. The fallback measured against a binary without the mesh on two small boards.
4. Progress of the mesh in the job status.
