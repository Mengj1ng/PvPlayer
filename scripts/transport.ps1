param([string]$Ffmpeg="ffmpeg",[string]$Out="$PSScriptRoot/../samples/extra")
$ErrorActionPreference='Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
foreach($spec in @("avc-aac.ts libx264 aac","hevc-ac3.m2ts libx265 ac3","tv.ts mpeg2video mp2","programs.ts libx264 aac")){
    $name,$vc,$ac=$spec.Split(' ')
    $dest=Join-Path $Out $name
    if(Test-Path -LiteralPath $dest){continue}
    $extra=@()
    if($name -eq "programs.ts"){$extra=@("-map","0:v","-map","1:a","-map","0:v","-map","1:a","-program","program_num=1:st=0:st=1","-program","program_num=2:st=2:st=3")}
    & $Ffmpeg -n -nostdin -loglevel error -f lavfi -i "testsrc2=s=640x360:r=25:d=3" -f lavfi -i "sine=frequency=1000:sample_rate=48000:d=3" @extra -c:v $vc -c:a $ac -g 24 -f mpegts $dest
    if($LASTEXITCODE){throw "TS $name"}
}
