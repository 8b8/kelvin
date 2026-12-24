# 040-router-escape: escapes, pairs, buses

Branch `040-router-escape`, box `kelvin-c-2`. The brief: `~/kelvin-build/briefs/040-router-escape.md`.

## Done

| Part | Module | Command |
| --- | --- | --- |
| Escapes of a whole chip | `crates/engine/src/core/pcb_escape` | `board.escape` |
| Pairs, all at once | `crates/engine/src/core/pcb_pair` | `board.route_pairs` |

The core calls `pcb_escape::plan::Planner::new(..).plan(footprint)` and `ChipPlan::others(&[pin])`, and `pcb_pair::plan::plan(..)`.

### Escapes, escaped pins against the proven bound

| Chip | Escaped | Bound | Time |
| --- | --- | --- | --- |
| Generated, 2,116 pins | 1197 | 1197 | 0.71 s |
| Generated 32 x 32, random nets | 657 | 657 | 1.6 s |
| vme-wren IC14 | 375 | 375 | |
| thor J1 | 293 | 293 | |
| VCU118 U1 | 1151 | 1160 | 8.0 s |
| cm5 M301 | 37 | 38 | |
| Tiny Tapeout U6 | 44 | 46 | |
| RoyalBlue U5 | 22 | 23 | |

Escapes laid as fixed copper before the old router, open connections after refill: RoyalBlue 138 to 51, Tiny Tapeout 325 to 119, CM5 32 to 30, ColdFire 62 to 164 (worse: two signal layers, edge-row chips only, so fixed stubs take the room).

### Pairs, on the copper-free board

| Board | Links joined | Coupled | Vias | Time |
| --- | --- | --- | --- | --- |
| cm5 | 38 of 38 | 0.80 | 21 | 0.6 s |
| vme | 55 of 55 | 0.91 | 12 | 10.7 s |
| thor | 198 of 198, 44 loose ends | 0.90 | 185 | 68 s |
| Tiny Tapeout | 2 of 2 | | | 0.1 s |

A loose end stops at the edge of a closed pad row; the single-track router finishes it. Human coupled share (arena): vme 0.87, thor 0.91, cm5 0.89.

## Experiments

- Escapes, 32 x 32 random nets, time and track: negotiation only 24 s, 771 mm; flow then improve 0.9 s, 678 mm; negotiation then improve 40 s, 642 mm; greedy, flow, improve, uncross 3.5 s, 628 mm. Negotiation refuted for escapes.
- Pairs, weight of the distance map 1.25, 1.5, 1.8: 1.5 is best.
- Pairs, price of a bend 0.125, 0.4, 1 mm of track: 1 mm is best (a third of the bends, half of the skew).
- Pairs below a ball grid start at the pad's escape exit or at its via: the via gives fewer single tracks inside the grid (dangling ends on thor 148 to 60).
- Distance map that ignores side, crowding and room for vias: searches flood; vme and thor over 120 s. With them: the table above.

## Advice, taken or not

- Astra 8: taken. The bound comes from a relaxation only, vias are packed by the largest distance that applies.
- Astra 16: taken. `others` gives alternatives, exits can be ripped.
- Astra 17: open. Pairs come from KiCad's pair names plus the rules; a name alone still makes a pair.
- Neon's ring proof, tile capacity, via stagger, bus spacing and skew formulas: not taken, Astra's counterexamples hold.
