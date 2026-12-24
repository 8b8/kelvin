# 024 speed: autorouter

Branch `024-speed-route`, box kelvin-4. Boards: corpus demos with every segment, via and arc stripped (`~/kelvin-build/024-speed-route/strip_all.py`), in `~/024/in` on the box. Old binary `~/024/kelvin-base` (d17c5eb54e). Job: `kelvin pcb autoroute <board> --dry-run --json`, `--profile perf`.

## Baseline (all ten boards at once, so wall times are high)

| Board | wall | peak memory |
| --- | --- | --- |
| ecc83 | 1.9 s | 64 MB |
| complex_hierarchy | 12 s | 218 MB |
| pic_programmer | 26 s | 303 MB |
| StickHub | 238 s | 258 MB |
| multichannel | 265 s | 588 MB |
| interf_u | 475 s | 415 MB |
| coldfire | 601 s | 1.9 GB |
| CM5 | 806 s | 1.4 GB |
| video, tiny_tapeout | over 900 s | 1.9 GB |

## Where the time goes

- Path search (A* and the second "widest" flood on failure) is the largest part.
- After the first pass, the route check refuses some connections and everything after the first refused one is laid again (24 to 26 times on multichannel and StickHub). Laying itself is cheap; the searches repeat.
- Zone refill and bisection in the check: 24 s of 147 s on multichannel.
- On 16 cores, waking rayon workers for small jobs costs wall and CPU time.

## Committed: search cache and route thread pool

1. Search cache (`pcb_route_field/memo.rs`): a repeated search whose tiles and via answers are unchanged returns its stored path, and a failed one its stored "widest" result. Keys hold the `Arc` of the plane map and keepouts, so an address cannot be reused while a record lives. Capped at 96 MB.
2. Route runs use their own rayon pool of at most 4 threads (16 MB stacks), one pool per run so two runs cannot steal each other's work.

Wall seconds, one job at a time, on a VM with about 20 % run-to-run noise (medians; every run in parentheses). Board JSON equals the old binary's on pic_programmer, StickHub and multichannel.

| Board | old | cache only | cache + pool (committed) |
| --- | --- | --- | --- |
| pic_programmer | 18.4 (14.8, 19.2, 18.4) | 16.6 (16.7, 15.2, 16.6) | 15.0 (15.0, 14.8, 15.3, 14.6) |
| StickHub | 168 (176, 174, 159, 162) | 139 (152, 136, 139) | 150 (150, 155, 141) |
| multichannel | 144 (141, 144, 157) | 126 (157, 125, 126) | 127 (128, 127, 122) |

- CPU: pic_programmer 25 s to 17 s with the pool; multichannel about 195 s to 150 s.
- Peak memory, multichannel: old 575 MB, cache only 605 MB, cache + pool 510 MB.
- Threads on the old binary (`RAYON_NUM_THREADS`): pic 16 threads 22 to 31 s, 4 threads 16 to 21 s, 1 thread 17 to 19 s; multichannel 1/4/8/16 = 181/170/187/188 s; StickHub 1/4/16 = 167/156/161 s.
- Not settled: on StickHub the pool looks about 8 % slower than the cache alone (3 runs each, inside the noise). The share of the stored "widest" result alone is not measured: one run each, no clear difference.

Checks on the committed code: `cargo check --workspace --all-targets` clean; `comments`, `file-size`, `dup-fn`, `dead-pub`, `swallow`, `test-bar`, `words` 0 problems; `cargo te -- core::route core::pcb_route core::job` 241 passed, 0 failed, 19 ignored; `cargo test -p kelvin-ax autoroute` 5 passed. No new test. The cache has no test of its own: the evidence is the equal output on three boards, none of them held out from tuning.

## Where the time goes now

`perf record -F 199 -e cpu-clock` with frame pointers, self time, share of all samples.

| Function | pic_programmer | multichannel |
| --- | --- | --- |
| `pcb_route_field::search_at` (A* loop) | 25.1 % | 22.2 % |
| Clipper (zone fill and check refills) | 3.2 % | 8.7 % |
| `Field::tile` | 3.7 % | 3.2 % |
| `Field::via_allowed` + `via_slack` + `ViaBan::clear` | 5.5 % | 7.9 % |
| `planes::Copper::covers` | 2.9 % | 2.5 % |
| `Open::push` + `Levels::push` and its sort | 5.8 % | 2.9 % |
| `ShapeSegment::collide_seg` | 1.8 % | 1.8 % |
| SipHash (`RandomState::hash_one`, plane-map blocks; tile hashes) | 1.2 % | 2.4 % |
| libc (malloc, memcpy, memset) | 10.8 % | 9.1 % |

The main route thread holds 74 % (pic) and 70 % (multichannel) of samples; the zone-fill threads 9 % and 19 %.

| Count | pic_programmer | multichannel |
| --- | --- | --- |
| Connections / routed | 86 / 86 | 173 / 149 |
| Searches / paths laid / searches with no path | 121 / 93 / 28 | 1100 / 921 / 179 |
| Lay passes (first + again) | 1 + 2 | 1 + 20 |
| Rip-ups | 0 | 0 |
| Check calls / refills | 9 / 22 | 41 / 154 |
| Time in first pass / again / checking | 7.4 / 2.6 / 4.2 s | 13.2 / 82.2 / 26.1 s |
| Search / tile stamp / refill / bisection | 8.6 / 0.8 / 1.7 / 0.9 s | 77.5 / 11.9 / 24.5 / 16.3 s |

## For the next lane (changes to the search itself)

- multichannel spends 82 of 122 s laying again after a check cut. The cache only helps where surroundings are unchanged; most stale records are real changes.
- Zone-fill memo (`pcb::zone_fill::memo`) is off in a route run unless something filled a whole board first (`set_enabled` is only called by `fill_board_zones_with_progress`). Check refills cost 24.5 s on multichannel. Not tried.
- Checkpoints run full checks during a CLI run with no time limit, where nothing reads them: 3.2 s of 122 s on multichannel.
- `RandomState` in `planes::Copper::blocks` is a free swap to `FxHashMap` if it changes no order.
- `run_id` differs between runs on complex_hierarchy with the old binary too.
