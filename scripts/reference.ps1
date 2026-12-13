# Generate deterministic YUV 4:4:4 10-bit patches. Originals and tagged encodes stay local.
param([string]$Ffmpeg='ffmpeg',[string]$Out="$PSScriptRoot/../samples/charts")
$ErrorActionPreference='Stop'
& cargo run --manifest-path "$PSScriptRoot/../Cargo.toml" --locked --example pvcheck -- --generate $Out
if ($LASTEXITCODE) {throw 'Reference generator failed. Use an empty output directory.'}
foreach ($name in '709-tv','709-pc','2020-pq','2020-hlg') {
    $range=if($name -eq '709-pc'){'pc'}else{'tv'}
    $csp=if($name.StartsWith('709')){'bt709'}else{'bt2020nc'}
    $prim=if($name.StartsWith('709')){'bt709'}else{'bt2020'}
    $trc=switch($name){'2020-pq'{'smpte2084'} '2020-hlg'{'arib-std-b67'} default{'bt709'}}
    & $Ffmpeg -n -nostdin -loglevel error -f rawvideo -pix_fmt yuv444p10le -video_size 640x360 -framerate 1 -color_range $range -colorspace $csp -color_primaries $prim -color_trc $trc -i "$Out/$name.yuv" -vf "loop=loop=59:size=1:start=0" -c:v ffv1 -color_range $range -colorspace $csp "$Out/raw-$name.mkv"
    if($LASTEXITCODE){throw "Cannot encode $name"}
    & $Ffmpeg -n -nostdin -loglevel error -i "$Out/raw-$name.mkv" -c copy -color_range $range -colorspace $csp -color_primaries $prim -color_trc $trc "$Out/$name.mkv"
    if($LASTEXITCODE){throw "Cannot tag $name"}
    & $Ffmpeg -n -nostdin -loglevel error -i "$Out/$name.mkv" -frames:v 1 -f rawvideo "$Out/readback-$name.yuv"
    if($LASTEXITCODE -or (Get-FileHash "$Out/$name.yuv").Hash -ne (Get-FileHash "$Out/readback-$name.yuv").Hash){throw "YUV values changed for $name"}
    Write-Host "$name lossless roundtrip OK"
}
