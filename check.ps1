#!/usr/bin/env pwsh
# Definition of done: every gate must pass before a task counts as finished. -Part runs one part of
# them, so that GitHub can run all at the same time. Together they leave the Android app out while
# nothing it is made of differs from origin/main; '-Part android' always checks it.
param([ValidateSet('all', 'lint', 'test', 'android')] [string] $Part = 'all')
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

# What the Android app is made of. The desktop program and the command line are no part of it.
$androidSources = 'android', 'crates', ':(exclude)crates/denon-desktop', ':(exclude)crates/denon-cli',
    'Cargo.toml', 'Cargo.lock', '.cargo', 'about.*', 'check.ps1'

function Test-AndroidChanged {
    git rev-parse --verify --quiet origin/main | Out-Null
    if ($LASTEXITCODE -ne 0) { return $true }
    $changed = git diff --name-only origin/main -- $androidSources
    if ($LASTEXITCODE -ne 0) { return $true }
    $new = git ls-files --others --exclude-standard -- $androidSources
    return [bool] ($changed -or $new)
}

# The versions stand in one file, which Gradle and the ci workflow read as well.
function Get-AndroidVersion([string] $name) {
    $line = Select-String -Path android/gradle/libs.versions.toml -Pattern "^$name = `"(.+)`"$"
    return $line.Matches[0].Groups[1].Value
}

function Assert-AndroidSdk {
    if (-not $env:ANDROID_HOME -and $IsWindows) { $env:ANDROID_HOME = "$env:LOCALAPPDATA\Android\Sdk" }
    $needed = "platforms/android-$(Get-AndroidVersion compileSdk).0", "ndk/$(Get-AndroidVersion ndk)"
    $missing = $needed | Where-Object { -not $env:ANDROID_HOME -or -not (Test-Path (Join-Path $env:ANDROID_HOME $_)) }
    foreach ($item in $missing) { Write-Host "missing in the Android SDK at '$env:ANDROID_HOME': $item" }
    $global:LASTEXITCODE = if ($missing) { 1 } else { 0 }
}

# Only a build for Android sees the code that hands the app over to its certificate check.
function Invoke-AndroidClippy {
    $env:ANDROID_NDK_HOME = Join-Path $env:ANDROID_HOME "ndk/$(Get-AndroidVersion ndk)"
    $platform = Get-AndroidVersion minSdk
    cargo ndk --target arm64-v8a --platform $platform clippy --locked --package denon-mobile --lib -- -D warnings
}

# Building the release also checks the licences and that both halves of the certificate check match.
function Invoke-AndroidBuild {
    $wrapper = if ($IsWindows) { './android/gradlew.bat' } else { './android/gradlew' }
    & $wrapper --project-dir android --console=plain ktlintCheck :app:lintRelease :app:testDebugUnitTest :app:assembleRelease
}

$gates = @(
    @{ Part = 'lint'; Name = 'fmt'; Command = { cargo fmt --all --check } },
    @{ Part = 'lint'; Name = 'no aws-lc'; Command = { Assert-CrateAbsent 'aws-lc-sys' } },
    @{ Part = 'lint'; Name = 'clippy'; Command = { cargo clippy --workspace --all-targets --locked -- -D warnings } },
    @{ Part = 'test'; Name = 'test'; Command = { Invoke-Tests } },
    @{ Part = 'lint'; Name = 'audit'; Command = { cargo audit } },
    @{ Part = 'lint'; Name = 'scan tool'; Command = { Invoke-ScanToolTests } },
    @{ Part = 'lint'; Name = 'licences'; Command = { Test-Licences } },
    @{ Part = 'android'; Name = 'Android SDK'; Command = { Assert-AndroidSdk } },
    @{ Part = 'android'; Name = 'Android clippy'; Command = { Invoke-AndroidClippy } },
    @{ Part = 'android'; Name = 'Android app'; Command = { Invoke-AndroidBuild } }
)

$chosen = if ($Part -eq 'all') { @('lint', 'test') } else { @($Part) }
if ($Part -eq 'all' -and (Test-AndroidChanged)) { $chosen += 'android' }

foreach ($gate in $gates | Where-Object { $_.Part -in $chosen }) {
    Write-Host "== gate: $($gate.Name)" -ForegroundColor Cyan
    & $gate.Command
    if ($LASTEXITCODE -ne 0) {
        Write-Host "GATE RED: $($gate.Name) failed" -ForegroundColor Red
        exit 1
    }
}

Write-Host 'GATE GREEN' -ForegroundColor Green
exit 0
