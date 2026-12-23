# 023-attach-sim: an attached agent simulates the open schematic

Branch `023-attach-sim` from local `main` (ccf95be0ec). Brief: `~/kelvin-build/briefs/023-attach-sim.md`.
Plan, threat list and the map to the r10 findings: `~/kelvin-build/023/attach-sim/plan.md`. Logs of each run: the same folder.

## Design

1. The app sends the live schematic as text to one `kelvin sim-worker` process (`crates/engine/src/sim/worker/`).
2. The worker loads ngspice and its code models first. Then the system takes its rights away, the worker proves that by failing to open its own program, and only then the app sends the circuit. "Load, lock, then read."
3. The worker asks the app for model files over the pipe. The app's gate (`gate.rs`) gives bounded plain files of the project and the model libraries. The app parses nothing.
4. The worker puts each `.include` and `.lib` file into the circuit text itself (`includes.rs`), runs ngspice inside its own process and returns at most 8 MiB.

| System | Lock |
| --- | --- |
| Windows | restricted token (no SID gives access, no privilege), untrusted integrity, job with 1 process and a memory limit |
| macOS | `sandbox_init` with `(deny default)`; memory watched by the app each 20 ms |
| Linux | seccomp list of allowed calls, `RLIMIT_DATA` |
| others | refused with a message |

## Decisions

- Not an AppContainer on Windows: programs that load `user32.dll` do not start in one here (session 0), and `ngspice.dll` imports it, so it could not be proven.
- Only `kelvin.sim.run`, `sim.run`, `sim.signals` and `sim.trace` open. The other `sim.*` queries stay refused.
- The level stays `all`.
- An agent's script and a plugin that an agent starts use the worker too. In 0.2.2 `kelvin.sim.run` in an attached script ran ngspice inside the editor without a lock.
- A run ends when its agent disconnects.
- No entry in `docs/deviations.md`: a simulation that the user starts is as before.

- The app talks to the worker on a separate thread, so a cancel never waits for another program that inherited the pipe (seen: 14 s instead of 4 s on Windows).
- `contract_an_unlocked_program_gets_no_request` was removed: it passed with every protection removed. The proof is checked by hand with `break.py proof` (below).

## Known limits

- A hard link inside the project to a file outside is read as a project file.
- Models that open files while the circuit runs (`filesource`, `d_source`) do not work for an attached agent.
- Path variables that the user made in Configure Paths are not readable folders.
- macOS has no hard memory limit for one process: the app stops the worker within 20 ms of a reading above the limit.
- `quit` inside a circuit ends that run without a result.
- The worker gets each sheet as Kelvin would save it. For a sheet that an older KiCad wrote, the parts come in another order until it is saved, so the reply lists them in another order, and a self-starting oscillator (KiCad's `royer` demo) starts with other rounding noise.
- The first run of a new `kelvin` program on Windows took 18.7 s once, right after a build; later runs take 0.2 s.
- A connect or listen attempt on Windows ends the worker, because Winsock cannot start in it. Nothing connected.

## Evidence

Logs: `~/kelvin-build/023/attach-sim/`.

| What | Result | Log |
| --- | --- | --- |
| Live: real `kelvin-app` (no window) and `kelvin mcp --attach`, divider 4 V over 1k and 3k | 3 V, 1 mA (hand: 3 V, 1 mA) | `broken-lock.txt` of 01:41, `live1.txt` |
| Live: RC low-pass 1k, 159.155n | half power at 1000.1 Hz (hand: 1000 Hz) | same |
| Live: `shell echo x > file` in the circuit | no file | same |
| KiCad's 18 simulation demos, attached and locked against unattached and unlocked, Windows | 15 byte-identical; `ibis` and `royer` byte-identical after a save (part order); `q17` cannot be simulated on both routes, with the same errors in a random order | `parity2.txt` to `parity5.txt` |
| Linux (WSL): worker tests | 8 of 8, before the pipe and IBIS commits | `linux1.txt` |
| macOS (Mac mini): the worker's own source files in a small harness with KiCad's ngspice, not the whole Kelvin build (3.5 GB free there) | all probes refused; divider 3.0; low-pass 0.70710665; 14 checks fail without the lock | `mini*.txt` |

Protections removed, each on a build of its own (`break.py <set>` in the PC checkout):

| Set | Removed | Failed as it must |
| --- | --- | --- |
| `lock` | token, integrity, process limit, clean environment, answer limit, cancel, gate | 7 of 9 worker tests; the worker read `win.ini`, wrote files and started programs |
| `memory` | memory limit, exchange thread | 3 tests |
| `proof` | the lock does nothing and reports success | each run refused: "files stayed open to it" |
| `gate` | links, home folder, sizes, include depth and size | 3 gate tests, 1 include test |
| `app` | `confine_simulation`, the `ngspice` refusal, `stop_running`, `.end` of an include | 3 app tests, 1 include test; the circuit wrote its files, which 0.2.2 also lets it do |

## Note for the orchestrator

Unlocked IBIS runs on the PC use the user's own cache folder (`%LOCALAPPDATA%/KiCad/10.0/ibis`): the seats do not set `KICAD_CACHE_HOME`. My comparison runs before 02:45 on 2026-12-23 emptied and wrote its throwaway `.cache` files, as KiCad does at each IBIS netlist. The scripts now set a private cache.
