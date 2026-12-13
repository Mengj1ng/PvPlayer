# Serial tests to avoid concurrent decoders skewing benchmark measurements.
param([switch]$Stress, [ValidateRange(1,40)][int]$Seconds=6)
$ErrorActionPreference='Stop'
$oldBench=$env:LUMA_BENCH
$oldExtra=$env:LUMA_EXTRA
$oldDuration=$env:LUMA_SECONDS
Push-Location "$PSScriptRoot/.."
try {
    & "$PSScriptRoot/runtime.ps1"
    if (!(Test-Path 'samples/alpha-4444.mov')) {throw 'Run scripts/fixtures.ps1 first'}
    if (!(Test-Path 'samples/extra/hdr10.mp4')) {throw 'Run scripts/extra-fixtures.ps1 first'}
    $env:LUMA_EXTRA='1'
    $env:LUMA_BENCH=$null
    if ($Stress) {
        if (!(Test-Path 'samples/stress/8k24.mp4')) {throw 'Run scripts/stress-fixtures.ps1 first'}
        $env:LUMA_BENCH='1'
    }
    $env:LUMA_SECONDS="$Seconds"
    & cargo test --locked -- --include-ignored --nocapture --test-threads=1
    if ($LASTEXITCODE) {throw 'Regression tests failed'}
} finally {
    Pop-Location
    $env:LUMA_EXTRA=$oldExtra
    $env:LUMA_BENCH=$oldBench
    $env:LUMA_SECONDS=$oldDuration
}
