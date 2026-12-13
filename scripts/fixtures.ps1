# Creates synthetic, rights-free clips. Refuses to overwrite existing media.
param([string]$Ffmpeg = 'ffmpeg', [string]$Out = "$PSScriptRoot/../samples")
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
function New-Clip([string]$Name, [string]$Source, [string[]]$Options) {
    $path = Join-Path $Out $Name
    if (Test-Path -LiteralPath $path) { throw "File exists: $path" }
    & $Ffmpeg -hide_banner -nostdin -loglevel error -n -f lavfi -i $Source @Options $path
    if ($LASTEXITCODE -ne 0) { throw "FFmpeg failed for $Name" }
}
# Three bands of alpha (0, 128, 255) over a moving test pattern.
$bars = "testsrc2=size=384x216:rate=24:duration=3"
$alpha = "$bars,format=rgba,geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='if(lt(X,W/3),0,if(lt(X,2*W/3),128,255))'"
New-Clip 'alpha-4444.mov' $alpha @('-c:v','prores_ks','-profile:v','4','-pix_fmt','yuva444p10le','-alpha_bits','16')
New-Clip 'alpha-xq.mov' $alpha @('-c:v','prores_ks','-profile:v','5','-pix_fmt','yuva444p10le','-alpha_bits','16')
New-Clip 'alpha-qtrle.mov' $alpha @('-c:v','qtrle','-pix_fmt','argb')
New-Clip 'alpha-png.mov' $alpha @('-c:v','png','-pix_fmt','rgba')
New-Clip 'h264.mov' $bars @('-c:v','libx264')
New-Clip 'h264-aac.mp4' $bars @('-f','lavfi','-i','sine=frequency=440:duration=3','-c:v','libx264','-c:a','aac')
New-Clip 'hevc.mkv' $bars @('-c:v','libx265','-x265-params','log-level=error')
New-Clip 'vp9.webm' $bars @('-c:v','libvpx-vp9','-speed','5')
New-Clip 'av1.mkv' $bars @('-c:v','libaom-av1','-cpu-used','8')
New-Clip 'mpeg4.avi' $bars @('-c:v','mpeg4')
