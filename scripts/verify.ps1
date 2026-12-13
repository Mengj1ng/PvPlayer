# Serial tests to avoid concurrent decoders skewing benchmark measurements.
param([switch]$Stress, [ValidateRange(1,40)][int]$Seconds=6, [string]$ReferenceClip)
$ErrorActionPreference='Stop'
$oldRequire=$env:PV_REQUIRE_HDR
$oldReference=$env:MP_MOTION_FILE
if ($ReferenceClip) {
    $ReferenceClip=(Get-Item -LiteralPath $ReferenceClip -ErrorAction Stop).FullName
    if (![IO.File]::Exists($ReferenceClip)) {throw 'Expected a local 4K60 ProRes file'}
}
$oldBench=$env:MPLAYER_BENCH
$oldExtra=$env:MPLAYER_EXTRA
$oldDuration=$env:MPLAYER_SECONDS
Push-Location "$PSScriptRoot/.."
try {
    & "$PSScriptRoot/runtime.ps1"
    if (!(Test-Path 'samples/alpha-4444.mov')) {throw 'Run scripts/fixtures.ps1 first'}
    if (!(Test-Path 'samples/extra/hdr10.mp4')) {throw 'Run scripts/extra-fixtures.ps1 first'}
    $env:MPLAYER_EXTRA='1'
    $env:MPLAYER_BENCH=$null
    if ($Stress) {
        if (!(Test-Path 'samples/stress/8k24.mp4')) {throw 'Run scripts/stress-fixtures.ps1 first'}
        $env:MPLAYER_BENCH='1'
    }
    $env:MPLAYER_SECONDS="$Seconds"
    $env:MP_MOTION_FILE=$ReferenceClip
    if ($ReferenceClip) {
        # Optimized players only look next to their executable for the pinned DLL.
        # Ask Cargo for the real locations, including toolchains with hashed output paths.
        $artifacts = & cargo test --release --locked --no-run --message-format=json
        if ($LASTEXITCODE) { throw 'Release test build failed' }
        $destinations = $artifacts | ForEach-Object {
            $item = $_ | ConvertFrom-Json
            if ($item.executable -and $item.profile.test) { Split-Path -Parent $item.executable }
        } | Sort-Object -Unique
        if (!$destinations) { throw 'Missing test executables' }
        foreach ($folder in $destinations) {
            Copy-Item -LiteralPath 'vendor/libmpv/libmpv-2.dll' -Destination $folder -Force
            $dir=(& cargo metadata --no-deps --format-version 1 --locked |ConvertFrom-Json).target_directory
            if(Test-Path "$dir/release/PvScopes.dll"){
                $env:PV_REQUIRE_HDR='1'
                Copy-Item "$dir/release/PvScopes.dll" $folder -Force
                New-Item "$folder/shaders" -ItemType Directory -Force|Out-Null
                Copy-Item "$dir/release/shaders/*" "$folder/shaders" -Force
            }
        }
        & cargo test --locked --release -- --include-ignored --nocapture --test-threads=1
    } else {
        & cargo test --locked -- --include-ignored --nocapture --test-threads=1
    }
    if ($LASTEXITCODE) {throw 'Regression tests failed'}
} finally {
    Pop-Location
    $env:PV_REQUIRE_HDR=$oldRequire
    $env:MP_MOTION_FILE=$oldReference
    $env:MPLAYER_EXTRA=$oldExtra
    $env:MPLAYER_BENCH=$oldBench
    $env:MPLAYER_SECONDS=$oldDuration
}
