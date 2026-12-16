param([Parameter(Mandatory)][string]$OutputDir, [string]$FFmpeg = 'ffmpeg.exe')
$ErrorActionPreference='Stop'
$OutputDir=$ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDir)
[void][IO.Directory]::CreateDirectory($OutputDir)
# Low pair 01 is a sync mark, upper bits are the frame number, little endian.
$bars="nullsrc=s=16x2:r=60,geq=lum='16+219*bitand(floor((4*N+1)/pow(2,X)),1)':cb=128:cr=128,scale=1920:168:flags=neighbor"
$base=Join-Path $OutputDir 'coded.mp4'
& $FFmpeg -nostdin -v error -n -f lavfi -i "testsrc2=s=1920x1080:r=60" -f lavfi -i $bars -filter_complex '[0:v][1:v]overlay=0:456' -frames:v 660 -c:v libx264 -threads 6 -preset veryfast -crf 17 -g 120 -pix_fmt yuv420p $base
if($LASTEXITCODE){throw 'Creating the reference requires an FFmpeg build with libx264. Use an empty output directory.'}
foreach($ext in @('mov','mkv','ts')){
    & $FFmpeg -nostdin -v error -n -i $base -map 0:v:0 -c copy "$OutputDir/coded.$ext"
    if($LASTEXITCODE){throw "Remux failed for $ext"}
}
