# Development

## Build and test

Needs Rust 1.95 or newer ([rustup.rs](https://rustup.rs)).

```
cargo run --release -p mantis-app                    # desktop app
cargo test --release -p mantis-core                  # backend tests
cargo clippy --release --workspace                   # lints
cargo run --release -p mantis-core --bin mantis -- part.step --sheet sheet.xlsx   # command-line check
```

On Linux the app needs the usual X11/Wayland and OpenGL libraries (Mesa).

## Code map

`crates/mantis-core` (no GUI):

| File | Purpose |
|---|---|
| `mesh.rs` | Triangle mesh, STL read/write, `Mesh::load` by file extension |
| `step.rs` | STEP import (truck CAD kernel), tessellation |
| `slicer.rs` | Plane cut, loop joining, perimeter, holes, winding |
| `toolpath.rs` | Solid/surface bead placement, offset, loop order, travel moves |
| `speeds.rs` | Settings, one print speed from the smallest layer, warnings, `with_manual_speed` for a speed the user types in |
| `extruder.rs` | Calibration data, weighted line fit, print results |
| `materials.rs` | Material library: one CSV per material (extruder rows, density, bulk density), PPGF built in (`data/PPGF.csv`) |
| `silo.rs` | Silo shape (inverted cone + cylinder), printed volume to mass, material to load |
| `warp.rs` | Base warp risk per first-layer point, base layers coloured for the viewer, tab positions |

`crates/mantis-app` (egui desktop app):

| File | Purpose |
|---|---|
| `main.rs` | Window setup, command-line options |
| `app.rs` | Panels, material handling, calibration and new-material windows |
| `viewer.rs` | 3D view (orthographic, painter-based) |
| `worker.rs` | Background thread for loading and slicing |
| `persist.rs` | Settings file and default folders |
| `theme.rs` | Night shift theme: colours, bundled Barlow fonts (`assets/fonts`), widget styling |
| `build.rs` | Embeds icon and version details in the Windows .exe |

## Silo dimensions (machine setting, hidden from users)

The material-in-silo number uses the silo shape in `silo.json`, in the app's
config folder: `%APPDATA%\Vitruvian\MantisPreCheck\config\silo.json` on
Windows (`~/.config/mantisprecheck/silo.json` on Linux). The app writes the
default file the first time it starts. Edit it with the app closed. All
lengths in mm, measured inside the silo:

```json
{
  "cylinder_diameter_mm": 614.47,
  "cylinder_height_mm": 990.6,
  "cone_height_mm": 355.6,
  "outlet_diameter_mm": 242.55,
  "reserve_height_mm": 0.0,
  "safety_margin_pct": 10.0,
  "purge_kg": 0.0
}
```

| Key | Meaning |
|---|---|
| `cylinder_diameter_mm` | Inside diameter of the straight section (= top of the cone) |
| `cylinder_height_mm` | Height of the straight section |
| `cone_height_mm` | Height of the cone, from the outlet up to the straight section |
| `outlet_diameter_mm` | Outlet diameter at the bottom of the cone (0 = point) |
| `reserve_height_mm` | Material below this level (from the outlet) is never counted as usable, so the feeder never runs dry |
| `safety_margin_pct` | Extra on top of the part mass |
| `purge_kg` | Fixed allowance for purging and start-up |

Keys left out keep their default. If the file cannot be read, the app uses
the defaults and shows the error at the top right. The defaults are the
Vitruvian silo measured (outside) on 2026-12-01. It feeds down to the outlet, so the reserve is 0, and the load is the part mass plus 10 %: 53 in tall overall, 39 in cylinder on
a 14 in cone, 76 in circumference at the cone-to-cylinder joint and 30 in at
the outlet (diameter = circumference / π). About 348 L, or 195 kg at a bulk
density of 0.56 g/cm³. The same values are the
`Default` for `Silo` in `crates/mantis-core/src/silo.rs`, which new installs
get: change them there to ship the real silo to everyone.

## Screenshots for the docs

The app can save a screenshot and exit, which is how `docs/images` is made:

```
mantis-precheck --demo --material PPGF --screenshot docs/images/main.png
```

On a headless Linux box, wrap it in `xvfb-run -a -s "-screen 0 1600x1000x24"`.

## Making a release

1. Update the version in `crates/mantis-app/Cargo.toml` and `crates/mantis-core/Cargo.toml`, and add a section to `CHANGELOG.md`.
   If you changed `docs/USER_GUIDE.md` or the screenshots, rebuild the HTML guide that ships with the installer:
   `pip install markdown` then `python scripts/make_user_guide_html.py`.
2. Commit, then tag and push:
   ```
   git tag v1.0.1
   git push origin main --tags
   ```
3. The **Release** workflow builds the app on Windows, makes the installer with NSIS, and creates a draft GitHub release with `Mantis-PreCheck-Setup-<version>.exe` and the portable `mantis-precheck.exe` attached. Check it and click *Publish*.

### Building the installer by hand on Windows

Install [NSIS](https://nsis.sourceforge.io) (or `winget install NSIS.NSIS`), then in PowerShell:

```
scripts\build-installer.ps1
```

The installer is written to `dist\`.

### Building on Linux for Windows

`scripts/build-windows-from-linux.sh` cross-compiles with MinGW and runs `makensis`. Needs `mingw-w64`, `nsis` and the Rust target `x86_64-pc-windows-gnu`.

## GitHub repository settings

Settings that can't be stored in the code, set once on GitHub:

- **About** (gear icon on the repo page): description *Print speed and extruder speed for large-format robotic 3D printing, straight from the CAD model.* Topics: `3d-printing`, `additive-manufacturing`, `robotics`, `kuka`, `slicer`, `step`, `rust`, `egui`. Tick *Releases*.
- **Social preview** (Settings > General > Social preview): upload `docs/images/social-preview.png`. This is the picture shown when the link is shared in Teams, Slack or email.

## Code signing

The installer and app are not signed, so Windows SmartScreen shows *"Windows protected your PC"* the first few times. To remove that, buy a code-signing certificate and sign both files with `signtool` before publishing the release. The release workflow has a marked place for this step.
