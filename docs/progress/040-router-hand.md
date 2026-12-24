# 040-router-hand: routing by hand

Branch `040-router-hand`, box kelvin-c-3. Brief: `~/kelvin-build/briefs/040-router-hand.md`.

## Design

- **Speed.** First the same results in less time (caches, indexes), proven by equal digests of every preview along replayed mouse paths; then a time budget above the port, never inside its order.
- **Part drag.** A new dragger beside `ComponentDragger`: each connection keeps as much of its old track as it can and gets a new end to the moved pad; foreign tracks under a moved pad walk around it and shove what is behind them.
- **Ribbon.** One fat trace (width of the whole bundle) is routed by the ported walkaround, then split into lanes that are exact offsets of its middle line. Gathering and fanning out are separate steps at the two ends.
- **Ghost.** One search field grown from the target, kept while the board stands still. The cursor only reads the way back, so a mouse move costs a lookup.

## Bench

`cargo build --profile perf -p kelvin-engine --example hand_bench`, then `hand_bench --board jetson-agx-thor-baseboard/jetson-agx-thor-baseboard.kicad_pcb --gesture trace --mode shove`. It removes two-pad nets and draws them again along the designer's own path with hand wobble, 0.17 mm a move. `--digest` hashes every preview with the router's wall-clock limits replaced by work limits.

## Answers to the advisors

- Astra 18 (late ghost): taken. A ghost carries the generation of the request (cursor, layer, sizes, fixed part, board revision); only the ghost on screen that still matches can be accepted.
- Astra 19 (impossible ribbon): taken. The ribbon names the member or the width that does not fit and commits all members or none.
- Astra 20 (faked frame time): taken. The bench reports the time to the shown preview, the age of the preview, and checks the committed copper with KiCad.
