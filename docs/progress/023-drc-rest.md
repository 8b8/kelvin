# 023-drc-rest: incremental recheck of the last five design checks

Branch `023-drc-rest` from `main` at ccf95be0ec. PC seat `seat-eng3`. Evidence `~/kelvin-build/023/drc-rest/`.

## Baseline (debug, seat-eng3, sequential providers, `KELVIN_DRC_TRACE=1`)

- jetson, 20 edits: median of updated edits 7.33 s (sequential, so slower than the normal parallel run).
- solder_mask 1.20 s: bridge tests 0.98 s, tree build 0.16 s. jetson has web width 0, so no mask union and no silk-to-mask test.
- sliver_checker: the union `simplify()` of one changed layer dominates (0.3 to 2.5 s); collecting item polygons is 0.02 to 0.3 s.
- silk_clearance 0.35 s, footprint_checks 0.07 s, library_parity 0.01 s.
- Logs `base-seq-*.log`.

## Plan and decisions

- solder_mask: per-item records (quiet, candidates, zone hits) carried in `Checked`; a quiet item with no changed item near it is not tested again. Every item with an event is tested again, so report order comes from the current tree. Scope stays Whole: the provider still emits every finding.
- sliver_checker: stays as it is (narrowed by layer). A component-wise union is not exact: Clipper's scanlines depend on every vertex of the layer.
- silk_clearance: wire `SilkCarry`. footprint_checks and library_parity: per-footprint memo, replayed inside the same loop with the same error limits.

## State

- solder_mask code written, not yet built: the PC's drive C was under its floor (2 GB free).
