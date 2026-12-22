# 030-xray-ui

Branch `030-xray-ui`, from `030-xray` at 733455d43f. PC seat `seat-app5`. Evidence `~/kelvin-build/030/xray-ui/`.

## The task, on paper

Who: someone with a routed board, their own or an unknown one, who wants to know where it loses voltage or gets warm. How often: a few times per board, after routing and after a fix.

Shortest path: open the board, run "X-ray" (command palette or View menu), read one sentence, press "Show me".

Where it lives: X-ray is a way of looking at the board. The canvas keeps its place. The details use the right dock slot that Checks uses (X-ray borrows it and gives it back). One chip on the canvas says "X-ray · Esc closes".

Rejected:
- A dialog with tabs: it covers the board, which is the answer.
- A new button that stays in the toolbar: it is not a frequent action.
- A second dock beside Checks: two narrow panels shrink the board.

## Decisions

- Without currents, the picture is one chip's path at 0.1 A, and the text says "per 100 mA". No temperature and no total drop.
- With currents, the picture is the whole board: only nets fed by a supply above 0 V. Return and ground nets are left out, because they paint over the whole board.
- Without currents, parts fed through a resistor of 1 Ω or more that is most of their path (RC filters) go to their own group at the bottom, "Fed through a resistor on purpose". The solver's numbers do not change.
- With currents, rows are sorted by the drop, and the worst is selected.
- The worst part is selected and painted at the start. The camera moves only when the user asks.
- One colour scale with rising or falling lightness (light: pale yellow to deep purple; dark: purple to bright yellow), so that it reads without colour vision.
- "Where does power come in?" is a normal first step. Candidates are named on the board and in the panel.
- Answers go to `.kelvin/xray.json` in the solver's setup format. A saved file that was rejected is copied to `xray.json.old` before it is replaced.
- Stop asks the engine to stop (`xray::Stop`); the result is dropped.
- One `Xray` object per run; a chip picture is `Xray::field` on the same mesh (`xray/solve.rs::chip`).

## Wishes for the solver lane (not done here)

- Guess loads for a supply that the user chose (now `xray/supply.rs` adds 10 mA guesses on the app side).
- Candidates for "Where does power come in?" (now app-side).
- Progress for a long run (Stop exists).

## State (step 6, waiting for the reader's verdict)

Done: X-ray view in the app, merged solver object `0db43d6668` (not the branch head), supply question, currents and resistances answered in place, Stop, out of date, unfilled zones, light and dark.

Checks on `seat-app5`: `cargo check --workspace --all-targets`, xtask comments, dead-pub, dup-fn, swallow, test-bar, theme-check all pass; size check 0 over; app tests `xray` 5 pass, engine `--lib xray` 10 pass. Each new test was seen failing with its code broken.

Evidence: `~/kelvin-build/030/xray-ui/*.png`. `answered.png` comes from scripted clicks and typing on a copy of pic_programmer: 5 V typed, saved to `.kelvin/xray.json`, the `.kicad_pcb`, `.kicad_pro` and `.kicad_sch` compare equal to the originals.

Frame time, debug build, RTX 4070 Ti, pan script on Glasgow, p50 per frame: without X-ray 19.7 and 25.8 ms, one chip's path 22.9 and 23.6 ms, whole board 15.8 and 21.7 ms. Run-to-run noise is larger than any difference. Scene GPU time stays under 0.4 ms p95 in all three (first measurement). On the Intel UHD 770 the whole-board picture cost 10 ms p95 of GPU time against 1.4 ms without X-ray.

## Left

- Step 7, colours on the 3D board: not before the verdict.
- The camera does not allow for the panel: at fit zoom the right part of the board, and paths that run there, are under it.
- With one series resistor taking most of a path's loss, the copper after it is one dark colour; the picture does not show where along the copper the rest is lost. Hover gives the value.
- On pic_programmer the engine's guessed supplies are doubtful (a PIC socket, a 7805 output at 3.3 V). The panel marks them "Assumed"; the solver lane is working on this.
- At the narrowest point the name pill and the chip pill can cover the ring.

## Not proven

- No person has used it: hover readout, Esc, the chip's close button, Stop, "Open datasheet", "Fill zones", clicking copper to select a row, and typing a current are not exercised in a run (only the supply answer is).
- Very large boards (over 600 footprints) and release-build timings of the view.
- Whether a newcomer finds the worst spot within a minute.
