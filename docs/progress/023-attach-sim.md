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

In 0.2.2 `kelvin.sim.run` in an attached script ran ngspice inside the editor. It needed level `all` (the manual: "open programs"); the default level, `project`, does not allow it.

## Review 1 (`~/kelvin-build/023/attach-review/review-1.md`, of aee1e4109d): what changed

1. **Hard links.** The exception is gone. The gate counts the names of the opened file and refuses every count but 1, and a count that it cannot read. The reply names the file and says to put a separate copy in its place. `contract_the_gate_gives_a_file_with_one_name_and_refuses_one_with_two`.
2. **Cancel and disconnect.** The app ends the worker process before it answers (`Running::drop` and `Child::stop` in `host.rs`, `spawn.rs`); only the wait and the removal of the folder go to a thread. A separate process holds the worker's handle and reports its end: `sim_worker_end.rs` for cancel and deadline, `contract_a_long_simulation_leaves_the_window_free_and_ends_with_its_agent` for cancel and disconnect with an unsaved edit (revision, dirty state, sheet text and the file on disk stay the same). The bound in the tests is 10 s.
3. **Limits.** One deadline counts from the start of the call, with the start of the process and the reply: `timeout` + 120 s, at most 300 s. `docs/ax/mcp.md` says the same, and says that macOS memory is read about 50 times a second and is not a hard limit.
4. **Timeout argument.** `apart.rs` reads the arguments with the parser of the ordinary query. `a_wrong_argument_gets_the_words_of_the_ordinary_query_and_a_timeout_stays_in_its_bounds` has missing, null, -1, 0, 1, 301, 1.5, "soon" and a list for all three queries.
5. **Comments.** `inp_stripcomments_line` of ngspice is ported into `includes.rs`. `contract_comments_on_include_and_lib_lines_read_as_ngspice_reads_them` runs each form in ngspice itself and in the inliner and compares. The reviewer's three-line file does not work in ngspice either: ngspice does not strip the comments of the first line of a file. From the second line on, both select the section.
6. **Order of errors.** The request is built and checked before the schematic is taken. `a_malformed_tuner_is_named_before_a_missing_schematic`.
7. **ngspice lock.** `ngSpice_LockRealloc` and `ngSpice_UnlockRealloc` are one pair (`realloc_locks`). Without the pair there is no live read.
8. **Linux.** See "Linux, base against head".

Found on the way: a cancel that came after an answer stopped the next call of the same agent (`forget_cancel`; `a_cancel_that_comes_after_the_answer_does_not_stop_the_next_call`).

## The areas that review 1 did not examine

| Area | What protects it | Shown by |
| --- | --- | --- |
| DLL resolution | `kelvin` starts by its full path in a new empty folder, without `PATH`; ngspice loads by its full path with its own folder as the search place | `contract_the_worker_loads_libraries_only_from_windows_kelvin_and_ngspice`, `contract_a_relative_path_entry_loads_no_library_from_the_working_folder` |
| Named objects | the token and the integrity level (Windows), `(deny default)` (macOS), the list of calls (Linux) | probe `share` in `contract_the_worker_reaches_no_file_no_process_and_no_network`: event, memory, pipe; POSIX and System V memory and semaphore |
| Path changed between check and read | the checks are on the opened handle: type, number of names, final path (Windows); each folder is opened below the last one without following links (Unix) | `contract_a_folder_that_turned_into_a_link_after_the_check_gives_nothing`, `contract_the_gate_does_not_follow_a_file_link_or_wait_on_a_pipe` |
| 8.3 names, device names, alternate streams | the final path must have the names that were asked for; `:` and an end in `.` or space are refused; only disk files | `contract_the_gate_refuses_streams_devices_and_short_names` |
| Archives (embedded files) | they are unpacked only in the worker, at most 1 GB for one file and inside its memory limit | `contract_an_embedded_archive_unpacks_inside_the_memory_limit_of_the_worker` |
| Messages of a hostile worker | a length limit before each read, a fixed order, JSON only, the gate for each path | `contract_a_worker_that_breaks_the_protocol_gets_no_file_and_gives_no_answer` |
| Other simulator commands and models | the lock: no spelling has a file or a program to reach | `contract_no_command_or_model_that_names_a_file_or_a_program_reaches_one` (33 forms), `contract_a_circuit_starts_no_program_and_touches_no_file` |
| Route: nested plugins | `Session::attached` and `run_session` confine each plugin that an agent runs or tests | the `made-by-plugin` part of `contract_an_attached_agent_simulates_the_open_schematic_and_starts_no_program` |
| Route: export and netlist | the SPICE formats are refused for an agent (`crates/ax/src/cli/bounded.rs`, `ExportSchNetlist`); no export runs ngspice | the refused list in `crates/ax/src/cli/bounded_tests.rs` (`--format spice`) |
| Route: workbook and the nine other `sim.*` queries | `barred_query` refuses each query with the effect `RunsSimulator` that does not run in the worker | `contract_an_attached_agent_names_no_simulator_and_opens_no_other_simulation_route` walks the registry by three routes each |
| Route: simulator window | no tool of an agent opens or drives it; when the user runs it, ngspice runs in the app as in 0.2.2 | code only: `RunsSimulator` queries are its only calls that an agent could name, and they are refused (row above) |

## Known limits

- A model library with hard links is refused. Flatpak and Nix make such libraries: there the model must be copied into the project.
- Models that open files while the circuit runs (`filesource`, `d_source`) do not work for an attached agent.
- Path variables that the user made in Configure Paths are not readable folders.
- A `.lib` file that includes another file which holds the wanted section: the section is not found. `.incpslt` does not switch the way comments are read.
- macOS has no hard memory limit for one process: the app reads the worker's memory about 50 times a second.
- macOS lets the locked worker make an empty System V memory or semaphore name. It cannot attach or use one.
- `quit` inside a circuit ends that run without a result.
- The worker gets each sheet as Kelvin would save it. For a sheet that an older KiCad wrote, the parts come in another order until it is saved, so the reply lists them in another order, and a self-starting oscillator (KiCad's `royer` demo) starts with other rounding noise.
- The first run of a new `kelvin` program on Windows took 18.7 s once, right after a build; later runs take 0.2 s.
- A connect or listen attempt on Windows ends the worker, because Winsock cannot start in it. Nothing connected.
- When Kelvin itself ends within the moment after a cancel, the worker ends with it, but its scratch folder `kelvin-sim-*` (two empty files) can stay in the temporary folder. 62 of them stayed after the stress run of 30 app test processes.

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
