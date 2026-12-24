# 024-speed-wide

Box `kelvin-tok2`, Linux 16 cores, `--profile perf`. Scripts on the box: `~/speed/{scan.sh,ab.py,lib.sh,libq.py,drc.py,drcf.py,prep.py}`; binaries `~/speed/kelvin.base` (branch start) and one per change.

## Kept

| Job (vme-wren unless said) | Before | After | Commit |
| --- | --- | --- | --- |
| `kelvin.lib.find` symbols, new process | 1.52 s, 2.0 GB (interf_u 1.27 s) | 0.70 s, 761 MB (interf_u 0.20 s) | a04819f585 |
| `kelvin.drc()` from `kelvin do` | 11.1 s | 3.4 s | 59abc733ed |
| `kelvin do` drc() / preview edit | 4.3 s / 1.32 s | 3.1 s / 0.95 s | 467a96092f |
| 50 `kelvin.connections()` calls in one script | 19.85 s (jetson 12.22 s, video 3.20 s) | 2.97 s (1.91 s, 0.50 s) | 7b2f14a0b1 |

Proof: pin rows and connections identical on four boards before and after edits; 185 library queries identical; full `kelvin.drc()` report byte-identical on six boards; `kelvin do` replies identical.

## Held-out board: kit-dev-coldfire-xilinx_5213 (median of 5, alternating)

Part search 1.15 -> 0.19 s, `kelvin.drc()` 0.28 -> 0.22 s, preview value edit 0.19 -> 0.15 s, 50 connection calls 1.21 -> 0.20 s.

## Baseline, not improved (16 cores, one run)

Open 0.8 s, ERC 0.56 s, netlist 0.60 s, BOM 0.67 s, schematic PDF 0.87 s, board update 1.55 s, IPC-2581 1.29 s, Gerbers 1.07 s, STEP 1.2 s, GLB 1.3 s, 3D render 3.2 s (15 CPU s). Smaller boards are under 0.7 s for all of these but render.

## Open

- mimalloc v2 without THP: branch `024-speed-wide-alloc` (decision: peak memory of jetson open +105 MB).
- Routing lanes: `p.x += 1` on R* of vme-wren takes over a minute in `kelvin do` (reroute in `core/pcb_route*`, rule clearance in `router/pns_kicad_iface` not cached, connectivity rebuilt four times).
- Value edit with `--save` on vme-wren takes 12.5 s (no-op save 0.7 to 1.2 s). `do_tool` runs saved DRC, live DRC, saved ERC, live ERC one after another, and each saved check reopens the project; running saved and live side by side is the candidate, at about twice the check's memory. Not changed: it sits on the save path.
- The STEP change 54.95 to 57.31 s: not reproduced (release build takes 1.2 s here); no source of the figure found.
- Not measured: undo/redo, copy/paste (app only), annotation, warm 3D picture, `kelvin ax render`.
- STEP export of video, pic_programmer and kit-dev fails with "Cannot use VRML models when exporting to non-mesh formats", also at the branch start.
- Deleting 100 capacitors in one patch on vme-wren takes 118 s (autoroute, router lanes). `inspect()` takes about 6 s there, not profiled.
