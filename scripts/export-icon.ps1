# Build the Win32 icon or a single high-resolution PNG from the UI artwork.
param([string]$Target="$PSScriptRoot/../assets/PvPlayer.ico",[ValidatePattern("^[a-zA-Z0-9]{0,4}$")][string]$Label="")
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
[xml]$svg=Get-Content "$PSScriptRoot/../assets/PvPlayer.svg" -Raw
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
$tile=New-CurvePath $svg.svg.path[0].d
$play=New-CurvePath $svg.svg.path[1].d
$colors=@($svg.svg.path[0].fill,$svg.svg.path[1].fill) | ForEach-Object { [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($_)) }
$png=[IO.Path]::GetExtension($Target) -eq '.png'
$sizes=if($png){256}else{16,20,24,32,40,48,64,96,128,256}
$streams=@()
foreach ($n in $sizes) {
    $factor=if($n -le 64){8}else{3}
    $high=$n*$factor
    $master=[Drawing.Bitmap]::new($high,$high)
    $g=[Drawing.Graphics]::FromImage($master)
    $g.SmoothingMode='AntiAlias'
    $g.ScaleTransform(($high/1000.0),($high/1000.0))
    if($Label){$g.ScaleTransform(0.86,0.86)}
    $g.FillPath($colors[0],$tile)
    if($Label){
        $g.TranslateTransform(56,-15)
        $g.ScaleTransform(0.86,0.86)
    }
    $g.FillPath($colors[1],$play)
    if($Label){
        $g.ResetTransform()
        $g.ScaleTransform(($high/1000.0),($high/1000.0))
        $g.TextRenderingHint='AntiAliasGridFit'
        $font=[Drawing.Font]::new('Segoe UI',$(if($Label.Length -gt 3){[single]200}else{[single]232}),[Drawing.FontStyle]::Bold,[Drawing.GraphicsUnit]::Pixel)
        $format=[Drawing.StringFormat]::new()
        $format.Alignment='Center'
        $format.LineAlignment='Center'
        $badge=[Drawing.Drawing2D.GraphicsPath]::new()
        $badge.AddArc(205,634,130,130,180,90)
        $badge.AddArc(866,634,130,130,270,90)
        $badge.AddArc(866,864,130,130,0,90)
        $badge.AddArc(205,864,130,130,90,90)
        $badge.CloseFigure()
        $g.FillPath([Drawing.Brushes]::White,$badge)
        $g.DrawString($Label.ToUpperInvariant(),$font,$colors[0],[Drawing.RectangleF]::new(185,609,830,380),$format)
        $font.Dispose()
        $format.Dispose()
        $badge.Dispose()
    }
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
    if($png){
        $writer.Write($streams[0].ToArray())
        return
    }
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
    foreach($s in $streams){$writer.Write($s.ToArray())}
}finally{
    $writer.Dispose();$tile.Dispose();$play.Dispose()
    foreach($s in $streams){$s.Dispose()}
    foreach($brush in $colors){$brush.Dispose()}
}
