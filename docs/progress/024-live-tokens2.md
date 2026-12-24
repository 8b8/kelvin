# 024-live-tokens2: live editing, second hillclimb

Branch `024-live-tokens2` from `024-tokens` (d30cf3cae8), box `kelvin-perf`. Brief `~/kelvin-build/briefs/024-live-tokens2.md`.
Harness `~/kelvin-build/024/live/`: `live.py` (now logs and checks every step of the person), `preflight.py`,
`install-perf.sh`, practice sets `tasks2/` and `tasks3/`, sealed sets `sealed/`. Builds on the box in
`~/tok/bin`: `l2-4` (this branch), `r023` (0.2.3 plus the bench host's person module, from the detached
worktree `024-live-tokens2-base`).

## Numbers (sonnet-5-6 medium, tokens are the total of all runs)

Practice `tasks2` (meanwhile-values, sheet-caps, series-pin), 3 runs each:

| Build | Attached | Without the app |
| --- | --- | --- |
| head (d30cf3cae8 plus the bench host fix) | 9/9, 708k, 53 turns | 9/9, 1,261k, 62 turns |
| d0cf10de9c | 9/9, 497k, 36 turns | |

Practice `tasks3` (undo-follow, sheet-fields, swap-pins), build d0cf10de9c, 3 runs each:
sheet-fields 3/3 37k (without the app 35k), swap-pins 3/3 36k (34k), undo-follow 3/3 70k (33k).

## What changed

- A run that goes stale because the person changed something else is run again once by `kelvin mcp`
  itself (`UNTOUCHED` mark; only when no item of the person's is in the run, never with `if_revision`).
- A reroute after a move or footprint swap deletes the copper it newly leaves dangling.
- One `here:` line per reply (the newest); unused pins left out; a schematic-only value change of the
  person is named.
- Attached instructions: no `open` call before `do`; a plain change on "this" goes on
  `kelvin.selection()` in the first script.
- Bench host: a step of the person waits while an agent script holds the design (the host used to exit),
  is logged, and an unknown kind of step is refused.

## Found, not changed here

- The app refuses a person's edit while an agent script runs ("a plugin run is in progress"). The
  person is told, the edit is not queued.
- `kelvin.build` replies do not state the connections of the new part, so agents check with a further
  call (build.js belongs to `024-edit-all`).
