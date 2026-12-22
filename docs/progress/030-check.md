# 030-check: the datasheet check

Branch `030-check`, from local `main` at a6b2551f55. Evidence: `~/kelvin-build/030/check/`. Nothing is merged, pushed or released.

## What exists

| Piece | Where |
| --- | --- |
| Parts list, checked findings, datasheet folder | `crates/engine/src/datasheet_check/` |
| Agent calls `kelvin.check.design`, `report`, `findings`, `datasheets` | `crates/plugins/src/check.rs` |
| `kelvin check parts\|findings\|allow\|dismiss PROJECT` | `crates/ax/src/check.rs` |
| "Chips" tab in Checks | `crates/app/src/shell/checks/datasheets.rs` |

A finding is a pin of the existing review sidecar (`<project>.kelvin-review.json`) with a `finding` field. Datasheets are in `.kelvin/datasheets/` with `index.json` (address and SHA-256).

## REPORT 1: steps 1 to 4 (2026-12-22)

### Step 1: the parts list

No existing query gave every part and net in one go (`find` answers one kind, in pages), so `datasheet_check` reuses the netlist exporter and reader that ERC uses, in the format of the trial's `design.txt`.

`kelvin check parts` against `kicad-cli sch export netlist` (KiCad 10.0.8), `step1-parts-vs-kicad.txt`:

| Project | Parts, ours / KiCad | Parts that differ | Nets with same name and pins | Pins | Bytes of the list |
| --- | --- | --- | --- | --- | --- |
| pic_programmer | 63 / 63 | 0 | 111 / 111 | 236 | 11,255 |
| complex_hierarchy | 68 / 68 | 0 | 53 / 53 | 165 | 7,875 |
| video | 189 / 189 | 0 | 588 / 588 | 2,033 | 68,770 |
| stickhub | 94 / 94 | 0 | 47 / 47 | 266 | 16,838 |
| kit-dev-coldfire-xilinx_5213 | 160 / 160 | 0 | 278 / 278 | 803 | 31,893 |

Compared: reference, value, footprint name, and the set of (part, pin) on each net. Not compared with KiCad: fields, pin names, pin types, the not-fitted flag. A board with no schematic is read from its footprints; that path has unit tests only.

### Steps 2 to 4: on pic_programmer, from the command line

`step4-cli.txt` has the whole run. What it shows:

- `kelvin.check.datasheets({urls})` before permission: refused, "the user has not allowed datasheet downloads for this project; the sites asked are www.ti.com".
- After `kelvin check allow`: two PDFs downloaded (run with `KELVIN_OFFLINE=0`):
  - https://www.ti.com/lit/ds/symlink/lm317.pdf, SHA-256 `1646fb2e4f8cf8c2cbd93aaf22edad368571619ad062476deca8ee29f95c65d3`
  - https://www.ti.com/lit/ds/symlink/lm340.pdf, SHA-256 `49391342cf3b05f89ae94607257ef03f678ae9f1a3bdd388252adb8b00da043d`
  - A wrong address (`lm7805.pdf`) was reported: "the site answered HTTP 404".
- A report whose quote is on the named page: `proven: true`. A report whose quote is not: `proven: false`, "the quoted words are not on page 17 of the datasheet". A report naming pin `U3.9`: refused, "there is no pin "U3.9" in the design".
- `kelvin check findings` shows both; `kelvin check dismiss 2 "..."` marks the second as dismissed with the reason.

The two findings are invented to show the mechanism. They are not faults of the board.

### Decisions and limits

- A report is written at once, also in a preview run of `do`: it is a note, not a design edit. A download in a preview run also stays. The `do` reply then still says "nothing was written", which is about the design.
- Only the user can allow downloads or dismiss (app or `kelvin check`); scripts cannot. An agent can still remove or resolve the review pin itself with the older `vcs.pin_remove` / resolve commands.
- One finding per set of (parts, pins). A second, different problem on the pins of a dismissed finding is not shown until the circuit around them changes.
- "Out of date": a fingerprint of the parts, their pins and the nets on them. On a net with more than 12 pins only its name and its power outputs count, so a change far off on ground does not age every finding.
- A redirect to another host during a download is followed and that host is not listed. Private and numeric addresses are refused before the request, not after a redirect.
- The in-app agent has no web search. It finds a datasheet from the part's `Datasheet` field or from what it knows. A PDF that the user drops in `.kelvin/datasheets/` can be read by name but is not in the `datasheets()` list.

## REPORT 2: steps 5 and 6, the button (2026-12-22)

Checks has a fourth tab, "Chips" (shown when AI features are on), with one button, "Check datasheets". The tab is not called "Datasheets" because four equal segments leave about 72 pt each and that word was cut to "Datash…".

The button sends the agent the fixed instructions in `datasheet_check::PROMPT` through the same path as the chat bar. Findings appear while it runs, Stop ends it, selecting one moves to the pin on the board or the schematic and shows why, the fix, the datasheet file, page and quote. Dismissing asks for a reason and stays.

Snapshots, scenes `checks-datasheets-*` on a temporary copy of pic_programmer, 1440x900 at scale 2, in `~/kelvin-build/030/check/snaps/`. The findings in them are invented.

| File | Judged |
| --- | --- |
| `no-agent.png` | One sentence, "Connect…" and "Look again". No check button. |
| `ready.png` | The button and one sentence saying that the agent reads the design and datasheets and that it takes a few minutes. |
| `running.png` | "Checking... 1 finding so far.", the finding, Stop. |
| `findings.png` | Three findings, the selected one with why, fix, datasheet page and quote; markers on the pins; board dimmed around U3. |
| `unproven.png` | Orange diamond, "Not proven", and the reason in words. |
| `stale.png` | "Out of date" and "Run the check again." |
| `nothing.png` | "The agent reported no problems. That does not mean the board is correct." |

Faults left: "Open datasheet" and "Dismiss…" are stacked text buttons, indented from the text above. Markers show only while the tab is open.

Not tried: a run with a real AI agent (the test uses `tools/agentbar/stand-in-agent.py`), a live click through the running app, the schematic view in a snapshot, dark theme. Stills cannot show motion. "Open datasheet" opens the file in the system viewer, not at the page.

## Tests

Engine `datasheet_check`: 8 tests. App `checks::datasheets`: 2 tests, plus one in `agentbar` that runs the check with the stand-in agent. Each was run with the behaviour it names broken and failed, then passed restored. Two of the engine tests did not fail at first (folder escape, paging) and were rewritten.

## Step 7: the trial's 20 cases extended to 50 (2026-12-22)

- Blind copies: `~/kelvin-build/030/check-50/`, `B01` to `B20` copied from the trial, `B21` to `B50` new, in random order. Each has the design before the fix, `netlist.xml` (exported by `kicad-cli`) and `WHERE.txt`. Title blocks removed, main files renamed to `board.*`, no absolute paths.
- Key, apart: `~/kelvin-build/030/check-50-key/` (`key.tsv` with the maintainers' own words, `notes.txt`, `rejected.txt`, `cases.json`).
- 30 new cases from 25 repositories, at most 2 from one. 28 of the 30 are from repositories with under 100 stars (the other two are the same 676-star instrument project). All maintainer words are commit messages of the fix.
- Not run through any reader.
- Limits: some fixes sit in larger revision commits, and a few messages describe a robustness change (pull-ups made stronger, a resistor rated for more current) more than a fault. Legacy schematics were converted by the trial's script; 5 of them differ from their own board file on a few nets (`notes.txt`), 1 has no board to compare.
- Rejected candidates are listed in `rejected.txt`: 8 had no symbol library to convert from, 1 changed no connection, the rest were Eagle files, layout only, too broad or not a fix.
- Disk: 202 MB of blind copies and 79 MB of shallow repository copies; conversion output deleted.

Sources (git, shallow and blob-filtered; the commit hash pins the content). Licence as GitHub reports it; nothing downloaded is in this repository.

| Repository | Licence | Fix commits |
| --- | --- | --- |
| https://github.com/4ms/pcb-SCMv3 | none stated | af82433f00c5 |
| https://github.com/akaFunk/BlinkyBar | CC-BY-4.0 | 1e802fafe7be |
| https://github.com/arxwtf/2023_PiezoPreamp2 | MIT | 4cf047c486aa |
| https://github.com/cardonabits/haxo-hw | NOASSERTION | e3e813708b9a, 28a57dc0c2ac |
| https://github.com/coderkalyan/picofusion_h20 | none stated | b42ba5bba905 |
| https://github.com/cracked-machine/CommonSlotPSU_TouchScreenController_HW | none stated | a4e6abd46eab, 7ef6caf9fd9e |
| https://github.com/davidday99/6502-sbc | none stated | 3cf47c303aab |
| https://github.com/evanorsouw/panelclock | MIT | a36cc54d56ef, cce1276c39e6 |
| https://github.com/fallberg/MySensorsNode | NOASSERTION | 0c326c48fd02 |
| https://github.com/ihartwig/rpi-labio | CC-BY-SA-4.0 | a154e5806cac, a0931c4e5d54 |
| https://github.com/jamwaffles/optiplower | none stated | 0578d6189b0d |
| https://github.com/jkent/esp32-caliper | MIT | 5312a4c860b0 |
| https://github.com/JohSchneider/piboy-zero | MIT | c74c2cbc4a65, 389d705791f5 |
| https://github.com/lhr-solar/MPPT | MIT | 72677e98df02 |
| https://github.com/little-red-rover/little-red-rover | none stated | 58993b3fd479 |
| https://github.com/madworm/YauDL | none stated | f8b3960d375b |
| https://github.com/OpenHydroponic/rootmaster | CERN-OHL-W-2.0 | dd1345e79f84 |
| https://github.com/pwzj/ohdsp | NOASSERTION | 5cc14dd91c78 |
| https://github.com/QuantumManiac/qboard | GPL-3.0 | a4cd858a8bce |
| https://github.com/Schenktronics/ST03-attenuverter | NOASSERTION | 940e679a9947 |
| https://github.com/SeraphimlabsLLC/Crystal | AGPL-3.0 | e8c4f8813faa |
| https://github.com/shannon-greenlight/bonkulator | GPL-3.0 | fdadaefa27eb |
| https://github.com/stanford-ssi/samwise-avionics | none stated | fa255d29ec49 |
| https://github.com/Swyter/psdaptwor | CERN-OHL-S-2.0 | adc3acd4d069 |
| https://github.com/TU-Darmstadt-APQ/PDH_photodiode | NOASSERTION | 96b3582b5bca |

## Gates on the final code (2026-12-22, `~/kelvin-build/030/check/gates.txt`)

- `cargo check --workspace --all-targets`: finished. Size check: 0 over.
- `xtask comments`, `dead-pub`, `dup-fn`, `swallow`, `test-bar`, `file-size`, `theme-check`: 0 problems each. `agent-text`: ok, `tools/list` 3447 B.
- Tests: engine `datasheet_check` 8 passed; app `datasheet` and `agentbar` 38 passed, 3 ignored; `kelvin-ax` 297 passed, 1 ignored; `kelvin-plugins` 464 passed, 1 ignored; `kelvin-cli` 144 passed, 7 ignored, and its integration tests passed.
- Once, in an earlier run, the `kelvin-ax` test program ended with `STATUS_HEAP_CORRUPTION` (0xc0000374). Four later runs passed. The cause is not known.

## Left

- The orchestrator's two comparisons: against `kicad-happy` (step 4) and the blind run on the 50 cases (step 7).
- A run with a real AI agent. Only the stand-in agent has run the button.
