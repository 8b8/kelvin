# 030-router: a router that finishes boards

Brief: `~/kelvin-build/briefs/030-router.md`. Branch `030-router` from 79337c35e3. Seat `seat-router`. Evidence: `~/kelvin-build/030/router/`.

## How the numbers are measured

- `~/kelvin-build/030/router/build-bench.sh <tag> <rows>` builds `xtask` on `seat-router` in the dev profile with `opt-level=2` and no debug info (debug assertions stay on; `--release` and `perf` are forbidden on the seats), copies the exe to `C:/kelvin-build/030-router/<tag>/` and runs the rows detached.
- `get.sh <remote dir> <local tag> <rows>` copies the records back and prints causes (`causes.py`). `exp.sh` reruns a built exe with other `--args`. `t.sh <filters>` runs engine tests with the same flags.
- These builds are about twice as slow as December's optimised builds, so times are not comparable with `release-R-2`, and `onair` hits the 900 s row limit. Its completion is not comparable either.
- The `build-bench.sh` ssh call lasts as long as the bench. A tool timeout under 1 h kills it, the remote process keeps running.

## Baseline, main at 79337c35e3 (2026-12-21)

| Board | Completion | KiCad open | New DRC | Seconds | Open connections by cause |
| --- | --- | --- | --- | --- | --- |
| sonde | 1.000 | 0 | 0 | 8 | none |
| pic | 0.988 | 1 | 0 | 29 | 1 pour split |
| stickhub | 0.742 | 33 | 0 | 446 | 14 pour split, 15 no room (10 by pads), 2 other, 3 never tried (end in a zone) |
| mixer | 0.884 | 20 | 0 | 253 | 11 thermal relief rule, 9 pour split |
| onair | 0.203 | 252 | 0 | 900 (timeout) | 182 never tried (time), 32 pour split, 20 other, 18 end in a zone |

Freerouting (December, `release-R-2`): sonde 0.979, pic 0.988, stickhub 1.000, mixer 0.994, onair 0.988 without pours.

With `retry: true`: mixer 0.890 (912 s), stickhub 0.820 (1646 s). Retry is not worth making the default as it is.

## What costs the most, and what attacks it

1. **Copper pours** (56 of the 104 refused connections, plus 11 thermal relief refusals). The router lays a track, the refill shows a zone cut in two, and the track is thrown away. Fix: keep the track and route the broken zone back together (done, step 1). Then: thermal relief refusals need the track to keep off the starved pad instead of being refused outright (`fill_breaches` gives `Remedy::Refuse`, so no other path is ever tried).
2. **No rip-up worth the name** (stickhub's "no room" class). Rip-up only takes two single connections within 1 mm of a proven neck. Fix: a search that may cross copper this run laid at a price, rips what it crosses and routes it again, with a history cost (S7b).
3. **Time on large boards** (onair's 182 never tried). Fix: find where the time goes (refills, bisections) before adding strategies; running many strategies at once would not help a run that cannot finish one.
4. **Connections ending in a zone are never tried** (3 on stickhub, 18 on onair).

## Done

- Step 1: `pcb_route_auto/stitch.rs`, a last pass over connections refused as `PlaneSplit`. It lays the connection again, routes the zone's broken halves as connections of its net, and keeps the result only if the full check passes, so a run cannot get worse. Test `a_zone_that_a_route_splits_is_joined_again_through_the_other_side` (fails with the pass off). Router tests: 320 passed, 24 ignored.

## Remaining

- Bench step 1 on pic, stickhub, mixer (running).
- Items 1 (thermal) to 4 above.
- Check that results do not depend on the number of cores for the new pass.
