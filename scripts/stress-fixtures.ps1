# Optional GPU stress suite. Needs FFmpeg with NVENC HEVC Main10 on a capable GPU.
param([string]$Ffmpeg='ffmpeg',[string]$Out="$PSScriptRoot/../samples/stress")
$ErrorActionPreference='Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
function New-Pattern([string]$Name, [string]$Pattern, [string[]]$Options) {
    $file=Join-Path $Out $Name
    if (Test-Path -LiteralPath $file) { throw "File exists: $file" }
    & $Ffmpeg -nostdin -loglevel error -n -f lavfi -i $Pattern @Options $file
    if ($LASTEXITCODE) {throw "Failed to generate $Name"}
}
function Expand-Pattern([string]$Source, [string]$Name, [int]$Loops) {
    & $Ffmpeg -nostdin -loglevel error -n -stream_loop $Loops -i (Join-Path $Out $Source) -map 0:v:0 -c:v copy -movflags +faststart (Join-Path $Out $Name)
    if ($LASTEXITCODE) {throw "Remux failed for $Name"}
}
$nv=@('-c:v','hevc_nvenc','-preset','p3','-tune','hq','-pix_fmt','p010le','-rc','cbr','-tag:v','hvc1')
$hdr=@('-color_primaries','bt2020','-colorspace','bt2020nc','-color_trc','smpte2084')
New-Pattern '4k-base.mov' 'testsrc2=size=3840x2160:rate=60000/1001:duration=5.005' ($nv + @('-g','60','-b:v','120M','-bufsize','240M','-color_trc','bt709','-color_primaries','bt709','-colorspace','bt709','-timecode','01:00:00;00'))
New-Pattern '8k-base.mp4' 'testsrc2=size=7680x4320:rate=24:duration=5' ($nv + $hdr + @('-g','24','-b:v','240M','-bufsize','480M'))
New-Pattern '4k-alpha-base.mov' "testsrc2=size=3840x2160:rate=24:duration=1,format=yuva444p10le,drawbox=x=0:y=0:w=1200:h=2160:color=black@0.0:t=fill:replace=1" @('-c:v','prores_ks','-profile:v','4','-alpha_bits','16','-threads','12')
Expand-Pattern '4k-base.mov' '4k60.mov' 15
Expand-Pattern '8k-base.mp4' '8k24.mp4' 8
Expand-Pattern '4k-alpha-base.mov' '4k-alpha.mov' 59
Get-ChildItem $Out -File | Select-Object Name,Length
