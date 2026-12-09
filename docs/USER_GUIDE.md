# Mantis Pre-Check user guide

Mantis Pre-Check reads a CAD model and gives the two numbers the KUKA cell
needs: **print speed** and **extruder speed**. All units are mm.

![Main window](images/main.png)

## Install

1. Download `Mantis-PreCheck-Setup-<version>.exe` from the [latest release](https://github.com/hussainsail2002/Mantis-Precheck/releases/latest) and run it.
2. If Windows shows *"Windows protected your PC"*, click **More info**, then **Run anyway**. (The installer is not code-signed yet.)
3. Follow the steps. No administrator rights are needed; it installs for your user only.

You get a Start menu entry (**Mantis Pre-Check**, plus *Sample parts* and *Uninstall*) and, if you leave the box ticked, a desktop shortcut.

**Update**: run the newer installer. Your materials and settings stay.
**Uninstall**: Windows Settings > Apps > Installed apps > Mantis Pre-Check > Uninstall, or the Start menu entry. Your materials and settings are kept in `%APPDATA%\Vitruvian\MantisPreCheck` in case you install again.

No installer? The portable `mantis-precheck.exe` runs on its own as well.

## The window

### Left panel: inputs

1. **Model**: *Import part (STEP / STL)…* (the red button; its outline pulses until a part is loaded), or drop the file onto the window. *Demo part* loads a test column. *Remove model* (grey outline, under the import button and in the top bar next to the part name) clears the part and its results.
   Choose **Solid** (the bead runs inside the model, offset by half the bead width) or **Surface** (the bead is centred on the surface line).
2. **Bead**: width and height in mm. Bead height = layer height.
3. **Layer time**: the target for the smallest layer. Default 1.5 min.
4. **Material**: pick from the list. Its extruder data and density load automatically. **Density** is the solid density (g/cm³) and sets the part mass. **Bulk density** is how heavy the loose pellets are in the silo; tick *auto* to use half the density, or untick it and enter a measured value. **New material…** creates one (see Materials below). **View line** opens the calibration window.
5. **Inspect layer**: choose the layer highlighted in the 3D view. The Up and Down arrow keys also work. *Jump to smallest layer* shows the layer that sets the speed.
6. **After printing: what worked?**: enter the **print speed** and the **extruder speed** you actually ran (and a note if you like), then *Save and refine line*. If you changed both on the machine, enter both. Leave the print speed blank to use the speed in the results. The flow is worked out from your print speed and the bead size, and the result is saved to the selected material.
   **Did the base lift?** *No*, *A little* or *Badly* adjusts the material's warp factor, so future warp maps for that material show more (or less) risk.

**Machine limits & advanced** (at the bottom of the left panel):
- Min and max print speed of the cell.
- Travel speed as a multiple of print speed (default 1.5x).
- Print result weight: how much one "what worked" value counts against one data row (default 3x).
- Own data after: when a new material stops using the data it started from (default: print results at 3 different flows).
- Materials folder: *Open folder*, or *Change…* to use a shared network folder so several PCs share the same material data.
- Base height (warp): layers up to this height are coloured by warp risk (default 30 mm).
- Max and min tab spacing: no edge goes longer than the max without a tab (default 400 mm); tabs are at least the min apart (default 150 mm).

### Centre: 3D view

- Drag to rotate, right-drag to pan, scroll to zoom, double-click to re-centre. *Iso*, *Front*, *Top* and *Fit* set the view.
- The selected layer is red. Travel (non-print) moves are dashed cyan. The dot is where the layer starts.
- Warnings appear under the view, for example when a layer has holes or separate parts that need travel moves.
- **Warp risk** (tick box above the view): the base layers are coloured green (safe) through amber to red (lifts first), and red pins show where to screw hold-down tabs.

![Travel moves between two towers](images/travel_moves.png)

### Right panel: results

- **Print speed**: one speed for all layers, in mm/s and mm/min, plus the travel speed. Click *Edit print speed* to type in a speed you know works and press Enter or *Apply*. The extruder speed, layer times and total print time all follow your speed, and the card shows what the automatic speed would be. *Use automatic* goes back.
- **Extruder speed**: from the selected material's line, with a ± range. A note appears if the flow is outside the material's data.
- **Layer time** range and **total print** time.
- **Smallest cross-section**: the layer that sets the speed.
- **Selected layer**: its height, print and travel length, and layer time.
- **Hold-down (base warp risk)**: Low, Medium or High, and how many tabs to use.
- **Checks**: machine limits, material data range, thin features, closed loops, travel moves, warp risk, silo capacity. With your own speed you also get a warning if it is outside the machine limits, or if the smallest layer would take less than the target layer time (less time to cool).
- **Material in silo** (bottom right): the least material to have in the silo before you start, in kg, so the print does not run out. Below it: the part's mass and printed volume, and how full the silo will be. If the print needs more than the silo holds, the number turns red and tells you how much to top up during the print.

## How the numbers are worked out

1. The model is sliced at the middle of each bead (layer height = bead height).
2. **Solid**: each outline is moved inward by half the bead width (holes outward). **Surface**: the outline is the bead centreline; open surfaces print in alternate directions each layer.
3. Holes and separate parts are joined by travel moves, nearest loop first.
4. **One print speed for every layer**, set by the smallest layer so it takes exactly the target layer time:
   `speed = (print length + travel length / 1.5) / layer time`.
   Travel runs at 1.5x the print speed. Bigger layers take longer.
5. `flow (mm³/s) = speed × bead width × bead height`
6. `extruder speed = slope × flow + intercept`, a straight line fitted to the selected material's data.
7. `printed volume = print path length × bead width × bead height` (travel moves do not extrude).
   `part mass = printed volume × density`.
   `load in silo = part mass × 1.10` (10 % margin, so you never run short; the silo feeds right down to the outlet).
   The silo volume uses the bulk density, because pellets have air between them.

## Warp risk and hold-down tabs

![Warp risk and tab positions](images/warp_tabs.png)

The base warps because each new layer shrinks as it cools and pulls on the
layers below. The map is a quick estimate from the shape of the first layer,
not a stress analysis. Each point on the first layer gets a risk from 0 to 1:

- **Distance from the middle** of its footprint. Shrinkage adds up over
  distance, so the far ends of a long part pull hardest. Separate islands
  each count from their own middle.
- **Direction.** Fibre-filled beads shrink less along the bead than across
  it, so distance across the bead counts more.
- **Outside corners** lift first; the effect fades along the edge. Inside
  corners and hole outlines are held by the material around them.
- **Free ends** of open (Surface) walls.
- **Size.** Small parts score lower than big ones.
- The material's **warp factor**, which you adjust with *Did the base lift?*

Tabs go at the riskiest points first, then more are added so that no edge
goes longer than the max tab spacing without one. Use the map to decide
where to hold down; it does not say how many mm the part would lift, and it
does not know about bed temperature, the room or drafts.

## Materials

Each material is one sheet (CSV, opens in Excel) in the materials folder,
`%APPDATA%\Vitruvian\MantisPreCheck\data\materials\` by default.

- **PPGF** is built in, from the original calibration sheet (22 rows). It cannot be deleted.
- **New material…**: give it a name, its **density** (from the datasheet) and, if you know it, its **bulk density**. Pick the material to start from (PPGF by default). All rows of that material are copied in and marked `inherited`.
- PPGF density is 1.12 g/cm³ (typical for PP with 30 % glass fibre). Change it on the left panel if your supplier's datasheet says otherwise.
- Each **what worked?** entry is added to the selected material as a `print` row, with the print speed, bead size, date and note.
- A material's line uses its measured rows, its print results (3x weight) and its inherited rows, until it has print results at **3 different flows**. Then the inherited rows stop counting and the line is the material's own.

![New material](images/new_material.png)

### Calibration window

Open it with **View line** or **Extruder calibration…** (top right).

![Calibration window](images/calibration.png)

- The plot shows the current line (red), the line from base data only (dashed), measured or inherited rows (grey) and print results (cyan diamonds).
- The table lists every row, newest print results first. *Remove* deletes one row.
- *Clear print results* removes all print results for this material (asks first).
- *Add measured rows from a sheet…* adds rows from an .xlsx, .xls, .ods or .csv file. The header row needs columns whose names include *speed*, *width*, *height* and *extruder*. Title rows and blank rows are fine.
- *Delete material* moves the sheet to `materials\deleted\`, so it can be restored by moving it back.

### Sheet layout

```
Mantis material,ASA-CF
Based on,PPGF
Print result weight,3
Drop inherited rows after own results at N flows,3
Density (g/cm3),1.15
Bulk density in silo (g/cm3),
Warp factor,1

print speed (mm/s),bead width (mm),bead height (mm),volumetric output (mm3/s),extruder speed,source,note,date
20,7,3,420,10.727,inherited,,
30,7,3,630,19.5,print,good bead,2026-11-28
```

A blank bulk density means half the density.

`source` is `sheet` (measured), `inherited` (copied from the starting material) or `print` (a what-worked result). You can edit the sheet in Excel while the app is closed; save it as CSV.

## Command line

```
mantis-precheck.exe part.step --material PPGF --layer 20
```

| Option | Meaning |
|---|---|
| `part.step` | model to open |
| `--material NAME` | material to select |
| `--surface` | start in Surface mode |
| `--layer N` | layer to highlight |
| `--demo` | open the demo part |
| `--calibration` | open the calibration window |

## Known limits

- STEP files are read as mm.
- Very sharp inside corners on solid models can give a small loop in the offset path.
- Cooling check is not built yet.

Found a problem or have an idea? [Open an issue](https://github.com/hussainsail2002/Mantis-Precheck/issues/new/choose).
