# 040-router-escape: escapes, pairs, buses

Branch `040-router-escape`, box `kelvin-c-2`. The brief: `~/kelvin-build/briefs/040-router-escape.md`.

## Done

| Part | Module | Command |
| --- | --- | --- |
| Escapes of a whole chip | `crates/engine/src/core/pcb_escape` | `board.escape` |
| Pairs, all at once | `crates/engine/src/core/pcb_pair` | `board.route_pairs` |

The core calls `pcb_escape::plan::Planner::new(..).plan(footprint)` and `pcb_pair::plan::plan(..)`.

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

### Pairs alone, on the copper-free board

| Board | Links joined | Coupled | Vias | Time |
| --- | --- | --- | --- | --- |
| cm5 | 38 of 38 | 0.81 | 25 | 2 to 5 s |
| vme | 51 of 55 | 0.91 | | 33 to 48 s |
| thor | 198 of 198 | 0.89 | 151 | 39 to 41 s |
| zynq7035 | 110 of 111 | 0.89 | 107 | 88 to 105 s |

The four of vme that stay open cannot meet the length rule of their nets. KiCad finds no new error; it does not check zynq7035 here, because Kelvin refuses to save it with new skew findings on nets that are not routed yet.

### Pairs in `pcb autoroute`

`mesh` keeps a pair as fixed copper. An open end of a pair must be joined at that end (`stubs.rs`, `web.rs`). `hunt.rs` drops only the pair nearest to a net that stays open, keeps the finished copper (`warm.rs`), and plans the dropped pairs again on the finished board. "Beside" is the share of the length of the pairs that runs next to the mate; the human's share is in brackets.

| Board | Open | Beside | Time |
| --- | --- | --- | --- |
| cm5 | 0 | 0.89 to 0.95 (0.89) | 83 s |
| Tiny Tapeout | 0 | 0.90 (0.90) | 41 s |
| onair | 1 | 0.78 (0.78) | 40 s |
| qa6039 | 0 | 0.81 (0.76) | 6 s |
| pcb-designs | 0 | 0.77 (0.80) | 6 s |
| openairscope | 0 | 0.76 (0.85) | 86 s |

### Lanes

The polish charges 40 % more for a step without a neighbour and 3 steps for a corner. It never takes a change that adds a via. Share of all track that runs beside another trace, before and after: ColdFire 15.5 to 35.3 % (human 34.4), pcb-designs 18 to 22.5 %, cm5 44 to 47 % (human 36.5). The same charge during the negotiation gives as much but costs 10 to 40 % more vias.

## Experiments

- Escapes, 32 x 32 random nets, time and track: negotiation only 24 s, 771 mm; flow then improve 0.9 s, 678 mm; negotiation then improve 40 s, 642 mm; greedy, flow, improve, uncross 3.5 s, 628 mm. Negotiation refuted for escapes.
- Pairs, weight of the distance map 1.25, 1.5, 1.8: 1.5 is best.
- Pairs, price of a bend 0.125, 0.4, 1 mm of track: 1 mm is best (a third of the bends, half of the skew).
- Pairs below a ball grid start at the pad's escape exit or at its via: the via gives fewer single tracks inside the grid (dangling ends on thor 148 to 60).
- Distance map that ignores side, crowding and room for vias: searches flood; vme and thor over 120 s. With them: the table above.

- Pair ends in the mesh, from the nearest grid point: breaks clearances by up to half a pitch. Exact rays from the end: right.
- Closing the pads of a pair whose end is open, by clearing their grid points: works only for a pair with one open end. The rule in `Web` covers both.
- A coupled link between the two rows of a USB-C connector: refused. The polarity turns there, single tracks join them better.
- A harvest while pairs are in: three times 16 s on cm5, no result. Now only after half of the time.

## Advice, taken or not

- Astra 8: taken. The bound comes from a relaxation only, vias are packed by the largest distance that applies.
- Astra 16: taken in part. An exit is planned as a sketch and can be dropped; the mesh makes its own exits, so no list of alternatives is handed over.
- Astra 17: open. Pairs come from KiCad's pair names plus the rules; a name alone still makes a pair.
- Neon's ring proof, tile capacity, via stagger, bus spacing and skew formulas: not taken, Astra's counterexamples hold.
