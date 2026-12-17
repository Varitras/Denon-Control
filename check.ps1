#!/usr/bin/env pwsh
# Definition of done: every gate must pass before a task counts as finished.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

# aws-lc-rs builds C code and needs CMake and NASM on Windows; rustls must stay on ring.
function Assert-CrateAbsent([string] $crate) {
    $tree = cargo tree --workspace --all-features --target all -e normal,build,dev --locked -i $crate 2>&1 | Out-String
    $absent = ($LASTEXITCODE -ne 0) -and ($tree -match 'did not match any packages')
    if (-not $absent) {
        Write-Host $tree
        Write-Host "$crate is in the dependency tree (or cargo tree failed)"
    }
    $global:LASTEXITCODE = if ($absent) { 0 } else { 1 }
}

# The scan tool runs on the PowerShell that comes with Windows as well.
function Invoke-ScanToolTests {
    pwsh -NoProfile -File tools/denon_scan.tests.ps1
    if ($LASTEXITCODE -ne 0 -or -not $IsWindows) { return }
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/denon_scan.tests.ps1
}

$gates = @(
    @{ Name = 'fmt'; Command = { cargo fmt --all --check } },
    @{ Name = 'no aws-lc'; Command = { Assert-CrateAbsent 'aws-lc-sys' } },
    @{ Name = 'clippy'; Command = { cargo clippy --workspace --all-targets --locked -- -D warnings } },
    @{ Name = 'test'; Command = { cargo test --workspace --locked --all-features } },
    @{ Name = 'audit'; Command = { cargo audit } },
    @{ Name = 'scan tool'; Command = { Invoke-ScanToolTests } },
    @{ Name = 'licences'; Command = { cargo about generate --fail --workspace about.hbs -o (Join-Path ([IO.Path]::GetTempPath()) 'denon-licences.txt') } }
)

foreach ($gate in $gates) {
    Write-Host "== gate: $($gate.Name)" -ForegroundColor Cyan
    & $gate.Command
    if ($LASTEXITCODE -ne 0) {
        Write-Host "GATE RED: $($gate.Name) failed" -ForegroundColor Red
        exit 1
    }
}

Write-Host 'GATE GREEN' -ForegroundColor Green
exit 0
