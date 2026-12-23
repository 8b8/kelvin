# 023-drc-rest: incremental recheck of the last five design checks

Branch `023-drc-rest`, `main` at 6d2bf38883 merged in. PC seats `seat-eng3` and `seat-router`. Evidence `~/kelvin-build/023/drc-rest/`.

## What is in the branch

- `solder_mask` reuses the last check: per item, whether its test met nothing, which pairs it marked and which zones it hit (`solder_mask/memo.rs`). It still emits every finding.
- A fix for a wrong result that `main` has too: with zone refill off, the after-edit check named other tracks in a missing connection than a full check (6 of 150 edits on `video`). A reused ratsnest now rebuilds every net a fresh build would order differently (`rebuild_ratsnest_as_built`). Test `pins_a_bug_the_order_of_tied_clusters_follows_edits_of_another_net`.
- `silk_clearance`, `footprint_checks`, `library_parity` run whole. A reuse for each was built, was exact, and was removed: in a release build none made an update 10 % or 50 ms faster (commits 9942b258de, 3377b85c4f, 15411ea77e, reverted in 5885766565).
- `sliver_checker` runs as before (narrowed by layer). A component-wise union is not exact: Clipper clamps an intersection to the scanbeam, which every vertex of the layer sets.

## Measurement (release build, 12 edits per kind, variants taking turns edit by edit)

"main" is the same binary with every new reuse and the fix switched off (`measure-harness.patch`, not committed). Logs `rel-jetson.log`, `rel-others.log`.

- Solder mask reuse on jetson: a silkscreen move 0.83 s without it, 0.65 s with it; the provider 0.27 to 0.31 s without, 0.13 s with. A track move does not change: `sliver_checker` (0.37 s) sets the time of the test phase. No effect on `video` and `pic_programmer`.
- `vme-wren`: every edit is a full check (`RulesReadPlaces`), so no reuse runs there.
- The ratsnest fix is inside the noise (jetson -2 to +3 %, others at most 2 %).
- A jetson track update of 1.09 s: tests 0.39, zone refill 0.18, load 0.18, net propagation 0.11, carried connectivity 0.10.
