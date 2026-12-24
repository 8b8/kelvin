# 024-sch-drawing

## Done

- `schematic.tidy` (`crates/engine/src/core/sch_tidy/`), script function `kelvin.tidy_schematic`, used by `kelvin.build` (and `kelvin.sim.schematic` through it) for fresh parts. Its arguments (`document`, `refs`, `added`) are frozen.
- Whole-sheet mode packs islands on the paper. Beside mode (`refs` given while other symbols stay) puts new parts in free room near the pins they connect to.
- Never worse (`guard.rs`): the same pins on the same nets with the same names, no symbols stacked, and no new ERC finding, checked on the sheet in the order it will be saved. If the whole sheet fails, wire-connected groups are tried (at most 16 attempts, groups up to 24 parts). The report lists `kept_as_drawn`; if nothing holds, nothing changes and the refusal names what stood in the way.
- Same input, same result: three runs on one file give the same output with UUIDs masked. No step depends on time.
- `refs: []` with `added` moves no part and only spaces those labels and texts apart. `kelvin.build` calls it when new parts stay in rows.
- Existing power symbols and labels keep their UUIDs when redrawn.
- Hidden pins that carry a wire, label, power symbol or no-connect move with their part.
- Gate: `cargo xtask tidy-gate [--pictures <folder>] [filter]`. It upgrades each corpus sheet once with `kicad-cli`, and re-runs ERC on a new finding, because KiCad's counts vary between runs on one file.

## Gate results (2026-12-24, box kelvin-5, `--profile perf`, head a47362411a)

| Set | Result |
| --- | --- |
| 20 built circuits | 20 good, 0 failed, slowest build 0.8 s, 0 overlapping texts |
| Corpus schematics | 420 good, 0 failed, 4 unreadable |
| Corpus sheets | 340 arranged, 146 partly kept, 163 unchanged |
| Overlapping texts on arranged sheets | 22942 before, 15819 after |
| Slowest sheet, under 8 parallel jobs | 26.7 s (`vme-wren/fpga-power`) |

Tests of engine, plugins, ax and cli: 3627 passed, 0 failed. The seven source checks and `cargo check --workspace --all-targets` pass.

From-board, 17 demo boards (33 sheets): 8 sheets tidied (6 on 01a1b1b5a2 by the same count), netlist equal on 17 of 17 boards, 0 KiCad ERC errors. Overlapping texts 6449 before, 3231 after. `interf_u` takes 2.5 s without the retry skip, so the skip is gone.

Pictures: `~/kelvin-build/024/sch-drawing/from-board/`, `~/kelvin-build/024/drawing/`, `~/kelvin-build/024/sch-drawing/beside/`.

## Remaining

- Whole-sheet layout itself often fails on drawn sheets (a pin would leave or join a net: `pic_programmer` U2 pin 10, `vme_interface`, most from-board sheets). The guard keeps those parts as drawn. These layout faults are next.
- Sheets with more than 120 new parts stay in rows.
- Overlaps left in from-board rows are on large connector and module sheets on 2.54 mm pin columns (`cm5`, `vme-wren`, `jetson`, the `interf_u` FPGA): label over label, and label over a power symbol.
- `kelvin do`'s checked save can refuse a tidied sheet that KiCad counts as unchanged: its verify pairs findings by item and position, and on a sub-sheet opened alone it lists 11 `pin_not_connected` where `sch erc` lists 14.
- The three label warnings on `video` (a part put in series on a net with a drawn global label) were not re-run after the guard landed.
- `vme-wren/vme_interface` takes about 14 s on an idle box.
