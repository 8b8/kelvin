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

## Known limits

- A hard link inside the project to a file outside is read as a project file.
- Models that open files while the circuit runs (`filesource`, `d_source`) do not work for an attached agent.
- Path variables that the user made in Configure Paths are not readable folders.
- macOS has no hard memory limit for one process: the app stops the worker within 20 ms of a reading above the limit.
- `quit` inside a circuit ends that run without a result.
