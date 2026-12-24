# 024-from-board: draw the schematic of an open board

Brief: `~/kelvin-build/briefs/024-from-board.md`. Branch `024-from-board`, from `024-tokens`, with `024-sch-drawing` merged.

## Done

- `schematic.create`: an empty root sheet beside the open board, one undo step, saved with the next save.
- `board.footprint_pins`, `board.link_symbols` (engine), `kelvin.build({from:"board"})` (`crates/plugins/src/from_board.js`).
- `library.item`, `kelvin.lib.symbol` and placement read a symbol library that is not saved yet.
- The save check covers a new symbol library. Parity findings do not hold a save when the saved project had no schematic.
- More than 250 parts: 150 to a sheet, ordered by board position. More than 120 parts on a sheet: no `schematic.tidy` (it took 284 s of 292 s on 163 parts and then declined).
- Three faults of multi-sheet drawing in `build.js`: power symbols and no-connects were skipped when another sheet had a pin at the same point; `rowFor` was quadratic.

## Proof

Harness: a script outside the repository (`~/fb.py` on box `kelvin-c-5`) that builds each demo board alone, compares pads per net with KiCad's netlist, runs KiCad's ERC, and runs `board.update_from_schematic` after `link: true`.

## Remaining

- `schematic.tidy` declines on most boards above 20 parts ("a pin would leave its net"), and the sheet stays in labelled rows. That is lane `024-sch-drawing`'s code.
- A part with three or more units: KiCad may name another unit in the footprint link after a reload. `link_symbols` follows the order of the written file.
- A board whose saved project already holds capped DRC errors needs `accept: ["capped"]`, as every edit of it does. `kelvin do` has no accept.
