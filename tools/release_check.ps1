# Pre-release gate for m7s-rs.
# Usage:
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools/release_check.ps1 -Version 1.0.0
param(
  [Parameter(Mandatory = $true)][string]$Version,
  [switch]$SkipTests
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo
$rust = 'rustup'
$rustArgs = @('run', '1.94-x86_64-pc-windows-msvc', 'cargo')

$manifest = Get-Content Cargo.toml -Raw
if ($manifest -notmatch "version = `"$([regex]::Escape($Version))`"") {
  throw "Cargo.toml version does not match $Version"
}
Write-Host "release_check: version $Version"

& $rust @rustArgs fmt --all -- --check
if ($LASTEXITCODE -ne 0) { throw 'cargo fmt failed' }

& $rust @rustArgs clippy --workspace --all-targets --offline -- -D warnings
if ($LASTEXITCODE -ne 0) { throw 'clippy failed' }

if (-not $SkipTests) {
  & $rust @rustArgs test --workspace --offline
  if ($LASTEXITCODE -ne 0) { throw 'tests failed' }
}

$dirty = git status --porcelain
if ($dirty) {
  Write-Host $dirty
  throw 'working tree is not clean'
}

Write-Host 'release_check: READY'
