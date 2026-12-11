# Builds the release app and the per-user Windows installer that embeds it.
# Output: dist\Programming-with-anything-Setup-x64.exe and its SHA256SUMS.txt
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
cargo build --release --locked -p programming-with-anything
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$env:PWA_APP_EXE = Join-Path $root 'target\release\programming-with-anything.exe'
cargo build --release --locked -p programming-with-anything-setup
if ($LASTEXITCODE) { exit $LASTEXITCODE }
New-Item -ItemType Directory -Force (Join-Path $root 'dist') | Out-Null
$setup = Join-Path $root 'dist\Programming-with-anything-Setup-x64.exe'
Copy-Item (Join-Path $root 'target\release\programming-with-anything-setup.exe') $setup -Force
$hash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
Set-Content -Encoding ascii (Join-Path $root 'dist\SHA256SUMS.txt') "$hash  Programming-with-anything-Setup-x64.exe"
Write-Host "Installer: $setup"
