#!/usr/bin/env pwsh
# Definition of done: every gate must pass before a task counts as finished. -Part runs one half of
# them, so that GitHub can run both at the same time.
param([ValidateSet('all', 'lint', 'test')] [string] $Part = 'all')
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

# Many tests hardly compute but wait for the real clock, so more run at once than GitHub has cores.
$testThreads = [Math]::Max(16, [Environment]::ProcessorCount)
# These wait as well, but also draw windows; run that way they are now and then too late.
$sensitiveTest = 'app'

function Invoke-Tests {
    $metadata = cargo metadata --no-deps --locked --format-version 1 | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { return }
    $files = ($metadata.packages.targets | Where-Object { $_.kind -contains 'test' }).name | Sort-Object -Unique
    $others = $files | Where-Object { $_ -ne $sensitiveTest } | ForEach-Object { '--test'; $_ }
    cargo test --workspace --locked --all-features --lib --bins $others -- --test-threads $testThreads
    if ($LASTEXITCODE -ne 0) { return }
    cargo test --workspace --locked --all-features --test $sensitiveTest
    if ($LASTEXITCODE -ne 0) { return }
    cargo test --workspace --locked --all-features --doc
}

# The scan tool runs on the PowerShell that comes with Windows as well.
function Invoke-ScanToolTests {
    pwsh -NoProfile -File tools/denon_scan.tests.ps1
    if ($LASTEXITCODE -ne 0 -or -not $IsWindows) { return }
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools/denon_scan.tests.ps1
}

# Each program ships only its own licence list, and each must be complete.
function Test-Licences {
    $androidTargets = '--target', 'aarch64-linux-android', '--target', 'x86_64-linux-android'
    $programs = [ordered]@{ 'denon-desktop' = @(); 'denon-cli' = @(); 'denon-mobile' = $androidTargets }
    foreach ($program in $programs.GetEnumerator()) {
        $list = Join-Path ([IO.Path]::GetTempPath()) "$($program.Key)-licences.txt"
        $targets = $program.Value
        cargo about generate --fail --locked --manifest-path "crates/$($program.Key)/Cargo.toml" @targets about.hbs -o $list
        if ($LASTEXITCODE -ne 0) { return }
    }
}

$gates = @(
    @{ Part = 'lint'; Name = 'fmt'; Command = { cargo fmt --all --check } },
    @{ Part = 'lint'; Name = 'no aws-lc'; Command = { Assert-CrateAbsent 'aws-lc-sys' } },
    @{ Part = 'lint'; Name = 'clippy'; Command = { cargo clippy --workspace --all-targets --locked -- -D warnings } },
    @{ Part = 'test'; Name = 'test'; Command = { Invoke-Tests } },
    @{ Part = 'lint'; Name = 'audit'; Command = { cargo audit } },
    @{ Part = 'lint'; Name = 'scan tool'; Command = { Invoke-ScanToolTests } },
    @{ Part = 'lint'; Name = 'licences'; Command = { Test-Licences } }
)

foreach ($gate in $gates | Where-Object { $Part -in 'all', $_.Part }) {
    Write-Host "== gate: $($gate.Name)" -ForegroundColor Cyan
    & $gate.Command
    if ($LASTEXITCODE -ne 0) {
        Write-Host "GATE RED: $($gate.Name) failed" -ForegroundColor Red
        exit 1
    }
}

Write-Host 'GATE GREEN' -ForegroundColor Green
exit 0
