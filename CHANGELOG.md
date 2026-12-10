# Changelog

## 2.0.0 (2026-11-29)

- **New look, "Night shift"**: red and black dark theme with the Barlow and Barlow Semi Condensed fonts (bundled, SIL OFL 1.1). Red marks the important things (print speed, current layer, sliders, links, main button); warnings are amber and OK is green, so red is not read as an error; travel moves are cyan. New app icon to match: a red bead stack on black (`scripts/make_icons.py` draws the icon, .ico and the GitHub social preview). The results panel is titled *Set on the machine* and shows print speed and extruder speed side by side, then layer time, total print and layers.
- **Resizable side panels**: drag the edge between a panel and the 3D view (left 280 to 620 px, right 300 to 620 px). Panel contents are held to the panel width, so the left panel no longer jitters or runs over the 3D view at 125 % or 150 % display scaling. A long part name next to *Remove model* is cut short with "…" (hover for the full name).

- **Material in silo** card, bottom right: the least material (kg) to have in the silo before starting, from the printed volume (print path × bead width × bead height) and the material density. Includes a safety margin, a purge allowance and the reserve that stays in the bottom of the silo. Shows the part mass, printed volume and how full the silo will be; turns red with a top-up amount if the print needs more than the silo holds. New check: silo capacity.
- Materials now hold a **density** and a **bulk density** (pellets in the silo; blank = half the density). New materials ask for the density. PPGF is 1.12 g/cm³. Both can be changed on the left panel.
- Silo shape (inverted cone + cylinder) is a machine setting in `silo.json` in the config folder. Defaults are the measured Vitruvian silo: Ø614 mm × 991 mm cylinder on a 356 mm cone with a Ø243 mm outlet (348 L), measured outside. No bottom reserve (it feeds to the outlet); load = part mass + 10 %. It is not shown in the app; see docs/DEVELOPMENT.md.
- Command line: `--density`, `--bulk-density`, `--silo` and a LOAD IN SILO line.
- Material sheets from 1.0 open as before; PPGF gets the built-in density.
- **Editable print speed**: *Edit* on the print speed card sets your own speed. Extruder speed, layer times and total time follow it (no re-slicing). Shows the automatic speed for comparison; warns if outside machine limits or if the smallest layer gets less than the target layer time. *Use automatic* goes back.
- **Warp risk and hold-down tabs**: the base layers (default first 30 mm) are coloured green to red by how likely they are to lift, from distance to the footprint centre (per island, across-bead weighted), outside corners and free ends. Red pins show suggested tab positions (riskiest points first, then no edge longer than the max spacing, default 400 mm). Results show Low/Medium/High and the tab count. *Did the base lift?* adjusts a per-material warp factor (saved in the material sheet).
- **Remove model** button (grey outline) under the import button and in the top bar next to the part name.
- The import button is always the filled red main button; its outline pulses (colour only) until a part is loaded.
- **What worked** now takes both the print speed and the extruder speed you ran (print speed blank = the results speed); the flow is worked out from your print speed.
- Command line: `--speed` (manual speed) and a WARP RISK line with tab positions. App: `--speed` start option.

## 1.0.0 (2026-11-28)

First release for sharing.

- Windows installer: per-user install (no admin rights), Start menu and desktop shortcuts, listed in Installed apps, uninstall keeps materials and settings.
- App icon and version details in the program.
- Material library: pick a material instead of loading a sheet. PPGF built in. New materials start from another material's data and switch to their own data after print results at 3 different flows. One CSV sheet per material; the folder can be shared between PCs.
- Calibration window per material: plot, all rows, remove rows, clear print results, add measured rows from a spreadsheet, delete material.
- Print results saved by v0.3 are moved into PPGF on first start.

## 0.3.0

- Desktop app: inputs left, orbitable 3D view in the centre, results right (Light scheme).
- Travel moves at 1.5x print speed. Bead width and height as inputs (no nozzle).

## 0.2.0

- STEP import. Solid and Surface bead placement. Travel moves between loops.
- One print speed for all layers, set by the smallest cross-section.
- Extruder speed from volumetric flow.

## 0.1.0

- STL import, slicing, perimeter, speed per layer, extruder line with print feedback.
