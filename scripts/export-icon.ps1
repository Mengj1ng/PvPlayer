# Rebuild the checked-in Win32 icon from the same cubic paths as the UI.
param([string]$Target="$PSScriptRoot/../assets/Mplayer.ico")
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
[xml]$svg=Get-Content "$PSScriptRoot/../assets/Mplayer.svg" -Raw
function New-CurvePath([string]$Data) {
    $path=[Drawing.Drawing2D.GraphicsPath]::new([Drawing.Drawing2D.FillMode]::Alternate)
    foreach($loop in $Data.Split('Z')){
        if(!$loop.Trim()){continue}
        [single[]]$p=([regex]::Matches($loop,'-?\d+')).Value
        $path.StartFigure()
        for($i=0;$i+7 -lt $p.Length;$i+=6){
            $path.AddBezier($p[$i],$p[$i+1],$p[$i+2],$p[$i+3],$p[$i+4],$p[$i+5],$p[$i+6],$p[$i+7])
        }
        $path.CloseFigure()
    }
    return $path
}
$tile=New-CurvePath 'M 500 18 C 897 18 982 103 982 500 C 982 897 897 982 500 982 C 103 982 18 897 18 500 C 18 103 103 18 500 18 Z'
$mint=New-CurvePath $svg.svg.path[0].d
$wave=New-CurvePath $svg.svg.path[1].d
$colors=@('#F8F9FF','#18D8A2','#484BFA') | ForEach-Object { [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($_)) }
$sizes=16,20,24,32,40,48,64,96,128,256
$streams=@()
foreach ($n in $sizes) {
    $factor=if($n -le 64){8}else{3}
    $high=$n*$factor
    $master=[Drawing.Bitmap]::new($high,$high)
    $g=[Drawing.Graphics]::FromImage($master)
    $g.SmoothingMode='AntiAlias'
    $g.ScaleTransform(($high/1000.0),($high/1000.0))
    $g.FillPath($colors[0],$tile)
    $g.TranslateTransform(86,251)
    $g.ScaleTransform(0.828,0.98)
    $g.FillPath($colors[1],$mint)
    $g.FillPath($colors[2],$wave)
    $g.Dispose()
    $bitmap=[Drawing.Bitmap]::new($n,$n)
    $g=[Drawing.Graphics]::FromImage($bitmap)
    $g.InterpolationMode='HighQualityBicubic'
    $g.PixelOffsetMode='Half'
    $g.DrawImage($master,[Drawing.Rectangle]::new(0,0,$n,$n))
    $g.Dispose()
    $master.Dispose()
    $bytes=[IO.MemoryStream]::new()
    $bitmap.Save($bytes,[Drawing.Imaging.ImageFormat]::Png)
    $streams+=$bytes
    $bitmap.Dispose()
}
$writer=[IO.BinaryWriter]::new([IO.File]::Open($Target,[IO.FileMode]::Create))
try {
    $writer.Write([uint16]0)
    $writer.Write([uint16]1)
    $writer.Write([uint16]$sizes.Count)
    $pos=6+16*$sizes.Count
    for($i=0;$i -lt $sizes.Count;$i++){
        $dim=[byte]($sizes[$i]%256)
        $writer.Write($dim)
        $writer.Write($dim)
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]32)
        $writer.Write([uint32]$streams[$i].Length)
        $writer.Write([uint32]$pos)
        $pos+=$streams[$i].Length
    }
    foreach($s in $streams){$writer.Write($s.ToArray());$s.Dispose()}
}finally{$writer.Dispose();$tile.Dispose();$mint.Dispose();$wave.Dispose();foreach($brush in $colors){$brush.Dispose()}}
