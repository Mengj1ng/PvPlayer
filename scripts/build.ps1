param([switch]$MediaTests, [switch]$Package, [string]$OutDir, [string]$ReferenceClip, [switch]$Stress)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
if (!$OutDir) { $OutDir = Join-Path $root 'dist/PvPlayer-x64' }
if ($Package -and !(Test-Path "$root/samples/charts/meter.csv")){throw 'Run scripts/reference.ps1 first'}
if ($Package -and !$ReferenceClip) {
    throw 'Packaging requires -ReferenceClip with a high bitrate 4K60 ProRes 422 MOV. Run build.ps1 without -Package for a development build.'
}
if ($ReferenceClip) { $ReferenceClip=(Get-Item -LiteralPath $ReferenceClip).FullName }
function Invoke-Cargo {
    & cargo @args
    if ($LASTEXITCODE) { throw "cargo $args failed" }
}
Push-Location $root
try {
    & "$PSScriptRoot/runtime.ps1"
    if($Package -or $env:PV_CLANG){ & "$PSScriptRoot/scopes.ps1" }
    if ($Package) {
        & "$PSScriptRoot/check-scopes.ps1"
        & "$PSScriptRoot/check-scopes.ps1" -Warp
    }
    Invoke-Cargo fmt --check
    Invoke-Cargo clippy --locked --all-targets '--' -D warnings
    if ($ReferenceClip -or $Stress) {
        & "$PSScriptRoot/verify.ps1" -ReferenceClip $ReferenceClip -Stress:$Stress
    } elseif ($MediaTests) {
        Invoke-Cargo test --locked '--' --include-ignored --test-threads=1
    } else {
        Invoke-Cargo test --locked
        Invoke-Cargo test --locked --lib loads_the_dll '--' --ignored
    }
    Invoke-Cargo build --release --locked
    $targetDir = (& cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json).target_directory
    if (!$targetDir) { throw 'Invalid cargo target directory' }
    $exe = Join-Path $targetDir 'release/pvplayer.exe'
    $dll = 'vendor/libmpv/libmpv-2.dll'
    Copy-Item $dll (Join-Path $targetDir 'release/libmpv-2.dll') -Force
    if ($Package) {
        Invoke-Cargo build --release --locked --example pvcheck
        New-Item -ItemType Directory -Force $OutDir | Out-Null
        Copy-Item $exe (Join-Path $OutDir 'PvPlayer.exe') -Force
        Copy-Item (Join-Path $targetDir 'release/examples/pvcheck.exe') (Join-Path $OutDir 'PvCheck.exe') -Force
        Copy-Item "$targetDir/release/PvScopes.dll" $OutDir -Force
        $shaders=Join-Path $OutDir 'shaders'
        New-Item -ItemType Directory -Force $shaders|Out-Null
        Copy-Item 'native/HDRScopes/shaders/*','native/video.hlsl' $shaders -Force
        $charts=Join-Path $OutDir 'charts'
        New-Item -ItemType Directory -Force $charts | Out-Null
        Copy-Item 'assets/ACES2-sRGB.cube' $charts -Force
        foreach ($file in '709-tv.mkv','709-pc.mkv','2020-pq.mkv','2020-hlg.mkv','meter.csv'){
            Copy-Item -LiteralPath (Join-Path 'samples/charts' $file) -Destination $charts -Force
        }
        Copy-Item $dll,'assets/PvPlayer.ico','README.md','README.en.md','THIRD_PARTY.md' $OutDir -Force
        & "$PSScriptRoot/ffmpeg.ps1" -OutDir $OutDir
        & "$PSScriptRoot/integration-package.ps1" -OutDir $OutDir
        foreach ($dir in 'notices','docs') {
            $to = Join-Path $OutDir $dir
            New-Item -ItemType Directory -Force $to | Out-Null
            Copy-Item "$dir/*" $to -Force
        }
        # Include the exact application sources being built. Do not copy media, local settings or Git data.
        $source = Join-Path $OutDir 'source'
        New-Item -ItemType Directory -Force $source | Out-Null
        Copy-Item 'Cargo.toml','Cargo.lock','skills-lock.json','build.rs','README.md','README.en.md','CHANGELOG.md','THIRD_PARTY.md','.gitignore','.gitattributes' $source -Force
        foreach ($dir in 'src','assets','examples','native','tests','proptest-regressions','scripts','notices','docs') {
            $to = Join-Path $source $dir
            New-Item -ItemType Directory -Force $to | Out-Null
            Copy-Item "$dir/*" $to -Recurse -Force
        }
        New-Item -ItemType Directory -Force "$source/.github/workflows" | Out-Null
        Copy-Item '.github/workflows/*.yml' "$source/.github/workflows" -Force
        if (Test-Path 'samples/alpha-4444.mov') { Copy-Item 'samples/alpha-4444.mov' $OutDir -Force }
        & "$PSScriptRoot/checksums.ps1" -OutDir $OutDir
        Write-Host "Output $OutDir"
    }
} finally { Pop-Location }
