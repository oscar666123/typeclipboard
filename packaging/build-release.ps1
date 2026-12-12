param([string]$Version)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$manifest = Join-Path $repoRoot "Cargo.toml"
$metadata = cargo metadata --manifest-path $manifest --no-deps --locked --format-version 1 | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed" }
if ([string]::IsNullOrWhiteSpace($Version)) { $Version = $metadata.packages[0].version }
if ($Version -notmatch '^\d+\.\d+\.\d+(\.\d+)?$') { throw "Use a three- or four-part numeric version." }

$target = "x86_64-pc-windows-msvc"
$previousVersion = $env:TYPECLIPBOARD_VERSION
try {
    $env:TYPECLIPBOARD_VERSION = $Version
    cargo build --manifest-path $manifest --target $target --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
} finally {
    $env:TYPECLIPBOARD_VERSION = $previousVersion
}
$exe = Join-Path $metadata.target_directory "$target\release\TypeClipboard.exe"
$artifacts = Join-Path $repoRoot "artifacts"
New-Item -ItemType Directory -Force -Path $artifacts | Out-Null
$zip = Join-Path $artifacts "TypeClipboard-Portable-v$Version.zip"
Compress-Archive -LiteralPath $exe -DestinationPath $zip -Force
Get-Item -LiteralPath $zip | Select-Object FullName, Length
