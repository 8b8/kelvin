# 023-test-speed

Goal: engine and app suites in the least wall time and CPU with the same faults caught. Seats: `seat-app5`, `seat-ax`.

## Measured (PC, 2026-12-23)

- App suite alone: 1,528 tests, 2,144 s user + 354 s kernel CPU. Wall 290 s at 32 threads (50 % other load), 383 s at 12 threads (100 % other load). CPU is the same, so the "summed test time" (8,173 s against 4,332 s) is mostly waiting, not work.
- Mac profile of the app suite (M4 Pro, 1,570 CPU-s): welcome-screen plate drawing 14 %, stock footprint library load 7 %, board painting 16 %.
- Alone on the PC: `closing_the_window_during_the_tour...` 31 s, `forty_calls...` 10 s (136 s in the full suite).

## Done

- `~/kelvin-build/full-round` (+ `full-round.py`): one build, all test programs side by side, source checks. First run: 46 programs, engine 3,388 passed / 174 ignored, app 1,528 / 94, plugins 465 / 1.
- Waits in app tests sleep instead of spinning (first commit, effect not measured alone).
- Welcome plate drawn once per test process (test build only).

## Found, not mine

- `xtask kicad-cli-check` fails on `tools/ax/attach-small/harness.py:23`; `xtask words` reports 4 problems (`rescue.rs:100`, `first_run/scenes.rs:200`, `attach/show_scenes.rs:42`, `viewer3d/look_bar.rs:17`). Both on this branch base (main `8eac33951e`).

## Left

- Prove `full-round` catches a broken engine test and a broken app test.
- Engine test build time by phase; linker, debuginfo, opt-level.
- Slow tests, the plugin `resolve_*` pair.
