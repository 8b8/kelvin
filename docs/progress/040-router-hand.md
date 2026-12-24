# 040-router-hand: routing by hand

Branch `040-router-hand`, box kelvin-c-3. Brief: `~/kelvin-build/briefs/040-router-hand.md`.

## Design

- **Speed.** First the same results in less time (caches, indexes), proven by equal digests of every preview along replayed mouse paths; then a time budget above the port, never inside its order.
- **Part drag** (`router/part_dragger`). Each cursor position is solved from the untouched board, so a part never drags old mistakes along. Each connection keeps as much of its old track as it can. If any connection fails, the last legal preview stays.
- **Ribbon** (`router/ribbon`). First closed forms: pads leave in one of 8 headings, columns of pads escape through channels, and the bundle follows the cheapest clean octilinear way. When that way is blocked, `router/maze` searches every lane on one grid with rising prices for shared cells. Every lane is checked exactly before it is shown.
- **Ghost** (`router/ghost.rs`, `maze/field.rs`). One search field over all copper layers, grown from the target and kept while the board stands still. A mouse move reads the way back. The result is checked exactly, and `route.take_ghost` lays the lines that were shown. A ghost belongs to one branch of the router's world, so a late one can never be taken. The ribbon's ghost lives inside the shown ribbon and dies with it.

## Bench

`cargo build --profile perf -p kelvin-engine --example hand_bench`, then `hand_bench --board jetson-agx-thor-baseboard/jetson-agx-thor-baseboard.kicad_pcb --gesture trace --mode shove`. It removes two-pad nets and draws them again along the designer's own path with hand wobble, 0.17 mm a move. `--digest` hashes every preview with the router's wall-clock limits replaced by work limits.

## Answers to the advisors

- Astra 18 (late ghost): taken. A ghost carries the generation of the request (cursor, layer, sizes, fixed part, board revision); only the ghost on screen that still matches can be accepted.
- Astra 19 (impossible ribbon): taken. The ribbon names the member or the width that does not fit and commits all members or none.
- Astra 20 (faked frame time): taken. The bench reports the time to the shown preview, the age of the preview, and checks the committed copper with KiCad.
- Astra (escape and hand): walkaround was the slow part on Jetson, confirmed by profile. The one worker in `route/loan.rs` now takes drags too.
- Neon: a via bank whose stagger is always zero and a fat spine that misses lanes with a larger clearance were both right. The ribbon checks each lane.

## Refuted

- One fat trace walked round obstacles, then split into lanes: finds nothing in dense areas, because a bundle can split round a via and a fat line cannot. Kept only as the last resort.
- Lanes walked one after the other with KiCad's walkaround, in three orders or re-inserted: the first lanes close the corridor for the rest.
- Lane ends placed off the search grid: the spacing came out one cell short. The grid now runs through the cursor and the slots lie on it.
- Settling all traces of a dragged part in one shove: one bad head fails all of them. One at a time works.
- A ceiling on clearances alone as the speed fix: about 5 %.

## State

See the numbers in the last commit message that names them. KiCad's regression logs: 10 of 10 strict on `s9` (2026-12-24 09:18).
