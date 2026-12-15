param([string]$Ffmpeg='ffmpeg',[string]$Out="$PSScriptRoot/../samples/extra")
$ErrorActionPreference='Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
function New-Format([string]$Name,[string[]]$Options,[string]$Size='640x360',[string]$Rate='25'){
    $dest=Join-Path $Out $Name
    & $Ffmpeg -n -nostdin -loglevel error -f lavfi -i "testsrc2=size=$($Size):rate=$($Rate):duration=2" @Options $dest
    if ($LASTEXITCODE){throw "Failed to generate $Name"}
}
New-Format 'dnxhr.mxf' @('-c:v','dnxhd','-profile:v','dnxhr_hq','-pix_fmt','yuv422p','-timecode','02:15:10:00') '1280x720'
New-Format 'cineform.mov' @('-c:v','cfhd','-pix_fmt','yuv422p10le')
New-Format 'prores422.mov' @('-c:v','prores_ks','-profile:v','3','-pix_fmt','yuv422p10le','-timecode','01:00:00;00') '640x360' '30000/1001'
New-Format 'h264.ts' @('-c:v','libx264','-g','12')
New-Format 'mpeg2.mpg' @('-c:v','mpeg2video','-b:v','3M')
New-Format 'wmv2.wmv' @('-c:v','wmv2')
New-Format 'mjpeg.avi' @('-c:v','mjpeg')
New-Format 'ffv1.mkv' @('-c:v','ffv1','-pix_fmt','yuv444p10le')
New-Format 'hlg.mkv' @('-c:v','libx265','-pix_fmt','yuv420p10le','-x265-params','log-level=error','-color_trc','arib-std-b67','-color_primaries','bt2020','-colorspace','bt2020nc')
New-Format 'pq.mp4' @('-c:v','libx265','-pix_fmt','yuv420p10le','-x265-params','log-level=error:hdr10=1:max-cll=1000,400:master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15635,16450)L(10000000,1)','-color_trc','smpte2084','-color_primaries','bt2020','-colorspace','bt2020nc')

# Ensure both the HEVC VUI and container are tagged, even with encoders that lose frame metadata.
foreach ($mode in @(@("pq.mp4","hdr10.mp4",16,"smpte2084"),@("hlg.mkv","hlg10.mkv",18,"arib-std-b67"))) {
    & $Ffmpeg -n -nostdin -loglevel error -i (Join-Path $Out $mode[0]) -c copy -bsf:v "hevc_metadata=colour_primaries=9:transfer_characteristics=$($mode[2]):matrix_coefficients=9" -color_primaries bt2020 -color_trc $mode[3] -colorspace bt2020nc (Join-Path $Out $mode[1])
    if ($LASTEXITCODE) {throw "Could not apply HEVC VUI"}
}

& "$PSScriptRoot/transport.ps1" -Ffmpeg $Ffmpeg -Out $Out
