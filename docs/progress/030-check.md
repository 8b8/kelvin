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
- Only the user can allow downloads or dismiss (app or `kelvin check`); scripts cannot, and `vcs.pin_remove` and `vcs.pin_resolve` refuse a finding.
- "Out of date": a fingerprint of the parts, their pins and the nets on them. On a net with more than 12 pins only its name and its power outputs count, so a change far off on ground does not age every finding.
- A PDF that the user drops in `.kelvin/datasheets/` can be read by name but is not in the `datasheets()` list.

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

Fault left at that time, fixed in REPORT 3: the two buttons under a finding did not line up. Markers show only while the tab is open.

Not tried: a live click through the running app. Stills cannot show motion. "Open datasheet" opens the file in the system viewer, not at the page.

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

## REPORT 3: the orchestrator's review (2026-12-22)

| Item | Result |
| --- | --- |
| 1. Web search | On for a check, only after "Allow downloads". The consent text says that part numbers go to a search engine. The chat bar's arguments did not change. All three CLIs can be limited: Claude `--tools WebSearch`, Codex `web_search="cached"` (not offered on Windows), Droid `--only-tools MCP:kelvin,WebSearch`. Only Claude ran for real. |
| 2. Real agent | Done, below. |
| 3. Prompt | A step for serial links (TX/RX, RTS/CTS, MOSI/MISO, clock and data, pairs, bit order). Not fitted is read from the flag, the value or any field, and such a finding is marked. Two tool limits are now named (8 addresses, confidence 0 to 100). Not tuned on any of the 50 cases. |
| 4. Dismissed findings | A different problem on the same pins is listed; the dismissed one stays dismissed. |
| 5. Agents and findings | `vcs.pin_remove` and `vcs.pin_resolve` refuse a finding, from scripts, MCP, the CLI and the compare view. |
| 6. Redirects | Every hop is checked like the first address, resolved addresses that are not public are refused, and each new site is listed. |
| 7. `STATUS_HEAP_CORRUPTION` | Not reproduced in 100 runs of the `kelvin-ax` test program at a6b2551f55 and 100 on this branch. Cause unknown. One branch run failed for another reason, see below. |
| 8. Interface | "Open datasheet" and "Dismiss…" are one row of buttons aligned with the text. `checks-datasheets-schematic` is new. |

Snapshots judged: `findings.png`, `findings-dark.png`, `schematic.png`, `schematic-dark.png`, `ready-dark.png`. Buttons align; dark theme reads well; the schematic view selects the part and shows the marker. The schematic does not zoom in on the part.

"Open datasheet" opens the system viewer at page 1: the system's open call takes no page number.

### The real run

`datasheets::start`, the button's path, in a temporary `#[ignore]` test (`realrun/harness.diff`, not committed), headless on the PC, with the Claude Code login already there (model `claude-opus-5-6`, the user's default) on a copy of the `tiny_tapeout` demo. Web search and downloads allowed. Evidence: `~/kelvin-build/030/check/realrun/`.

| Run | Code | Time | Output tokens | Cache read / written | Findings, quote proven | Tool calls that failed |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | review items 1 to 6; downloads blocked by my harness (`KELVIN_OFFLINE`) | 111 s | 9,949 | 300k / 56k | 1, 0 | 2: more than 8 addresses; confidence 0.9 |
| 2 | the same, downloads on | 230 s | 13,030 | 554k / 65k | 1, 1 (from a university course mirror) | 4: datasheet over 600 pages; a PDF that broke the reader; confidence 0.95; a `do` argument |
| 3 | after the fixes | 147 s | 9,737 | 305k / 57k | 1, 1 (maker's design guide, page 12) | 0 |

Token counts leave out the agent's own web-search side calls. All three runs finished. None changed the design.

The finding (no 27 ohm resistors on the RP2040's USB lines) agrees with the board file: the two nets hold only J15 and U6 pads.

Fixed because of run 2: the reader took at most 600 pages (the RP2040 datasheet has 615; now 1,500), and one page that panicked `pdf-extract` 0.12.1 lost the whole document (now only that page is empty).

Downloads of run 3 (in the scratch project, deleted afterwards):

| Address | SHA-256 |
| --- | --- |
| https://www.farnell.com/datasheets/3974731.pdf | `7d9a9ef3714aae9372886c678de99b245e7dc3fda38eafa55497129658618fc9` |
| https://www.farnell.com/datasheets/3974739.pdf | `6813fb2de3d09ec4216a9a189acb1e67950c4b12d96a06cac010f305998f9ef6` |
| https://www.diodes.com/assets/Datasheets/AP2112.pdf | `ef8d376f2ec356e29172eb9e053819a0ebdcc576dba7fc9ab0505c568427920f` |
| https://www.belfuse.com/resources/datasheets/circuitprotection/ds-cp-0zck-series.pdf | `8c56da015e182537cd25bab7e92af46cd5146bac7b2451eb441a5e1ebd085598` |
| https://datasheets.raspberrypi.com/rp2040/hardware-design-with-rp2040.pdf | `51c4f430153fcdbf3209d9b3b41662c8527ff0150bc25777e3fcd6f5221a1c19` |
| https://datasheets.raspberrypi.com/rp2040/rp2040-datasheet.pdf | `32288d6569556cc8347a978b71af030f9e6d317f87f89f29b0c841cf016462c0` |
| https://www.ti.com/lit/ds/symlink/sn74cbtlv3257.pdf | `6348d79220d7658b1517c6a498b9db0ad6637167278a585a65c97437e05cee61` |
| https://www.ti.com/lit/ds/symlink/tlv1117lv.pdf | `84091b2a9521014cf80b72dca4cf6edf4dba2773d4aaec0d5716dbd1ff412bb8` |
| https://gct.co/files/drawings/usb4500.pdf | `4a18fda2bc21e2e919267dd0f5df7843af622b0c6599a7edc8ce360446481410` |
| http://www.winbond.com/resource-files/w25q32jv%20revg%2003272018%20plus.pdf | `b2585095ac503e7cee7916ab3f025a51699b49e2cad7f6782e92b828c1cc09d8` |

Refused by the sites: `we-online.com` (HTTP 403), `optoelectronics.liteon.com` (not a PDF).

### Limits now

- A quote is proven against whatever copy was downloaded. A mirror counts like the maker's site; the user sees the site names.
- A dismissed finding reported again with other words and another quote shows as new.
- Restoring the project from history or git also restores the review file, with its old dismissals.
- "Not fitted" from text covers the usual words (DNP, DNF, DNM, do not populate / fit / mount, not fitted, nofit).
- Datasheets stay in `.kelvin/datasheets/` inside the project: 23 MB after run 3, 124 MB after run 2.
- One `kelvin-ax` run in 100 on the branch failed `a_footprint_picture_shows_unsaved_edits_new_names_and_deletions`: the integrated GPU reported out of memory and the test went on with the other GPU, so two pictures differed. Other jobs were using the machine. This branch does not change the picture code.

## Gates on the final code (2026-12-22, `~/kelvin-build/030/check/gates.txt`)

- `cargo check --workspace --all-targets`: finished. Size check: 0 over.
- `xtask comments`, `dead-pub`, `dup-fn`, `swallow`, `test-bar`, `file-size`, `theme-check`: 0 problems each. `agent-text`: ok, `tools/list` 3447 B.
- Tests: engine `datasheet_check`, `http_lib`, `vcs`, `compare`, `parts::datasheet`, `offline` 201 passed, 6 ignored; app `datasheet` and `agentbar` 39 passed, 3 ignored; `kelvin-ax` 297 passed, 1 ignored; `kelvin-plugins` 464 passed, 1 ignored; `kelvin-cli` 144 passed, 7 ignored, and its integration tests passed.

## Left

- The orchestrator's blind run on the remaining cases with this prompt.
- A real run with Codex or Droid.
- A live click through the running app.

## After the blind test (paused 2026-12-22 on the orchestrator's message)

The request: order numbers decide what a part is; show what was not checked; check six boards for damage; REPORT 4.

Done, in `e7af6275b6`:

- The instructions say that an order number in any field decides what a part is, and ask for one `kelvin.check.unchecked({items})` call at the end.
- `kelvin.check.design()` already gave every non-empty field. It did cut any line over 5,000 bytes (a large net) without saying so; such a line now continues on `(continued)` lines.
- The list is kept in the review file, cleared when a new check starts, printed by `kelvin check findings`, and shown under the findings as a closed "Not checked (n)" row. A click on an entry selects its parts. With no findings the panel says how many parts were not checked.
- Tests: engine `datasheet_check` and `vcs` 144 passed, 6 ignored; app `agentbar` and `datasheet` 40 passed, 3 ignored. Four behaviours were broken on purpose, their four tests failed, and the code was restored.
- Snapshots judged, `~/kelvin-build/030/check/snaps4/`: `listed-light`, `listed-dark`, `nothing-light`, `nothing-dark`, `all-checked-light`, `all-checked-dark`, `not-checked-light`. `not-checked-dark` was rendered and not judged.

Half done: the six-board check (B24, B18, B27, B10, B22, B47). No board was read. The first try did not unpack the cases (`tar` took `C:` for a host name; fixed in the script), and the second was stopped while it was still building.

Not done: the `kelvin-plugins`, `kelvin-ax` and `kelvin-cli` tests, the static checks and the size check for `e7af6275b6`.

Exact next step: `git apply ~/kelvin-build/030/blind50/harness.diff`; copy the six cases from `~/kelvin-build/030/check-50/` without `WHERE.txt` and `netlist.xml`, pack them as `cases/` in `proof-cases.tgz` in the seat's `tmp` folder; run `~/kelvin-build/030/check/proof-six-boards.sh`; compare with `blind50/findings.txt`; take the harness out; run the tests and static checks above; report.

## Resumed for 0.2.3, then handed to a new lane (2026-12-22)

Brief: `~/kelvin-build/briefs/023-check.md` (seat `seat-ax`), after `023-common.md`.

The merge of local `main` (`ccf95be0ec`) is committed. Two conflicts were resolved by hand: in `agentbar/mod.rs` the turn keeps `bar.expanded_steps.clear()` and stores `shown`; in `shell/mod.rs` the poll line keeps main's `agentbar::tick` and the datasheet poll after `spoke`. Size check: 0 over. **The merged tree has not been compiled or tested**: the `cargo check --workspace --all-targets` run was stopped at the handover. Items 2 to 8 of the brief are not started.

Learned:

- The repository's cargo config sets `KELVIN_OFFLINE=1`. A real download needs `KELVIN_OFFLINE=0`; unsetting it is not enough.
- In the PC's Git Bash, `tar xzf C:/...` reads `C:` as a host name. `cd` into the folder first.
- Over SSH, `taskkill` needs `//T //F //PID`. Stopping the local `pc-sh` task leaves the PC processes and the lock `pc-sh-run/lock-seat-ax` behind.
- Claude Code, Codex and Droid are installed and signed in on the PC. Kelvin does not offer Codex on Windows, so the second-agent run there is Droid.
