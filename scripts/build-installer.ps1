# Build the app and the Windows installer on a Windows PC.
# Needs Rust (rustup.rs) and NSIS (winget install NSIS.NSIS).
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

$version = (Select-String -Path crates\mantis-app\Cargo.toml -Pattern '^version\s*=\s*"(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
cargo build --release -p mantis-app
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $makensis) { $makensis = "${env:ProgramFiles(x86)}\NSIS\makensis.exe" }
if (-not (Test-Path $makensis)) { throw "NSIS not found. Install it with: winget install NSIS.NSIS" }

New-Item -ItemType Directory -Force dist | Out-Null
$exe = (Resolve-Path target\release\mantis-precheck.exe).Path
Copy-Item $exe dist\mantis-precheck.exe -Force
& $makensis /V2 "/DVERSION=$version" "/DEXE=$exe" "/DOUTDIR=$((Resolve-Path dist).Path)" installer\mantis.nsi
if ($LASTEXITCODE -ne 0) { throw "makensis failed" }
Write-Host "Built dist\Mantis-PreCheck-Setup-$version.exe"
