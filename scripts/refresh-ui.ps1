# GPUI Kit 1.0.0 is only needed when refreshing the native host's UI assets.
param([string]$Linker,[switch]$Offline)
$ErrorActionPreference='Stop'
$project=Join-Path $PSScriptRoot 'gpui-kit/Cargo.toml'
$settings=@('--manifest-path',$project,'--locked')
if ($Offline){$settings+='--offline'}
$target=(& cargo metadata @settings --format-version 1 --no-deps|ConvertFrom-Json).target_directory
if(!$target){throw 'No UI build directory'}
$dest=Join-Path $target 'pvplayer-ui'
$flags=@()
if($Linker){
    $flags=@('--','-C',"linker=$Linker",'-C','link-self-contained=no')
}
& cargo rustc @settings @flags
if ($LASTEXITCODE){throw 'GPUI Kit build failed'}
& (Join-Path $target 'debug/pvplayer-ui-assets.exe') $dest
if ($LASTEXITCODE){throw 'Asset export failed'}
& node (Join-Path $PSScriptRoot 'import-lucide.cjs') $dest
if ($LASTEXITCODE){throw 'SVG conversion failed'}
Get-FileHash "$PSScriptRoot/../assets/gpui-icons.rs","$PSScriptRoot/../assets/gpui-scale.rs"
