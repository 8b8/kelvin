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
- Stop drops the result. The solver thread runs on until it ends, because the engine has no cancel.
- The single-chip solve is in one place, `xray/solve.rs::chip`, ready for `Xray::build` and `field`.

## Wishes for the solver lane (not done here)

- Guess loads for a supply that the user chose (now `xray/supply.rs` adds 10 mA guesses on the app side).
- Candidates for "Where does power come in?" (now app-side).
- Cancel and progress for a long run.

## State

Work in progress. Snapshots, tests, frame times and gates are not finished.
