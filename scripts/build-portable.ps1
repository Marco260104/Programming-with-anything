# Build and package the Windows x64 executable with its license notices.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$target = 'x86_64-pc-windows-msvc'
$archiveName = 'Programming-with-anything-Portable-Windows-x64.zip'
Push-Location $root
try {
    cargo build --release --locked --target $target --target-dir target
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed ($LASTEXITCODE)." }

    $dist = New-Item -ItemType Directory -Force (Join-Path $root 'dist')
    $archive = Join-Path $dist.FullName $archiveName
    $files = @(
        (Join-Path $root "target\$target\release\programming-with-anything.exe")
        (Join-Path $root 'LICENSE')
        (Join-Path $root 'NOTICE')
        (Join-Path $root 'THIRD-PARTY-NOTICES.txt')
    )
    Compress-Archive -LiteralPath $files -DestinationPath $archive -Force
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    [System.IO.File]::WriteAllText((Join-Path $dist.FullName 'SHA256SUMS.txt'), "$hash  $archiveName`n")
    Write-Host "Portable package: $archive"
} finally {
    Pop-Location
}
