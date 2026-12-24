# 024-sch-drawing

## Done

- `schematic.tidy` (`crates/engine/src/core/sch_tidy/`), script function `kelvin.tidy_schematic`, used by `kelvin.build` (and `kelvin.sim.schematic` through it) for fresh parts.
- Whole-sheet mode: parts drawn as islands and packed on the paper.
- Beside mode (`refs` given while other symbols stay): new parts go to free room near the pins they connect to, inside the frame; drawn items are obstacles and wire targets; the page grows only when no room is left; new symbols hide Footprint, Datasheet and Description; `added` names the items build just made.
- Property gate: `cargo xtask tidy-gate [--pictures <folder>] [filter]` (run it with `--release`).

## Remaining

- Gate results: see below once a clean run exists.

## Found outside this work

- `kelvin.build` merges nets when a spec splits an automatic net (ecc83: `SER_IN: [P3.1, R901.1]`, `SER_OUT: [C1.1, R901.2]` leaves both R901 pins on `/SER_IN`). Tidy is not involved: the same with tidy switched off.
- No net list import in the tree places symbols, so there is nothing to hook tidy into there.
