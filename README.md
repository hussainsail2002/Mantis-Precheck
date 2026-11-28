<p align="center"><img src="docs/images/icon.png" width="96" alt="Mantis Pre-Check icon"></p>

<h1 align="center">Mantis Pre-Check</h1>

<p align="center">Print speed and extruder speed for large-format robotic 3D printing, straight from the CAD model.</p>

![Mantis Pre-Check main window](docs/images/main.png)

Mantis Pre-Check is a Windows desktop app built at Vitruvian. You open a STEP or STL
model, enter the bead size and pick a material, and it tells you the **print speed**
and **extruder speed** to set on the KUKA cell.

- Imports **STEP (.step / .stp)** and **STL**.
- Slices the model and finds the **smallest cross-section**. That layer sets **one print speed for the whole part**, so it takes exactly the target layer time (default 1.5 min).
- **Solid** models: the bead runs inside the model. **Surface** models: the bead is centred on the surface.
- Holes and separate parts are joined with **travel moves** (1.5x print speed), shown dashed in the 3D view.
- **Flow = speed × bead width × bead height**, and the **extruder speed** comes from the selected material's calibration line.
- **Materials**: PPGF is built in. New materials start from another material's data and learn from the "what worked" values you enter after each print.
- 3D view you can orbit, with the selected layer highlighted.

## Install

Download `Mantis-PreCheck-Setup-<version>.exe` from the **Releases** page of this repository and run it.
No administrator rights are needed. See the [user guide](docs/USER_GUIDE.md) for details, including the
*"Windows protected your PC"* message.

A portable `mantis-precheck.exe` (no install) is attached to each release too.

## Documentation

- [User guide](docs/USER_GUIDE.md): how to use the app, how the numbers are worked out, materials.
- [Development](docs/DEVELOPMENT.md): building, testing, making a release.
- [Changelog](CHANGELOG.md)

## Build from source

Needs [Rust](https://rustup.rs) 1.95 or newer.

```
cargo run --release -p mantis-app       # start the app
cargo test --release -p mantis-core     # run the tests
```

## Repository layout

| Path | What it is |
|---|---|
| `crates/mantis-core` | Geometry, STEP/STL import, slicing, toolpaths, speeds, extruder model, material library. No GUI. Also a `mantis` command-line tool. |
| `crates/mantis-app` | The desktop app (egui): panels, 3D viewer, calibration window. |
| `installer/` | Windows installer script (NSIS). |
| `assets/` | App icon. |
| `docs/` | User guide, development notes, screenshots. |
| `scripts/` | Build helpers. |
| `.github/workflows/` | Automatic tests, and the release build that makes the installer. |

## Licence

Proprietary, © 2026 Vitruvian. See [LICENSE](LICENSE). Third-party libraries keep their own licences: see [THIRD_PARTY.md](THIRD_PARTY.md).
