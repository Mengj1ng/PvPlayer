# Run after scripts/verify.ps1 has staged the native dependencies.
param([string]$Ffmpeg='ffmpeg')
$ErrorActionPreference='Stop'
Push-Location "$PSScriptRoot/.."
$file=Join-Path ([IO.Path]::GetTempPath()) ("PvPlayer-"+[guid]::NewGuid()+".mov")
$prev=$env:PV_LONG_SCRUB
$bench=$env:PV_MOTION_BENCH
$prevPath=$env:PATH
try {
    $exe=(Get-Command $Ffmpeg -CommandType Application | Select-Object -First 1).Source
    $env:PATH=(Split-Path $exe)+";"+$env:PATH
    & $exe -nostdin -v error -n -f lavfi -i "nullsrc=s=160x90:r=24000/1001:d=320,geq=lum='16+mod(N,16)*14':cb=128:cr=128" -c:v mpeg4 -q:v 2 -bf 2 -g 60 -color_range tv -colorspace bt709 -color_trc bt709 -color_primaries bt709 $file
    if($LASTEXITCODE){throw 'Failed to create numbered frames'}
    $env:PV_LONG_SCRUB=$file
    $env:PV_MOTION_BENCH='1'
    & cargo test --release --locked --bin pvplayer hidden_window -- --ignored --nocapture
    if($LASTEXITCODE){throw 'Timeline regression'}
} finally {
    $env:PV_MOTION_BENCH=$bench
    $env:PV_LONG_SCRUB=$prev
    $env:PATH=$prevPath
    if(Test-Path -LiteralPath $file){Remove-Item -LiteralPath $file}
    Pop-Location
}
