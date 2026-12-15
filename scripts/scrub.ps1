# Run after scripts/build.ps1. Only synthetic fixtures are generated here.
[CmdletBinding()]
param([switch]$Short,[switch]$Cold,[switch]$WithStrip,[switch]$Mov,[switch]$Pair)
$ErrorActionPreference = 'Stop'
$previous = @{}
foreach($key in 'PV_MOTION_BENCH','PV_DRAG_TEST','PV_DELAY_MS','PV_DRAG_STRIP','PV_PAIR_TEST'){
    $previous[$key]=[Environment]::GetEnvironmentVariable($key)
}
Push-Location "$PSScriptRoot/.."
try {
    $ff=(Get-Command ffmpeg -CommandType Application | Select-Object -First 1).Source
    $dir='samples/stress'
    New-Item -ItemType Directory -Force $dir | Out-Null
    $shortPath="$dir/scrub60.mp4"
    $longPath="$dir/pv98.mp4"
    if(!(Test-Path -LiteralPath $shortPath)){
        & $ff -v error -nostdin -n -f lavfi -i 'testsrc2=size=1920x1080:rate=60:duration=16' -c:v libx264 -preset veryfast -crf 20 -pix_fmt yuv420p -g 240 -keyint_min 240 -sc_threshold 0 -bf 3 -movflags +faststart $shortPath
        if($LASTEXITCODE){throw 'H.264 fixture generation failed'}
    }
    if(!$Short -and !(Test-Path -LiteralPath $longPath)){
        & $ff -v error -nostdin -n -stream_loop 6 -i $shortPath -f lavfi -i 'sine=frequency=440:sample_rate=48000' -t 98 -c:v copy -c:a aac -movflags +faststart $longPath
        if($LASTEXITCODE){throw 'MP4 with audio generation failed'}
    }
    $artifacts = & cargo test --release --locked --bin pvplayer --no-run --message-format=json
    if($LASTEXITCODE){throw 'Test build failed'}
    $test=$artifacts | ForEach-Object {$_ | ConvertFrom-Json} | Where-Object executable |
        Select-Object -ExpandProperty executable -First 1
    if(!$test){throw 'Test executable not found'}
    $dest=Split-Path $test
    Copy-Item -LiteralPath 'vendor/libmpv/libmpv-2.dll' -Destination $dest -Force
    $env:PV_MOTION_BENCH='1'
    $env:PV_DRAG_TEST=if($Short){'stress/scrub60.mp4'}else{'stress/pv98.mp4'}
    if($Mov){
        # Preserve the elementary stream and timestamps to isolate the container change.
        $movPath=[IO.Path]::ChangeExtension($env:PV_DRAG_TEST,'mov')
        if(!(Test-Path -LiteralPath "samples/$movPath")){
            & $ff -v error -nostdin -n -i "samples/$env:PV_DRAG_TEST" -map 0 -c copy "samples/$movPath"
            if($LASTEXITCODE){throw 'MOV remux failed'}
        }
        $env:PV_DRAG_TEST=$movPath
    }
    $env:PV_PAIR_TEST=if($Pair){'1'}else{$null}
    $env:PV_DELAY_MS=if($Cold){'0'}elseif($Short){'5000'}else{'20000'}
    $env:PV_DRAG_STRIP=if($WithStrip){'1'}else{$null}
    $log=& cargo test --release --locked --bin pvplayer hidden_window -- --ignored --nocapture 2>&1 |
        ForEach-Object {"$_"}
    $log
    if($LASTEXITCODE){throw 'Timeline test failed'}
    if($Short -and $Cold -and !($log -match 'MOTION .*proxies=[1-9]')){
        throw 'Cold short-clip drag starved the independent preview worker'
    }
    if($env:PV_PAIR_TEST){
        if(@($log -match 'MOTION .*error_frames=').Count -ne 3){throw 'Incomplete paired test'}
    }elseif(!($log -match 'HELD fast=true cached=[1-9]')){
        throw 'No usable preview frames. Verify FFmpeg and local fixtures.'
    }
} finally {
    foreach($key in $previous.Keys){
        if($null -eq $previous[$key]){Remove-Item -LiteralPath "Env:$key" -ErrorAction SilentlyContinue}
        else{[Environment]::SetEnvironmentVariable($key,$previous[$key])}
    }
    Pop-Location
}
