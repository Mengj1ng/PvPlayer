# PowerShell 7. Generate RGB16 full-range stills for an external Resolve comparison.
# No player config, media or GPU is needed. Repeated runs replace only these fixtures.
param([string]$OutDir,[string]$FFmpeg='ffmpeg.exe')
$ErrorActionPreference='Stop'
if(!$OutDir){
    $base=if($env:CARGO_TARGET_DIR){$env:CARGO_TARGET_DIR}else{"$PSScriptRoot/../target"}
    $OutDir=Join-Path $base 'calibration/charts'
}
$folder=(New-Item -ItemType Directory -Path $OutDir -Force).FullName
$tool=(Get-Command $FFmpeg -CommandType Application |Select-Object -First 1).Source
$width=2048
$height=1152
$bars=@('white','yellow','cyan','green','magenta','red','blue','black')
$values=foreach($pattern in 'bars-75','bars-100','ramp'){
    $ramp=$pattern -eq 'ramp'
    $level=if($pattern -eq 'bars-75'){49151}else{65535}
    $image="PV-$pattern-RGB16.png"
    $buffer=[IO.MemoryStream]::new()
    $writer=[IO.BinaryWriter]::new($buffer)
    $count=if($ramp){1024}else{8}
    $span=[int]($width/$count)
    for($i=0;$i -lt $count;$i++){
        if($ramp){
            $r=$g=$b=[int][Math]::Round(65535*$i/1023)
            $name="Y$i"
        }else{
            $name=$bars[$i]
            $r=if($i -band 2){0}else{$level}
            $g=if($i -band 4){0}else{$level}
            $b=if($i -band 1){0}else{$level}
        }
        for($x=0;$x -lt $span;$x++){
            $writer.Write([UInt16]$r)
            $writer.Write([UInt16]$g)
            $writer.Write([UInt16]$b)
        }
        $luma=(0.2126*$r+0.7152*$g+0.0722*$b)/65535
        $cb=($b/65535-$luma)/1.8556
        $cr=($r/65535-$luma)/1.5748
        [pscustomobject]@{
            file=$image;patch=$name;x=$i*$span+[int]($span/2);y=$height/2
            R16=$r;G16=$g;B16=$b
            Y10=[Math]::Round(1023*$luma,5);Cb=[Math]::Round($cb,7);Cr=[Math]::Round($cr,7)
            nits_100=[Math]::Round(100*(.212639*[Math]::Pow($r/65535,2.4)+.7151687*[Math]::Pow($g/65535,2.4)+.0721923*[Math]::Pow($b/65535,2.4)),6)
        }
    }
    $row=$buffer.ToArray()
    $writer.Dispose()
    $raw=Join-Path $folder ([guid]::NewGuid().ToString('N')+'.raw')
    $check=$raw+'.verify'
    $dest=Join-Path $folder $image
    try{
        $stream=[IO.File]::Open($raw,[IO.FileMode]::CreateNew)
        try{for($j=0;$j -lt $height;$j++){ $stream.Write($row,0,$row.Length) }}
        finally{$stream.Dispose()}
        & $tool -nostdin -v error -y -f rawvideo -pix_fmt rgb48le -s "$($width)x$height" -i $raw -frames:v 1 -pix_fmt rgb48be -update 1 $dest
        if($LASTEXITCODE){throw "Encoding $image failed"}
        & $tool -nostdin -v error -n -i $dest -frames:v 1 -f rawvideo -pix_fmt rgb48le $check
        if($LASTEXITCODE -or (Get-FileHash $raw).Hash -ne (Get-FileHash $check).Hash){throw "RGB16 roundtrip failed for $image"}
    }finally{
        foreach($tmp in $raw,$check){
            if([IO.Path]::GetDirectoryName($tmp) -eq $folder -and (Test-Path -LiteralPath $tmp)){
                Remove-Item -LiteralPath $tmp -Force
            }
        }
    }
}
$values | Export-Csv -LiteralPath "$folder/reference.csv" -Encoding utf8BOM
Write-Host "Verified three lossless RGB16 charts and $($values.Count) reference samples in $folder"