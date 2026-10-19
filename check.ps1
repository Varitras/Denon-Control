#!/usr/bin/env pwsh
# Definition of done: every gate must pass before a task counts as finished.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

$gates = @(
    @{ Name = 'fmt'; Command = { cargo fmt --all --check } },
    @{ Name = 'clippy'; Command = { cargo clippy --workspace --all-targets --locked -- -D warnings } },
    @{ Name = 'test'; Command = { cargo test --workspace --locked --all-features } },
    @{ Name = 'audit'; Command = { cargo audit } }
)

foreach ($gate in $gates) {
    Write-Host "== gate: $($gate.Name)" -ForegroundColor Cyan
    & $gate.Command
    if ($LASTEXITCODE -ne 0) {
        Write-Host "GATE RED: $($gate.Name) failed" -ForegroundColor Red
        exit 1
    }
}

# Replace with: cargo about generate --fail about.hbs -o $env:TEMP\denon-licences.html
Write-Host 'SKIPPED: licence gate (configured in Task 13)' -ForegroundColor Yellow

Write-Host 'GATE GREEN' -ForegroundColor Green
exit 0
