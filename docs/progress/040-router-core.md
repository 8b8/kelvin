# 040-router-core

Branch `040-router-core`, box `kelvin-c-1`. Design: `docs/plans/040-router-core.md`. Harness: `~/kelvin-build/040/core/` (`bg`, `wait`, `arena`, `pic.py`), inputs on the box in `~/040/in`.

## State

- 030-router is merged. `core/pcb_route_mesh.rs` and `core/pcb_route_mesh/` hold the whole-board router. It runs for a whole-board request with vias and no repair; every other request still takes the old path.
- Temporary code to remove before hand-over: `knob()`, every `eprintln!("MESH …")` in the mesh, the `eprintln!("T …")` timers and `KELVIN_NO_MESH` in `pcb_route_auto.rs`.

## Numbers

Judge: `kicad-cli pcb drc` with refilled zones, on stripped boards, box with 16 cores. Commit c33e00cd7e, three boards at one time, so the times are upper values.

| Board | Layers | Open | Time |
| --- | ---: | ---: | ---: |
| cm5 | 6 | 0 | 16.5 s |
| coldfire | 4 | 0 | 24.7 s |
| tinytapeout | 4 | 0 | 29.9 s |
| video (binary of 4821854785, half lattice) | 4 | 0 | 83.5 s |
| royalblue | 8 | 0 | 7.4 s |
| qa22826 | 2 | 0 | 5.1 s |
| stickhub | 2 | 0 | 1.7 s |
| interf | 2 | 0 | 4.0 s |
| mixer | 2 | 0 | 1.6 s |
| onair | 4 | 4 | 11.1 s |
| qa22475 | 4 | 4 | 10.7 s |

The old router (44464a067b) finished 1 of 21 arena boards, mean 67.3 %. Freerouting 2.6.0 finished 4 of 21, mean 89.9 %.
The arena run of the mesh before exact stubs: 11 of 18 finished, mean 96.3 %. A run of all 21 with the present code is not done.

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

1. thor and vme under 10 minutes.
2. onair (mask openings over a pour of another net), qa22475 (0.4 mm pins with 0.2/0.2 mm rules), qa14559 (connection width).
3. All 21 boards of `--set core`, then compare pictures with the human layout.
4. Fewer vias, tracks in lanes (the quarter-cost idea of the escape lane), ends at pad centres.
5. The faults of `astra-diagnosis.md` in the old path; the via rejoin measured alone.
6. Remove temporary code, run the source checks and the route tests.
