# Build and package the Windows x64 executable with its license notices.
param(
    [ValidatePattern('^[0-9a-fA-F]{40}$')]
    [string]$SigningCertificateThumbprint,
    [string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (!$OutputDirectory) { $OutputDirectory = Join-Path $root 'dist' }
$OutputDirectory = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$target = 'x86_64-pc-windows-msvc'
$archiveName = 'Programming-with-anything-Portable-Windows-x64.zip'
Push-Location $root
try {
    cargo build --release --locked --target $target --target-dir target
    if ($LASTEXITCODE -ne 0) { throw "Cargo build failed ($LASTEXITCODE)." }

    $dist = New-Item -ItemType Directory -Force $OutputDirectory
    $archive = Join-Path $dist.FullName $archiveName
    $exe = Join-Path $dist.FullName 'programming-with-anything.exe'
    Copy-Item -LiteralPath (Join-Path $root "target\$target\release\programming-with-anything.exe") -Destination $exe -Force
    if ($SigningCertificateThumbprint) {
        $signTool = (Get-Command signtool.exe -ErrorAction Stop).Source
        & $signTool sign /sha1 $SigningCertificateThumbprint /fd SHA256 /tr https://timestamp.digicert.com /td SHA256 $exe
        if ($LASTEXITCODE -ne 0) { throw "SignTool failed ($LASTEXITCODE)." }
        $signature = Get-AuthenticodeSignature -FilePath $exe
        if ($signature.Status -ne 'Valid' -or !$signature.TimeStamperCertificate -or
            $signature.SignerCertificate.Thumbprint -ne $SigningCertificateThumbprint) {
            throw 'The executable does not have the requested trusted, timestamped signature.'
        }
    }
    $files = @(
        $exe
        (Join-Path $root 'LICENSE')
        (Join-Path $root 'NOTICE')
        (Join-Path $root 'THIRD-PARTY-NOTICES.txt')
        (Join-Path $root 'docs/licenses/REA-MIT.txt')
    )
    Compress-Archive -LiteralPath $files -DestinationPath $archive -Force
    $checksums = foreach ($path in @($archive, $exe)) {
        $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $(Split-Path -Leaf $path)"
    }
    [System.IO.File]::WriteAllText((Join-Path $dist.FullName 'SHA256SUMS.txt'), ([string]::Join("`n", $checksums) + "`n"))
    Write-Host "Portable package: $archive"
} finally {
    Pop-Location
}
