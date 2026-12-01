<div align="center">

<img src="docs/images/icon.png" width="110" alt="Mantis Pre-Check icon">

# Mantis Pre-Check

**Print speed and extruder speed for large-format robotic 3D printing, straight from the CAD model.**

[![Download](https://img.shields.io/badge/Download-Windows%20installer-1F5FBF?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/hussainsail2002/Mantis-Precheck/releases/latest)

[![CI](https://github.com/hussainsail2002/Mantis-Precheck/actions/workflows/ci.yml/badge.svg)](https://github.com/hussainsail2002/Mantis-Precheck/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/hussainsail2002/Mantis-Precheck?include_prereleases&label=release&color=1F5FBF)](https://github.com/hussainsail2002/Mantis-Precheck/releases)
![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6?logo=windows)
![Rust](https://img.shields.io/badge/built%20with-Rust-B7410E?logo=rust)
![Licence](https://img.shields.io/badge/licence-proprietary-55626E)

<img src="docs/images/orbit.gif" width="900" alt="Mantis Pre-Check: rotating the 3D view of a part with the selected layer highlighted">

</div>

---

Open a **STEP or STL** model, set the bead size, pick a material, and Mantis Pre-Check tells you the
two numbers to set on the KUKA cell: the **print speed** and the **extruder speed**. No slicing software, no spreadsheets.

## Features

| | |
|---|---|
| 📐 **STEP and STL import** | Opens `.step`, `.stp` and `.stl` files straight from SolidWorks or any CAD package. |
| ⏱️ **One speed for the whole part** | Finds the smallest cross-section and sets one print speed so that layer takes exactly the target layer time (default 1.5 min). |
| 🧱 **Solid or surface models** | Solid: the bead runs inside the model. Surface: the bead is centred on the surface. |
| ↔️ **Travel moves** | Holes and separate parts are joined with travel moves at 1.5× print speed, shown dashed in the 3D view. |
| 🧪 **Materials that learn** | PPGF is built in. New materials start from existing data and switch to their own as you log what worked on real prints. |
| 🧊 **3D view** | Orbit, pan and zoom the part, step through layers, and see the layer that sets the speed. |
| ✏️ **Your own print speed** | Type in a speed you trust; extruder speed, layer times and total time follow it. |
| 📌 **Warp risk and tabs** | Colours the base layers by how likely they are to lift and shows where to screw hold-down tabs. |
| ⚖️ **Material in the silo** | Works out the part mass from the toolpath and the material density, and shows how much to load in the silo so the print does not run out. |
| ✅ **Checks** | Warns about machine speed limits, flow outside the material data, features thinner than the bead and gaps in the model. |

## How it works

```mermaid
flowchart LR
    A["STEP / STL model"] --> B["Slice at bead height"]
    B --> C{"Solid or surface?"}
    C -- Solid --> D["Offset bead inside by half its width"]
    C -- Surface --> E["Bead centred on surface"]
    D --> F["Join loops with travel moves"]
    E --> F
    F --> G["Smallest layer sets<br/>ONE print speed"]
    G --> H["Flow = speed × bead width × bead height"]
    H --> I["Material line<br/>gives extruder speed"]
    I -. "what worked after printing" .-> J[("Material data")]
    J --> I
```

```
print speed    = (print length + travel length / 1.5) / target layer time      (smallest layer)
flow (mm³/s)   = print speed × bead width × bead height
extruder speed = slope × flow + intercept                                        (selected material)
part mass      = print path × bead width × bead height × density
load in silo   = part mass × 1.10                                                (10 % margin)
```

## Screenshots

<table>
<tr>
<td width="50%"><img src="docs/images/main.png" alt="Main window"><br><sub><b>Main window.</b> Inputs on the left, 3D view in the middle, results on the right.</sub></td>
<td width="50%"><img src="docs/images/travel_moves.png" alt="Travel moves between two towers"><br><sub><b>Travel moves.</b> Separate parts are joined by dashed travel moves.</sub></td>
</tr>
<tr>
<td width="50%"><img src="docs/images/calibration.png" alt="Extruder calibration window"><br><sub><b>Calibration.</b> Each material's line, its data, and print results.</sub></td>
<td width="50%"><img src="docs/images/new_material.png" alt="New material dialog"><br><sub><b>New material.</b> Starts from another material's data.</sub></td>
</tr>
</table>

## Install

1. Download **`Mantis-PreCheck-Setup-<version>.exe`** from the [latest release](https://github.com/hussainsail2002/Mantis-Precheck/releases/latest).
2. Run it. If Windows says *"Windows protected your PC"*, click **More info** then **Run anyway** (the installer is not code-signed yet).
3. Start **Mantis Pre-Check** from the Start menu.

No administrator rights are needed. A portable `mantis-precheck.exe` is attached to each release too.
Your materials and settings are kept when you update or uninstall.

## Quick start

1. **Import** a STEP or STL file, or click **Demo part**.
2. Choose **Solid** or **Surface**, and set the **bead width** and **bead height**.
3. Pick the **material**.
4. Read the **print speed** and **extruder speed** on the right.
5. After printing, enter the extruder speed that worked under **What worked?**. The material's line improves with every print.

Full instructions: **[User guide](docs/USER_GUIDE.md)**.

## Build from source

Needs [Rust](https://rustup.rs) 1.95 or newer.

```bash
git clone https://github.com/hussainsail2002/Mantis-Precheck.git
cd Mantis-Precheck
cargo run --release -p mantis-app       # start the app
cargo test --release -p mantis-core     # run the tests
```

To build the Windows installer, see [Development](docs/DEVELOPMENT.md). Pushing a tag such as `v1.0.1` builds the installer
on GitHub and creates a draft release automatically.

## Project layout

| Path | What it is |
|---|---|
| [`crates/mantis-core`](crates/mantis-core) | Geometry, STEP/STL import, slicing, toolpaths, speeds, extruder model, material library, silo model, warp risk. No GUI. |
| [`crates/mantis-app`](crates/mantis-app) | The desktop app (egui): panels, 3D view, calibration window. |
| [`installer/`](installer) | Windows installer script (NSIS). |
| [`docs/`](docs) | [User guide](docs/USER_GUIDE.md), [development notes](docs/DEVELOPMENT.md), screenshots. |
| [`.github/workflows/`](.github/workflows) | Automatic tests, and the release build that makes the installer. |

## Roadmap

- [x] STEP and STL import, solid and surface models
- [x] One print speed from the smallest cross-section
- [x] Material library with learning from print results
- [x] Windows installer
- [x] Material needed in the silo
- [x] Editable print speed
- [x] Base warp risk and hold-down tab positions
- [ ] Cooling check
- [ ] Code-signed installer

See the [changelog](CHANGELOG.md) for what changed in each version.

## Licence

Proprietary, © 2026 Vitruvian. See [LICENSE](LICENSE).
Third-party libraries keep their own licences: see [THIRD_PARTY.md](THIRD_PARTY.md).
