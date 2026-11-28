# Changelog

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
