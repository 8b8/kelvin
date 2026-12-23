# Coming from KiCad and Altium

This page maps familiar KiCad 10 and Altium Designer workflows onto Kelvin. Use it to find where panels and tools live, switch to KiCad's shortcuts and mouse behavior, import Altium designs, and see how project files move between Kelvin and KiCad.

## From KiCad

Kelvin opens KiCad 10 files as they are (`.kicad_pro`, `.kicad_sch`, `.kicad_pcb`, `.kicad_sym`, and `.kicad_mod`) and saves them in the same format, so a project moves between Kelvin and KiCad 10 with no export step. Kelvin ports KiCad 10.0.8 and keeps KiCad's command names, menus, dialogs, and push-and-shove router. The differences are the single-window layout, a few default shortcuts, and default canvas navigation.

### What is where

| In KiCad | In Kelvin |
| --- | --- |
| Project Manager | The start screen and the project menu in the title bar. Run **Switch to Project Manager** (`Alt+M`) to return to it |
| Schematic Editor, PCB Editor, Footprint Editor, Symbol Editor, Gerber Viewer, 3D Viewer | The **Schematic**, **Board**, **Footprint**, **Symbol**, **Gerber**, and **3D** views inside one window. Open two side by side with [split view](window.md#split-view) |
| Toolbars at the left, right, and top | The tool strip at the bottom of the canvas. Each editor's **Toolbars** page in **Preferences** customizes it |
| Appearance panel (layers, objects, nets) | The left sidebar of the **Board** view (`Alt+L` shows or hides it) |
| Properties panel | **Properties** (`Alt+I`), or press `E` on a selection for its properties dialog |
| DRC and ERC dialogs | The **Checks** panel on the right (`Alt+C`). See [Checks](checks.md) |
| Python scripting console | **Console** in the bottom panel of the **Board** view, and **Tools > Scripting Console** |
| Plugin and Content Manager | Run **Plugin and Content Manager** from the command palette. Built-in plugins in the palette include Part Import, Fab Bundle, Interactive Assembly BOM, Panelizer, Via Stitching, and Open in Blender |
| `kicad-cli` | `kelvin`, which takes the same `pcb`, `sch`, `fp`, `sym`, `jobset`, and `version` commands. See [Command line](command-line.md) |
| KiCad IPC API and Python action plugins | Supported. Existing action plugins appear in the board toolbar and under **Tools > External Plugins** |

All of KiCad's menus are present: **File**, **Edit**, **View**, **Place**, **Route**, **Inspect**, **Tools**, **Preferences**, and **Help**. Every command is also in the command palette (`Ctrl+K`), where typing `/` searches menu paths.

### Use KiCad's shortcuts

Kelvin ships two key sets. **Kelvin keys** is the default and matches KiCad 10 for almost everything. See [Keyboard shortcuts](keyboard-shortcuts.md#where-kelvin-keys-differ-from-kicad-10-keys) or open **Help > Coming from KiCad** for the exact differences on your platform.

- Press `Alt+K` (**Switch between Kelvin and KiCad keys**) to switch key sets.
- Run **Work like KiCad** from the command palette to change three behaviors at once: the key set, scroll-wheel and trackpad navigation, and smooth canvas motion. Run **Work like Kelvin** to revert them.
- Open **Preferences > Common > Hotkeys** to rebind individual shortcuts or import a hotkeys file. First-run setup imports your KiCad `user.hotkeys` along with your other settings.

Kelvin's default navigation differs from KiCad's in three ways, all of which **Work like KiCad** turns off: a two-finger trackpad drag pans instead of zooming, the canvas pans and zooms with a short animation, and the same scroll distance always produces the same zoom. Open **Preferences > Common > Mouse and Touchpad** for all options.

### Settings and libraries

On first run, Kelvin detects existing KiCad installations and offers to import their settings, keys, colors, and libraries. Kelvin only reads your KiCad folders and keeps its own configuration in `~/Library/Preferences/kelvin/10.0` on macOS, `%APPDATA%\kelvin\10.0` on Windows, and `~/.config/kelvin/10.0` on Linux. Open **Preferences > Program > Maintenance** for **Bring in KiCad settings again**, **Remove what was brought over**, **Show the first run screen**, and **Save my setup report**.

Kelvin bundles KiCad's stock symbol libraries, footprint libraries, and project templates. It leaves out the 3D models: install KiCad's models to see exact part shapes, or let the **3D** view fetch what a board needs and draw stand-in bodies for the rest.

### Files and going back

Kelvin preserves KiCad's formatting, field order, and rounding. KiCad 10 files from the test corpus re-save byte-identical, so git diffs contain only your edits.

A project from an older KiCad version opens in Kelvin and saves in the KiCad 10 format, which older KiCad versions cannot open. With backups enabled, Kelvin saves a copy before the first write.

KiCad 11 files (up to 11.0 RC1) open, edit and save in the KiCad 11 format. Kelvin works on them as it does on KiCad 10 files: items that are new in KiCad 11, such as ellipses, line endings and geometric constraints, are not drawn or checked, but they stay in the file. A footprint scaled to another size cannot be opened yet.

To go back to KiCad 10, open the same project files in KiCad 10. Every intentional difference from KiCad 10.0.8 is listed in [deviations.md](https://github.com/hridaya423/kelvin/blob/main/docs/deviations.md). Because Kelvin and KiCad can flag different items on the same design, run checks in both before fabricating an important board.

## From Altium Designer

Kelvin imports Altium schematics and boards, and the terminology maps closely.

### Open an Altium design

In the schematic editor, choose **File > Import > Non-KiCad Schematic...**. In the board editor, choose **File > Import > Import Non-KiCad Board File...**. From a shell, run `kelvin pcb import` to convert a board file.

Kelvin also imports Allegro, CADSTAR, Eagle, EasyEDA, EasyEDA Pro, Fabmaster, gEDA, LTspice, PADS, and P-CAD files. Inspect every imported design carefully: the importer maps Altium objects and rules to KiCad's model, and some rules have no KiCad equivalent.

### Terms

| Altium | Kelvin (KiCad) |
| --- | --- |
| Project (`.PrjPcb`) | Project (`.kicad_pro`) |
| Schematic document (`.SchDoc`), sheet symbol | Schematic sheet (`.kicad_sch`), hierarchical sheet |
| PCB document (`.PcbDoc`) | Board (`.kicad_pcb`) |
| Component | Symbol in the schematic, footprint on the board |
| Net label, port, power port | Label, global or hierarchical label, power symbol |
| Polygon pour | Filled zone |
| Room | Rule area |
| Net class, differential pair | Net class, differential pair |
| Design rules | Constraints and custom rules in **Board Setup**, edited in the **DRC Rule Editor** |
| Design Rule Check | DRC in the **Checks** panel |
| Layer Stack Manager | **File > Board Setup... > Board Stackup** |
| Interactive routing | Push-and-shove routing |
| Output job (`.OutJob`) | Fabrication outputs, the fab bundle, and jobsets. See [Fabrication output](fabrication.md) |
| Cross probe | Select in one view and it is selected in the other when selection is linked |

### Shortcuts

Altium's multi-key sequences such as `P` then `T` have no equivalent in Kelvin. Press a single shortcut key or run the command from the command palette.

| In Altium | In Kelvin |
| --- | --- |
| `Space` rotate while placing | `R` rotates counterclockwise and `Shift+R` clockwise |
| `X`, `Y` mirror in the schematic | `X`, `Y` mirror horizontally and vertically in the schematic |
| `L` flip a component to the other side | `F` (**Change Side / Flip**) |
| Route a track (`P` then `T`) | `X` (**Route Single Track**), or **Route** in the tool strip |
| Place a via | `V` while routing, or `Ctrl+Shift+X` for the **Place Vias** tool |
| Cycle the router mode | `Shift+R` while routing (**Cycle Router Mode**) |
| Measure (`Ctrl+M`) | `Ctrl+Shift+M` |
| Toggle units (`Q`) | `Ctrl+U` |
| Zoom to fit | `Ctrl+0` or `Shift+1` |
| Next and previous layer (`+`, `-`) | `+`, `-` |
| Single layer mode (`Shift+S`) | `H` cycles how inactive layers show: normal, dimmed, hidden |
| Properties while placing (`Tab`) | `E` on a selection |
| Repour all polygons | `B` (**Fill All Zones**) |
| Highlight a net (`Ctrl` and click) | `` ` `` (backquote) over a pad or track |

Altium shortcuts reflect Altium's default setup, and Kelvin shortcuts come from the [shortcut list](keyboard-shortcuts.md). Open **Preferences > Common > Hotkeys** to rebind any Kelvin command.
