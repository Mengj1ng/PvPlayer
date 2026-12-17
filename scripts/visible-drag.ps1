# PowerShell 7, interactive Windows desktop. Escape cancels each trace.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Player,
    [Parameter(Mandatory)][string]$File,
    [int][ValidateRange(0,70)]$Duty=0,
    [int][ValidateRange(300,25000)]$Warmup=14500,
    [int][ValidateRange(2000,12000)]$Duration=5500,
    [switch]$Markers,
    [string]$OutputDir,
    [string]$Clang=$env:PV_CLANG
)
$ErrorActionPreference='Stop'
if(!$IsWindows -or ![Environment]::UserInteractive){throw 'Run on an interactive Windows desktop'}
if(!$Clang){throw 'Specify LLVM-MinGW clang++.exe via -Clang'}
$src=(Get-Item -LiteralPath $Player).DirectoryName
$clip=(Get-Item -LiteralPath $File).FullName
if(!$OutputDir){$OutputDir=Join-Path ($env:CARGO_TARGET_DIR ?? "$PSScriptRoot/../target") 'visible'}
$OutputDir=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDir)
$meter=Join-Path $OutputDir ("run-"+[guid]::NewGuid().ToString('N'))
$meter=[IO.Directory]::CreateDirectory($meter).FullName
Write-Host "Results in $meter"
$visbin="$meter/meter.exe"
$stage="$meter/player"
[void][IO.Directory]::CreateDirectory($stage)
$refpath="$meter/video.gray"
$staged=@('PvPlayer.exe','libmpv-2.dll','ffmpeg.exe','ffprobe.exe')
try{
    if([IO.Path]::GetFileName($Player) -ine 'PvPlayer.exe'){throw 'Point -Player at the packaged PvPlayer.exe'}
    foreach($name in $staged){Copy-Item -LiteralPath (Join-Path $src $name) -Destination $stage}
    $media=& "$stage/ffprobe.exe" -v error -select_streams v:0 -show_entries stream=width,height,sample_aspect_ratio,r_frame_rate,avg_frame_rate,duration,nb_frames -of json $clip|ConvertFrom-Json
    $s=$media.streams[0]
    if($LASTEXITCODE -or !$s -or $s.width*9 -ne $s.height*16 -or $s.sample_aspect_ratio -notin @('1:1',$null,'N/A')){throw 'Needs square pixel 16:9 SDR video'}
    $ref='markers'
    if(!$Markers){
        & "$stage/ffmpeg.exe" -nostdin -v error -i $clip -map 0:v:0 -vf 'scale=32:18:flags=area,format=gray' -fps_mode passthrough -frames:v 100000 -f rawvideo $refpath
        if($LASTEXITCODE -or (Get-Item -LiteralPath $refpath).Length -ge 57600000){throw 'Choose a CFR clip with fewer than 100000 frames'}
        $ref='"'+$refpath+'"'
    }elseif($Warmup+$Duration -gt 10000){throw 'Use -Warmup 2000 for 11s coded fixtures'}
    $cs="$PSScriptRoot/../tests/visible_drag.cpp"
    & $Clang -std=c++20 -D_WIN32_WINNT=0x0A00 -DNTDDI_VERSION=0x0A000003 -O3 -static -municode $cs -ld3d11 -ldxgi -ld3dcompiler -lpdh -lwinmm -luser32 -o $visbin
    if($LASTEXITCODE){throw 'Compilation failed'}
    [ordered]@{sha256=(Get-FileHash -LiteralPath "$stage/PvPlayer.exe").Hash;media=$s;duty=$Duty;warmup=$Warmup;duration=$Duration;markers=[bool]$Markers}|ConvertTo-Json|Set-Content "$meter/config.json"
    @('warm=0','instances=0','remember=0','remember_layout=0')|Set-Content -LiteralPath "$stage/pvplayer-settings.ini" -Encoding utf8NoBOM
    # Request a separate PID even when a different build is in the tray.
    $p=Start-Process -FilePath "$stage/PvPlayer.exe" -ArgumentList ('--new-window "'+$clip+'"') -WindowStyle Normal -WorkingDirectory $stage -PassThru
    try{
        $m=Start-Process -FilePath $visbin -ArgumentList @($p.Id,$ref,('"'+$meter+'/trace.csv"'),$Duty,$Warmup,$Duration) -WindowStyle Hidden -RedirectStandardOutput "$meter/result.log" -RedirectStandardError "$meter/result.err" -PassThru
        if(!$m.WaitForExit(53000)){throw 'Timeout'}
        Get-Content "$meter/result.log","$meter/result.err"
        if($m.ExitCode){throw 'Trace invalid'}
    }finally{
        if(!$p.HasExited){[void]$p.CloseMainWindow();[void]$p.WaitForExit(5000)}
    }
}finally{
    foreach($item in @($visbin,$refpath)+@($staged|ForEach-Object {Join-Path $stage $_})){
        if(Test-Path -LiteralPath $item -PathType Leaf){Remove-Item -LiteralPath $item -ErrorAction Continue}
    }
}
