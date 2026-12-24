# 024-rust-io: engine importers, exporters, schematic, project files, plot, fab, fonts, simulation

Branch `024-rust-io`, started from `fe4440934c`. Brief: `~/kelvin-build/briefs/024-rust-common.md`. Tools: `~/kelvin-build/024/rust-io/`.

## Scorecard

Counts per 1,000 non-test lines, by `score.py` over the area of this lane.

| Measure | Start | Now | Bar | Met |
| --- | --- | --- | --- | --- |
| clone | 12.4 | 12.0 | 12.3 | yes |
| casts | 16.5 | 9.6 | 9.65 (half of Kelvin's 19.3) | yes |
| indexing | 32.7 | 22.6 | 20.7 (half of Kelvin's 41.4) | no; 20.7 without the four folders below |
| to_string, to_owned | 12.3 | 11.0 | 4.7 | no |
| collect | 8.6 | 8.7 | 3.7 | no |
| unwrap | 0.7 | 0.7 | no worse | yes |
| expect | 2.6 | 2.6 | no worse | yes |
| allow | 0.2 | 0.2 | no worse | yes |
| 99th percentile function length | 104 | 100 | no worse | yes |
| functions over 100 lines | 1.13 % | 0.99 % | no worse | yes |

Non-test lines went from 262,276 to 259,211. With the `tests_*` files left out, the figures are clone 12.1, to_owned 10.8, collect 8.6, casts 9.7, indexing 22.5.

Lane 024-rust-pcb edits `pcb/export/{step,odb,ipc2581}` and `pcb/export/vrml/libtess`, so this lane left them alone. Without them the area has casts 9.1 and indexing 20.7. Against this area's own start (16.5 and 32.7), casts fell 42 % and indexing 31 %, so neither is halved by that reading.

Why the three open numbers stand:

- `collect`: a sample of 110 sites showed that most build a value that is kept, sorted, or read more than once. The raw count went from 2,264 to 2,244, and the line count fell by about the same share.
- `to_owned`: 2,846 calls left of 3,232, spread over some 700 files. Most fill an owned field of a model, a report or an error. Lower numbers need borrowed or shared text in the model types, a change of its own.
- Indexing: what remains is mostly typed handles into arenas (`sch/connectivity`, the outline tree of the PDF writer, `xnode`) and JSON keys.

## After the merge of 024-main

The table above is the lane alone. With 024-main merged (`1864d6a1b9`, `fc6e0643cf`) the area has 261,385 non-test lines: unwrap 0.7, clone 12.1, to_owned 11.1, collect 8.9, casts 9.3, indexing 21.9, expect 2.6, allow 0.2, p99 100, 0.99 % over 100 lines. The same three bars stay open; casts and clone stay met.

15 files conflicted. Each keeps the behaviour of 024-main. `SimError` and `DesignBlockError`, which 024-main still used, are `IoError` now. New code of 024-main broke the lints at 20 places, all repaired.

## What changed

- One `IoError` for all importers, with its cause.
- Schematic connectivity, bar codes, potrace, nanosvg, PADS, gEDA, Fabmaster, Altium, EasyEDA, x-ray, PNG and JPEG reading: typed points, cursors, slice patterns and iterators in place of index loops.
- The CADSTAR board loader borrows its archive. It copied each board, figure, text, net, component and template before.
- Float points become integer points through `V2D::to_v2` at about 50 places that cast both coordinates by hand.
- The number, header and variable parsers of the DXF reader, `wx_file_config`, the BOM model and the annotator walk text by slices.

## Lints

`[workspace.lints.clippy]` in the root `Cargo.toml` denies the `correctness` group (without `approx_constant`: ported literals stay) and 20 single lints. Every other lint is off. Each member has `[lints] workspace = true`. The Linux check job of `ci.yml` runs `cargo clippy --locked --workspace --all-targets`. A `dbg!` and a `.cloned()` on integers, put into the launcher as a trial, failed the run. Not on the list because lanes that own the files are at work there: `manual_let_else`, `uninlined_format_args`, `implicit_clone`, `clone_on_copy`, `needless_borrow`, `semicolon_if_nothing_returned`, `explicit_iter_loop`. Each has fewer than 65 places left in the workspace.

## Proof

All old-against-new comparisons use a `perf` build of `fe4440934c`.

- Exports: `compare.py`, 5,362 runs of 20 kinds of export and check over every corpus project. Two files differ, `ZoneFill-4.0.7` and `tools/newstroke/font` in `pcb drc`: the known listing order of the base.
- Foreign files: 19,220 runs of `pcb import`, `sym upgrade`, `fp upgrade` and `pcb export vrml` over the corpus and 40 damaged copies of each foreign file (`imp.py`), with UUIDs and times masked and UUID-ordered items sorted. No difference.
- X-ray: 326 JSON reports, no difference outside the timing fields (at commit `790e8bcd55`; later commits changed only two short expressions there).
- Fuzz, old function against new, no difference: zint 2.7 M, bus names 30 M, potrace 400 k bitmaps, kiid 20 M, Bezier 3 M, CSV 5 M, SVG 600 k and 1,433 real files, PADS 3 M damaged files, PNG 150 k images, JPEG headers 2 M, splines 4 M, DXF numbers with BOM and annotation text 6 M, `wx_file_config` 1.5 M.
- Tests at the merge `1864d6a1b9`: `cargo test --workspace`, 4,420 passed, 0 failed, 254 ignored.
- After the merge: `compare.py` with `perf` builds of 024-main (`6edf22ecbd`) and of `fc6e0643cf`. Three `pcb drc` reports differ: `ZoneFill-4.0.7`, `tools/newstroke/font`, `drc_proto/basic_hole_clearance`. In 40 runs of each build on each file, both builds changed the order of the findings from run to run and always gave the same set of lines, UUIDs masked. The import, fuzz and x-ray comparisons were not repeated on the merged tree.
- Clippy, `cargo check` and the source checks passed again at `fc6e0643cf`; the tests ran at `1864d6a1b9`, before the last two commits of 024-main (plugin host and app). The tests of `kelvin-plugins` passed at `fc6e0643cf`, 233; those of the app were not repeated.
- Source checks: `comments file-size dup-fn dead-pub swallow test-bar words`, each run alone.

No claim is made about speed.

One fault of the proof itself: an earlier `imp.py` ran the VRML export on the files in the reference corpus of box `kelvin-1`, and Kelvin wrote 305 `.kicad_prl` files beside them. One test failed because of them. They are deleted, `imp.py` works on copies now, and nothing else in `~/ref` changed.

## Findings, not changed

These behave the same before and after. A fix would change behaviour, so the orchestrator decides.

1. `import_gfx/tinyspline.rs`, `to_beziers`: a spline whose knots lie about 1e-4 apart makes the loop run forever. KiCad's tinyspline has the same fault.
2. `import/altium/sch_loader.rs:167`: a damaged `.SchLib` panics with "a sheet is being loaded" (`imp.py`, `mounting_holes.SchLib`, copies 19, 22, 31, 38).
3. Two importers trust a size that a damaged file names, and the process dies. The released 0.2.3 dies in the same way on the same two files.
   - PADS, `import/pads/parser_misc2.rs`, `get_layer_infos`: it makes one layer record for each number up to `MAXIMUMLAYER`. Copy 4 of `synthetic_testpoint.asc` names 99999999999, so memory grows until the system stops the process. This is the run that used 32 GB. KiCad's `PARSER::GetLayerInfos` has the same loop.
   - Altium, `import/altium/compound_file_reader.rs`, `read_file`: it reserves the size that the directory entry of a stream names. Copy 17 of `mounting_holes.SchLib` names about 24.8 PB, so the process aborts at once and uses no memory.
4. PADS shortcut pin tokens that hold both non-ASCII bytes and `{}`: the old code read each byte as one character, the new code keeps the text, as KiCad does. No corpus file and no fuzz case has one.

## Not touched

The save, history and recovery files of `vcs/` and the updater need the `verify-save-recovery` and `verify-update-launch` runs, so they got no rewrite. Three small edits are there: `core/save.rs` passes an `Option<&mut _>` on without `as_deref_mut`, `update/unpack.rs` passes `bad` instead of a closure, and two tests changed a literal and a borrow.
