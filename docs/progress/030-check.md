# 030-check: the datasheet check

Branch `030-check`, from local `main` at a6b2551f55. Evidence: `~/kelvin-build/030/check/`. Nothing is merged, pushed or released.

## What exists

| Piece | Where |
| --- | --- |
| Parts list, checked findings, datasheet folder | `crates/engine/src/datasheet_check/` |
| Agent calls `kelvin.check.design`, `report`, `findings`, `datasheets` | `crates/plugins/src/check.rs` |
| `kelvin check parts\|findings\|allow\|dismiss PROJECT` | `crates/ax/src/check.rs` |
| "Datasheets" tab in Checks | `crates/app/src/shell/checks/datasheets.rs` |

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

## Tests

Engine `datasheet_check`: 8 tests. App `checks::datasheets`: 2 tests. Each was run with the behaviour it names broken and failed, then passed restored. Two of the engine tests did not fail at first (folder escape, paging) and were rewritten.

## To do

- Step 5: the tab is built; snapshots and screen judgement are next (step 6).
- Step 7: 20 to 50 real mistakes.
- Gates: `cargo check --workspace --all-targets`, `xtask comments`, `dead-pub`, `dup-fn`, `swallow`, `test-bar`, `agent-text`, `theme-check`, size check.
