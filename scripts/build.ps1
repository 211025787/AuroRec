# Build AuroRec (frontend + release executable) on Windows.
# Usage:  powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build.ps1
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# Local toolchain defaults for this workstation (ignored when the paths do not exist).
if (Test-Path "D:\develop\rust\cargo") { $env:CARGO_HOME = "D:\develop\rust\cargo" }
if (Test-Path "D:\develop\rust\rustup") { $env:RUSTUP_HOME = "D:\develop\rust\rustup" }
$msysBin = "D:\develop\msys2\mingw64\bin"
$rustGnuBin = "D:\develop\rust\rustup\toolchains\stable-x86_64-pc-windows-gnu\bin"
$tools = Join-Path $root ".tools"

$pathParts = @()
if (Test-Path $tools) { $pathParts += $tools }
if (Test-Path $msysBin) {
  $pathParts += $msysBin
  $env:CC = "clang"
  $env:CXX = "clang++"
}
if (Test-Path $rustGnuBin) { $pathParts += $rustGnuBin }
$env:Path = (($pathParts + @($env:Path)) -join ";")

# The MSYS2 GCC on this workstation has a broken cc1.exe, so GNU windres cannot
# run its default `gcc -E` preprocessing step. Build a tiny wrapper that makes
# windres use clang as preprocessor and emits a resource object GNU ld handles.
$shim = Join-Path $tools "windres.exe"
if (-not (Test-Path $shim)) {
  if (-not (Test-Path "$msysBin\clang.exe")) {
    throw "clang.exe not found at $msysBin and $shim is missing"
  }
  New-Item -ItemType Directory -Force $tools | Out-Null
  & "$msysBin\clang.exe" -O2 -municode (Join-Path $root "scripts\windres_shim.c") -o $shim
  if ($LASTEXITCODE -ne 0) { throw "failed to build windres shim" }
}

if (-not (Test-Path "node_modules")) {
  npm install
  if ($LASTEXITCODE -ne 0) { throw "npm install failed" }
}

Write-Host "==> building frontend"
npm run build
if ($LASTEXITCODE -ne 0) { throw "frontend build failed" }

Write-Host "==> building Rust release binary"
cargo build --release --manifest-path src-tauri/Cargo.toml
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

$releaseDir = Join-Path $root "release"
New-Item -ItemType Directory -Force $releaseDir | Out-Null
Copy-Item -Force "src-tauri\target\release\aurorec.exe" (Join-Path $releaseDir "AuroRec.exe")
$webviewLoader = "src-tauri\target\release\WebView2Loader.dll"
if (Test-Path $webviewLoader) {
  Copy-Item -Force $webviewLoader (Join-Path $releaseDir "WebView2Loader.dll")
} else {
  Write-Warning "WebView2Loader.dll was not found under src-tauri\target\release; copy it next to AuroRec.exe before distributing."
}
Write-Host "==> done: $releaseDir\AuroRec.exe"
