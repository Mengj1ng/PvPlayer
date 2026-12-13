# Reproducible digital checks. All clips are generated locally from synthetic pixels.
param([string]$Ffmpeg='ffmpeg',[string]$Out="$PSScriptRoot/../samples/qc")
$ErrorActionPreference='Stop'
New-Item -ItemType Directory -Force -Path $Out | Out-Null
# RGB gray steps with two warm complexion patches. Preserve values until the explicit range conversion.
$chart = @('000000','101010','404040','808080','C0C0C0','FFFFFF','C68664','774934')
$inputs=0..7 | ForEach-Object { "color=c=0x$($chart[$_]):s=80x360:d=1,format=rgb24[p$_];" }
$graph=($inputs -join '')+'[p0][p1][p2][p3][p4][p5][p6][p7]hstack=inputs=8'
foreach($range in 'tv','pc'){
    & $Ffmpeg -n -nostdin -loglevel error -f lavfi -i $graph -vf "scale=out_color_matrix=bt709:out_range=$range,format=yuv444p10le" -c:v ffv1 -color_range $range -colorspace bt709 -color_primaries bt709 -color_trc bt709 "$Out/709-$range.mkv"
    if ($LASTEXITCODE) { throw "Failed to encode 709-$range" }
    # Force container tags even if FFV1 did not receive the frame's color metadata.
    & $Ffmpeg -n -nostdin -loglevel error -i "$Out/709-$range.mkv" -c copy -color_range $range -color_primaries bt709 -color_trc bt709 -colorspace bt709 "$Out/chart-709-$range.mkv"
    if ($LASTEXITCODE) {throw "Could not tag 709-$range"}
}
# Single-pixel strands and a moving soft edge with a 64-pixel alpha ramp.
$edge="nullsrc=s=320x180:r=24:d=1,format=gbrap,geq=r=207:g=153:b=88:a='if(lt(X,96),if(gt(X,32),255*mod(X,2),0),clip((X-128-8*sin(PI*T*2))*255/64,0,255))'"
foreach ($codec in 'prores_ks','png','qtrle'){
    $options = switch($codec) {
        'prores_ks' {'-profile:v','4','-pix_fmt','yuva444p10le','-alpha_bits','16'}
        'qtrle' {'-pix_fmt','argb'}
        'png' {'-pix_fmt','rgba'}
    }
    & $Ffmpeg -n -nostdin -loglevel error -f lavfi -i $edge -c:v $codec @options "$Out/edge-$codec.mov"
    if ($LASTEXITCODE) {throw "Failed to encode edge-$codec"}
}
