# Optional motion patterns to benchmark decoding. Never include test media in a release.
param([string]$Ffmpeg='ffmpeg',[string]$Out="$PSScriptRoot/../samples/seqbench")
$ErrorActionPreference='Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
foreach($kind in "half","float","png16"){
    $size=if($kind -eq "half"){"3840x2160"}else{"1920x1080"}
    $args=if($kind -eq "png16"){@('-c:v','png','-pix_fmt','rgba64be','-compression_level','1')}else{@('-c:v','exr','-pix_fmt','gbrapf32le','-format',$kind,'-compression','zip16')}
    $ext=if($kind -eq "png16"){"png"}else{"exr"}
    & $Ffmpeg -nostdin -loglevel error -n -f lavfi -i "testsrc2=s=$size`:rate=24" -frames:v 72 @args -start_number 1001 "$Out/$kind.%04d.$ext"
    if($LASTEXITCODE){throw "Generate $kind failed"}
}
