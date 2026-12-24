# 024-sch-drawing

## Done

- `schematic.tidy` (`crates/engine/src/core/sch_tidy/`), script function `kelvin.tidy_schematic`, used by `kelvin.build` (and `kelvin.sim.schematic` through it) for fresh parts. Its arguments (`document`, `refs`, `added`) are frozen: `024-from-board` uses them.
- Whole-sheet mode: parts drawn as islands and packed on the paper.
- Beside mode (`refs` given while other symbols stay): new parts go to free room near the pins they connect to, inside the frame; drawn items are obstacles and wire targets; the page grows only when no room is left; new symbols hide Footprint, Datasheet and Description.
- Text rule (`declutter.rs`): references, values, power names, net names and notes must not overlap each other (1 mm apart side by side), symbol bodies, pins with their numbers, or wires. Only items that tidy drew or moved are moved.
- Property gate: `cargo xtask tidy-gate [--pictures <folder>] [filter]` (`built` runs only the 20 circuits).

## Gate results (2026-12-24, box kelvin-5, debug build)

| Set | Result |
| --- | --- |
| 20 circuits made with `kelvin.build` | 20 good, 0 failed, slowest build 7.5 s |
| Overlapping texts on those 20 | 61 without tidy, 0 with it |
| Corpus, every drawn sheet re-arranged whole | 306 good, 116 failed, 124 sheets refused and left unchanged, 2 unreadable |
| Overlapping texts on arranged corpus sheets | 13984 before, 2528 after |

Tests of engine, plugins, ax and cli: 3627 passed, 0 failed. The seven source checks and `cargo check --workspace --all-targets` pass.

Pictures: `~/kelvin-build/024/drawing/` (five sheets before and after), `~/kelvin-build/024/sch-drawing/beside/` (parts added to drawn sheets).

## Remaining

- The property does not hold for whole-sheet tidy of drawn corpus sheets. 116 sheets get new ERC findings, mostly `label_dangling` with `unconnected_wire_endpoint`, then `pin_not_connected`. Hierarchical and bus sheets are the bulk. It holds on all 20 built circuits, which is the path `build` uses.
- Failure counts on some large corpus sheets differ between two runs of the same build, so the whole-sheet result is not fully repeatable there.
- Large sheets are slow: 230 s for `vme-wren/ddr4-ps` in a debug build.
- PWR_FLAG pairs and some connectors stand apart and connect by name only.
- Parts added to drawn sheets (final code): the probe sheet has 0 ERC errors, and interf_u, ecc83 and pic_programmer have no new findings. video gets three label warnings (same local and global name, single global label, isolated pin label) after a part is put in series on a net that has a drawn global label.

## Found outside this work

- `kelvin.build` merged nets when a spec split an automatic net (ecc83, R901). The orchestrator took it.
- No net list import in the tree places symbols, so there is nothing to hook tidy into there.
- The layout can emit the same wire segment twice (seen on the 40-part circuit). KiCad accepts it.
