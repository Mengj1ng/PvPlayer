param([switch]$MediaTests, [switch]$Package, [string]$OutDir, [string]$ReferenceClip, [switch]$Stress)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
if (!$OutDir) { $OutDir = Join-Path $root 'dist/Mplayer-x64' }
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
    $exe = Join-Path $targetDir 'release/mplayer.exe'
    $dll = 'vendor/libmpv/libmpv-2.dll'
    Copy-Item $dll (Join-Path $targetDir 'release/libmpv-2.dll') -Force
    if ($Package) {
        New-Item -ItemType Directory -Force $OutDir | Out-Null
        Copy-Item $exe (Join-Path $OutDir 'Mplayer.exe') -Force
        Copy-Item $dll,'assets/Mplayer.ico','README.md','THIRD_PARTY.md' $OutDir -Force
        foreach ($dir in 'notices','docs') {
            $to = Join-Path $OutDir $dir
            New-Item -ItemType Directory -Force $to | Out-Null
            Copy-Item "$dir/*" $to -Force
        }
        # Include the exact application sources being built. Do not copy media, local settings or Git data.
        $source = Join-Path $OutDir 'source'
        New-Item -ItemType Directory -Force $source | Out-Null
        Copy-Item 'Cargo.toml','Cargo.lock','skills-lock.json','build.rs','README.md','CHANGELOG.md','THIRD_PARTY.md','.gitignore','.gitattributes' $source -Force
        foreach ($dir in 'src','assets','tests','scripts','notices','docs') {
            $to = Join-Path $source $dir
            New-Item -ItemType Directory -Force $to | Out-Null
            Copy-Item "$dir/*" $to -Recurse -Force
        }
        if (Test-Path 'samples/alpha-4444.mov') { Copy-Item 'samples/alpha-4444.mov' $OutDir -Force }
        Get-ChildItem -Path $OutDir -File | Where-Object Extension -in '.exe','.dll','.mov','.ico' |
            ForEach-Object { (Get-FileHash -LiteralPath $_.FullName).Hash + '  ' + $_.Name } |
            Set-Content -Encoding ascii (Join-Path $OutDir 'SHA256SUMS.txt')
        Write-Host "Output $OutDir"
    }
} finally { Pop-Location }
