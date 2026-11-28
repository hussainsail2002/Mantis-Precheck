#!/usr/bin/env bash
# Cross-compile the Windows app on Linux and build the installer.
# Needs: mingw-w64, nsis, and either the Rust target x86_64-pc-windows-gnu
# (rustup target add x86_64-pc-windows-gnu) or the rust-src component.
set -euo pipefail
cd "$(dirname "$0")/.."
VERSION=$(grep -m1 '^version' crates/mantis-app/Cargo.toml | cut -d'"' -f2)
TARGET=x86_64-pc-windows-gnu

if rustup target list --installed 2>/dev/null | grep -q "$TARGET"; then
  cargo build --release -p mantis-app --target "$TARGET"
else
  echo "Rust target $TARGET not installed; building std from source"
  RUSTC_BOOTSTRAP=1 cargo build --release -p mantis-app --target "$TARGET" -Zbuild-std=std,panic_abort
fi

mkdir -p dist
EXE="$PWD/target/$TARGET/release/mantis-precheck.exe"
cp "$EXE" "dist/mantis-precheck.exe"
makensis -V2 -DVERSION="$VERSION" -DEXE="$EXE" -DOUTDIR="$PWD/dist" installer/mantis.nsi
echo "Built dist/Mantis-PreCheck-Setup-$VERSION.exe and dist/mantis-precheck.exe"
