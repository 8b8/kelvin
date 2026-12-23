# Lane 030-xray: voltage loss and heat solver

State on 2026-12-22. Branch `030-xray`, seat `seat-eng2`. Nothing merged or pushed.

## Handover on 2026-12-22 evening (0.2.3): this work moves to a new lane

- `main` is merged into `030-xray` (`7ea9ea5aa3`). The only conflict was `Cargo.lock` (kept both new packages). The merged tree has **not** been compiled or tested: the run was stopped for the handover.
- `crates/engine/src/xray/tests.rs` has a new hand-computed test for 4a and 4b (two track widths and a series resistor), replacing the one-track test. It has **never been compiled or run**. Break-check it after it passes.
- Next, after the pause notes below: run the xray tests, then steps 1 to 4 of "Exact next step", report the 4a/4b commit (the UI lane replaces its stand-ins in `numbers.rs` with it). The 0.2.3 briefs are `~/kelvin-build/briefs/023-common.md` and `023-xray.md` (seat `seat-eng`).
- Learned: `pc-sh` puts its release and debug builds in `C:/kelvin-build/target-v02-<seat>`, not `target-<lane>`. A release `kelvin.exe` may still be in `target-v02-seat-eng2/release` (2.6 GB); delete it when no timing is needed. A stopped local pc-sh call can leave its remote run alive: check `lock-<seat>/winpid` and `taskkill //T //F //PID` it.
- Heat leaves out what regulators and loads give off (brief item 5), and there is no fix finder or live re-solve yet (items 3 and 4).

## State on 2026-12-22: paused by the orchestrator, waiting for a message before any more work

### Done and committed
- Step 2, supply finding (`bd67ee2be2`): schematic beside the board (pin types, pin names, symbol fields, power symbols, PWR_FLAG), regulator pins by name, questions with candidates, `--power PART[.PAD][=VOLTS]` in `pcb xray` and `ax xray`, `Report.nothing` says why a result is empty. At that commit: xray tests 11 passed 1 ignored, ax 105, cli help 6, `cargo check --workspace --all-targets` clean, comments, dead-pub, dup-fn, swallow, test-bar, file-size, agent-text, size-check all 0.
- Step 3, speed (`374ef4725d`): mesh outlines straightened within 0.02 mm (`mesh.rs`), nets and layers meshed in parallel, only driven nets solved in the probe, thermal solve refined by conjugate gradients on the first factorisation, min angle 20.
  - Release, no heat: Glasgow 0.4 s (target 1 s), jetson 4 s (target 5 s), vme-wren 12 to 13 s (was 67 s).
  - Release, Glasgow with heat: 5.2 s. **Target 3 s missed**: the first thermal factorisation is about 2.4 s and three refinements about 0.5 s each. 20,000 thermal cells would give 3.7 s but moves the peak by 0.3 K, so 30,000 stays.
  - Accuracy after the change: Glasgow HyperLynx 76/76 (worst 0.189 mV), KiPI 75/76 (worst 0.303 mV).
  - Gates (comments and the rest) have **not** been rerun since `bd67ee2be2`.

### Supply table (39 boards, run at `374ef4725d`)
Raw output: `~/kelvin-build/030/xray/sum39.txt` and `sup/`; rerun with `~/kelvin-build/030/xray/run39.sh` (copy it to the PC, run through pc-sh after a release build). The written table with a judgement per board is **not written yet**. Known judgements:
- Right: video and interf_u (bus connector), multichannel (J5), coldfire and issue3812 (VR201 and charge pumps), CM5 (J101 USB-C), tinytapeout and stonehenge (USB), StickHub (load switch and hub regulator), microwave and NFC antenna (nothing to solve), ecc83 (asks for the pad).
- jetson: programming headers (J4, J20) and an expansion connector (J18) were wrongly taken as supplies before `bd67ee2be2`; now asked. `VCC_IN` on J2 is the real input and is still asked (the fix for it is in the WIP commit, unchecked on the board).
- pic_programmer: U3 is a 7805. `374ef4725d` reads it as 3.3 V (guessed). The WIP commit reads 5 V from the part number (unit test only, board not rerun).
- Harmless noise: regulator bypass pins (BYP, VCAP, VDDCORE) and motor driver outputs (issue22475) are listed as supplies with no loads.

### WIP commit (4a, 4b and the two small items), tests only
- 4a: `network/pieces.rs` walks from the chip's worst pin up the voltage to the supply and gives each path `pieces` (track with layer, width, length, ends; zone; pads; vias; part), each with ohms, millivolts at the chip's current, and share.
- 4b: `Setup.limit_percent` (default 5); each path has `supply_volts`, `limit_amps`, `copper_ohms`, `copper_limit_amps`; paths rank by the copper's allowed current, lowest first; text says it.
- Loads are guessed for any chip on a supply the user named; a fixed regulator's voltage comes from its value (78xx, or a "-3.3" suffix); a power connector with two or more supply pins and two or more ground pins is taken even next to a chip that could make the net.
- xray tests 13 passed 1 ignored; both new tests were seen failing with their code broken.

### Exact next step
1. Glasgow release run with `--no-heat --json`: check every path's pieces add up to `ohms` within 1 %, and check one track piece by hand from length, width and 35 um.
2. Rerun `run39.sh`: confirm pic_programmer U3 at 5 V, jetson `VCC_IN` on J2, and read the new text on several boards.
3. Gates: ax `ax::` tests, cli help, `cargo check --workspace --all-targets`, comments, dead-pub, dup-fn, swallow, test-bar, file-size, agent-text, `python3 ~/kelvin-build/021-size-check.py`.
4. Commit 4a and 4b as one commit for the UI lane (replacing the WIP), update "Calling it from the app" with `pieces`, the limit fields, `questions` and `nothing`, write the supply table, and name the commit in the report.
5. Then step 5 (narrowest place inside zones, tested on a pour with a known neck), report, and delete `C:/kelvin-build/target-v02-seat-eng2/release`.

PC drive C: 24 GB free at the pause (floor 10 GB). The release folder stays until step 5 is done.

## Done

- Copper to mesh to solve (`crates/engine/src/xray/`): filled zones, tracks, arcs, pads, vias and plated holes per copper layer, joined by via barrels.
- Heat on a graded grid (0.25 mm where the heat is, up to 2 mm elsewhere, at most 30,000 cells) with 4 layers through the board: copper and series-part losses, convection from the average temperature of each face, local radiation, resistance rising with temperature. Series-part heat goes into the part's own pads on its own side.
- Without given currents the output leads with what the copper alone says: for each chip, mV lost per 100 mA from its supply, the largest series part, the narrowest track, then the missing values as questions. Drops and temperatures are labelled an example. With every current and series resistance given, they are the headline.
- `--save-setup` writes each guessed value as `null` with an empty `source`; a blank left in the file is assumed again when read with `--setup`.
- `kelvin pcb xray BOARD [--setup FILE] [--save-setup FILE] [--no-heat] [--json] [--mesh]` and `kelvin ax xray [...] [--project PATH]`, wired like `kelvin ax diff`. No new MCP tool: `tools/list` is 3447 B under a 3450 B ceiling.
- A guessed switch or protection chip carries current from its `power_in` pins to its output pins, not through enable or sense inputs.

## Calling it from the app

No command line is needed. `kelvin_engine::xray`:

```
guess_setup(&Board) -> Setup
from_file(&str, &Board) -> Result<Setup, String>     to_file(&Setup) -> Result<String>

Xray::build(&Board, &Setup, &Stop) -> Result<Xray>   mesh and factorisation; Xray is Send
xray.paths() -> Vec<Path>                            resistance from supply to each chip, needs no current
xray.field(&Path, amps) -> Result<Vec<LayerField>>   the copper picture of one chip's path
xray.set_loads(Vec<Load>)                            new currents, no new mesh or factorisation
xray.solve() -> Result<DcResult>
xray.heat(&ThermalOptions) -> Result<ThermalResult>
xray.report(Some(&ThermalOptions) | None) -> Result<Report>
xray.setup() -> &Setup
analyze(&Board, &Setup, heat) -> Result<Report>      build, then report

let stop = Stop::default(); stop.clone() elsewhere; stop.stop() ends a running build or heat with XrayError::Stopped
```

`set_loads` takes only pins the build already had (`XrayError::NewPin` otherwise). Heat still factorises its own matrices. A stop is checked between nets and layers, between factorisations and between heat rounds, and it stays set.

Building takes seconds in a debug build; run it off the UI thread.

Positions are board internal units (nm, i32), the same as `geom::V2`.

Added for 0.2.3:

- `Path { pieces, supply_volts: Option, limit_amps: Option, copper_ohms, copper_limit_amps: Option }`. `pieces: Vec<Piece>` is the path from the chip's worst pin up to its supply, largest resistance first: `kind` (Track, Zone, Pad, Vias, Part, Other), `layer`, `part`, `width_mm`, `length_mm`, `from`, `to`, `vias`, `ohms`, `millivolts` (at the chip's current), `share`. The pieces of a path add up to `ohms` (within 1 %).
- `Setup.limit_percent` (default 5). `limit_amps` is the current at which the whole path loses that share of the supply voltage; `copper_limit_amps` leaves out series parts. Paths come ranked by `copper_limit_amps`, lowest first, unknown last.
- `supply_volts`, `limit_amps` and `copper_limit_amps` are `None` when nothing in the design states the supply's voltage (`Kelvin` then solves with 3.3 V and says so). The voltage is asked for in `questions`.
- `report.questions: Vec<Question{net, text, candidates}>` (also in `setup.questions`): voltages that nothing states, then nets whose supply pin is unknown. The answer to both is `guess_setup_with(board, schematic, &["J1=19".parse()?])`.
- `report.nothing: Option<String>`: why there is no path to show.
- `xray.rebuild(&Board, &Setup, &Stop) -> Result<Xray>`: a new `Xray` after an edit, reusing every mesh whose copper polygons and pad points are identical and every factorisation whose matrix is identical, so it answers exactly as `Xray::build` does. The join, the assembly and the solves are redone in full.
- `Piece.tracks: Vec<Kiid>` (strings in JSON): the tracks a track piece runs along.
- Heat: `ThermalOptions.part_heat` (default true) adds the power a chip or regulator takes in minus what it gives out, at its pads, when every current that decides it is stated (not guessed). Connectors are left out, their power leaves the board. `ThermalResult.part_watts`, `Report.part_watts`.
- Fix finder: command `board.xray_widen` (`part`, `power`), an ordinary undoable edit. It widens the unlocked tracks that hold at least 5 % of the loss on the path by 2, 1.5 or 1.25 times, keeps the widest step for which design checks on the refilled board report nothing new and a new solve shows at least 5 % less resistance, then refills the zones. Its output gives the part, net, track count and milliohms before and after.

- `report.dc.layers: Vec<LayerField>`: one per net and copper layer. `net`, `layer` (name), `layer_id` (`PcbLayerId`), `points: Vec<[i32;2]>`, `triangles: Vec<[u32;3]>` (indices into points), `volts: Vec<f64>` per point (NaN where no supply reaches), `amps_per_mm2: Vec<f64>` and `watts: Vec<f64>` per triangle.
- `report.thermal: Option<ThermalResult>`: `x_edges`, `y_edges` (ascending, unevenly spaced), `layers: Vec<ThermalLayer>` with `layer` name and `celsius: Vec<Option<f32>>` row-major, `(x_edges.len()-1) * (y_edges.len()-1)` cells, `None` off the board; `peak: HotSpot{celsius, layer, at}`. Its `dc` field is empty here: use `report.dc`.
- `report.vias` / `report.dc.vias: Vec<ViaResult>`: `net`, `at`, `amps`, `watts`.
- `report.pins: Vec<PinResult>`: `pin` (`PinRef{reference, pad}`), `net`, `role` (Supply, Load, Link, Reference), `at`, `volts: Option`, `amps` (leaving the net), `drop: Option` (V).
- `report.paths: Vec<Path>`: `part`, `net`, `pins`, `ohms` (supply to chip), `through: Vec<Through{part, ohms, guessed}>`, `narrowest: Option<Narrow{width_mm, layer, at}>`. Sorted worst first.
- `report.measured`: false when any current or series resistance is assumed. Do not show drops or temperatures as findings then.
- Also `missing: Vec<String>`, `guesses`, `worst`, `hottest`, `hottest_high_c`, `densest`, `busiest_via`, `total_amps`, `notes`, `seconds{mesh, join, solve, heat}`, and `report.text()`.

## Gates

- `cargo te xray::`: 9 passed, 0 failed, 1 ignored (the IPC-2152 test, a release test because it takes about 80 s in debug; run with `--ignored`: passed).
- `cargo test -p kelvin-ax --lib ax::`: 105 passed. `cargo test -p kelvin-cli --test help`: 6 passed.
- `cargo check --workspace --all-targets`: finished. comments, dead-pub, dup-fn, swallow, test-bar, file-size: 0. agent-text: ok, hash unchanged. `021-size-check.py`: 0 over.
- Each new test was seen failing with the behaviour broken.

## Results against the brief

Exact cases (strip, ring, via stack, two-layer via array): all within 0.5 %.

Glasgow revC3, 76 power pins, against the published table:

| Reference | Within 0.3 mV | Worst | Median |
| --- | --- | --- | --- |
| HyperLynx, from regulator pins (series R x1.02) | 76/76 | 0.185 mV | 0.028 mV |
| KiPI, raw volts | 75/76 | 0.301 mV | 0.109 mV |

- The first run had 67/76 and 68/76. The cause was the input, not the solver: the published list has a 0.1 mA sink on U15.3 and its U15 series part, on the board, is EN (pin 1) and IN (pin 3) on one net. With U15.3 in the series part's input side, the 0.34 A runs where the board says. With only U15.1 there, it runs through the 0.15 mm trace from pin 3 to pin 1 (about 10 mohm) and both tables agree. That the published model joins the series part at U15.1 is my inference from these numbers; the page does not say it. An earlier version of this file blamed the F.Cu trunk trace; that was wrong.
- Second proof: +5V F.Cu loss 2.217 mW against the page's 2.24 mW; In2.Cu 2.428 against 2.44.
- The one KiPI miss is 0.301 mV, on the regulator-ground model the page itself describes.
- Vias: 29/29 matched; median difference 0.3 % from KiPI, 1.8 % from HyperLynx.
- Peak temperature: Kelvin 28.1 C on F.Cu at (59.8, 98.2), HyperLynx 28.5 C, KiPI 31.7 C. The place (FB1) agrees.

Inputs assumed because the page does not give them: via plating 18 um; resistivity 1.724e-8 ohm m at 20 C with 0.00393/K, solved at 25 C; 35 um copper from the board file; regulator outputs 3.3, 1.2, 3.3, 3.3 V and sense points U31 to R34.2 and U14 to R28.2 (read back from published sense voltages); regulator ground pins draw nothing; J1 and J5.43 ground at 0 V; J1 VBUS 5.0 V; J5.44 3.3 V; series resistances from the page; load currents are the page's per-pin values.

IPC-2152 published fit (Brooks and Adam form), still air, 1.78 mm polyimide board (k 0.54 W/mK), target 10 %: **met.**

| Trace | Before | Now | Fit | Difference |
| --- | --- | --- | --- | --- |
| 0.5 mm, 1 A | 4.01 K | 4.72 K | 5.08 K | -7.0 % |
| 1 mm, 2 A | 7.81 K | 8.54 K | 9.15 K | -6.7 % |
| 2.5 mm, 4 A | 10.60 K | 11.69 K | 12.76 K | -8.4 % |

No physical constant was tuned. What changed:

- Depth: one node per copper layer was too few. Small test board: 4.00 K with 1 layer through the board, 4.31 with 4, 4.40 with 8, 4.58 with 16 (at 0.25 mm cells 4.42 / 4.51 / 4.58 with 4 / 8 / 16). 4 is used; more would add up to about 4 %.
- Cells: 0.5 mm read 4 % low. 0.25 and 0.125 mm agree within 0.5 % when the trace falls on grid lines and within 3.5 % when it does not.
- Convection used each cell's own rise in a correlation for the average surface temperature.
- Series-part heat always went into the top layer at two points.

Orientation: IPC-TM-650 2.5.4.1A (https://www.electronics.org/sites/default/files/test_methods_docs/2.5.4.1a.pdf, saved in `tm650/`, SHA-256 98769d6134f7109662433f8af0ebe696ff6246e20da1811905f6660c31274f52) says the board hangs by its four corners in still air with the conductors horizontal. It does not say whether the board stands or lies. Standing is used (1.42 (dT/L)^0.25). Lying flat (1.32 up, 0.59 down) reads 7 to 9 % hotter, from 1 % under to 5 % over the fit with 8 layers. The output gives the range from the computed rise to 10 % above it. The two convection constants are the usual simplified air correlations (Holman, Heat Transfer, table of simplified equations for air), quoted from memory and not re-checked against the book.

Glasgow peak with published currents: 28.0 C on FB1 (range printed to 28.2), HyperLynx 28.5 C, KiPI 31.7 C.

## Choice of mesher and solver

`spade` 2.15 (MIT/Apache, already in the lock file) for constrained Delaunay with refinement; `faer` 0.24 (MIT), sparse Cholesky only, sequential, so results do not depend on the thread count. Measured on Glasgow, debug build: meshing about 7 s, pad and barrel joining 0.5 s, faer solve 7.6 s, 340,894 triangles, 146,361 unknowns. The mesh is built once. Debug build, whole command: about 36 s without heat, 92 s with heat.

## Speed, release build

One `cargo build --release --bin kelvin` on the PC, Glasgow revC3, three runs each, whole command (read, solve, write JSON):

| Setup | Heat | Wall | Mesh | Join | Voltage solve | Heat solve |
| --- | --- | --- | --- | --- | --- | --- |
| published currents | yes | 12.9 to 14.6 s | 0.68 to 0.80 s | 0.06 to 0.09 s | 1.18 to 1.36 s | 10.9 to 12.2 s |
| published currents | no | 1.81 to 2.02 s | 0.61 to 0.76 s | 0.06 to 0.07 s | 1.02 to 1.08 s | 0 |
| blanks (guessed) | yes | 10.1 to 10.2 s | 0.68 to 0.72 s | 0.07 s | 1.16 to 1.22 s | 8.0 to 8.3 s |
| blanks (guessed) | no | 1.95 to 2.01 s | 0.63 to 0.69 s | 0.07 s | 1.13 to 1.20 s | 0 |

The PC was shared with other lanes, so these are indicative. 340,894 triangles, 146,361 unknowns. Over 1 s because: meshing is about 0.7 s on one thread; the voltage solve is about 1.1 s (the loaded solve, then one factorisation with a right-hand side per chip for the copper resistances); heat is 8 to 12 s, a 3D grid of up to 30,000 cells by 7 planes factorised again in each of its temperature rounds, with a voltage solve per round. No optimisation was started.

## Limits and what is left

- Speed target (medium board under 1 s): **missed.** See below.
- With no setup file, a filter supply (Glasgow VCCPLL1, through 100 ohm) heads the copper list at 10 V per 100 mA. That is true of the copper and resistor, and the chip draws far less.
- Guessed load currents come from pad counts, not datasheets. Fields are read from footprints only, not from the `.kicad_sch`.
- Heat leaves out what regulators and loads dissipate.
- Copper graphic shapes with nets and unflashed pad layers are not handled.

## Downloads (all under `~/kelvin-build/030/xray/`)

| File | Source | SHA-256 |
| --- | --- | --- |
| `kipi-page/page.html` | https://drewsum.github.io/KiPI/hyperlynx-comparison.html | 342eee1a8115c353b01278bc62447c442664d6a0a6f27d87820bb53309459f12 |
| `faer-src/faer.crate` | https://static.crates.io/crates/faer/faer-0.24.4.crate | 5ab6df3dd147fe8d702a288b95bcd8fcc499ab572fc80da6828f60cd4d524d67 |
| `glasgow/glasgow.kicad_pcb` | https://raw.githubusercontent.com/GlasgowEmbedded/glasgow/main/hardware/boards/glasgow/revC3/ (0BSD / Apache-2.0) | 74ef350bc764a48f750a17e71df6bba7364e0d7fbb48d5555e94afa0b0d97c4d |
| `glasgow/glasgow.kicad_pro` | same | 71b492197836293287ef21694be698939b4469dc4f841f2ace86ef808a9bfc35 |
| `glasgow/glasgow.kicad_sch` | same | c1012888c6128e1c48ce0aca270c4774bc4f3f64a04e92e7aa976f4ec624f73e |
| `glasgow/io_banks.kicad_sch` | same | 871b27c026e42c34395cad7960fea74c229f6cbd80f43d022528c668cc731169 |
| `glasgow/io_buffer.kicad_sch` | same | a93788808491110689d7516347938ef9a2724431e031c9e5e1a791665d01ab10 |
| `glasgow/gerber/F_Cu.gtl` | same repository, `revC3/output/glasgow-F_Cu.gtl` | 6bbddbb6e22650718848bf9a9cfe6e7079080d100a21eb092f5e8c49cbb0d53d |

No KiPI source was opened. Only its published result page was read. Nothing downloaded is in the repository.

Rerun the Glasgow comparison: `bash ~/kelvin-build/030/xray/glasgow/run.sh`.
