param([Parameter(Mandatory)][string]$OutDir,[string]$Archive=$env:PV_FFMPEG_ARCHIVE)
$ErrorActionPreference='Stop'
$name='ffmpeg-n8.1.4-24-ge1b5b997de-win64-lgpl-8.1'
$url="https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-12-15-12-47/$name.zip"
if(!$Archive){
    $Archive=Join-Path $env:TEMP "$name.zip"
    if(!(Test-Path -LiteralPath $Archive)){Invoke-WebRequest -Uri $url -OutFile $Archive}
}
if((Get-FileHash -LiteralPath $Archive).Hash -ne '9c1d54e73a86353e3b0e3e93c4d022738d55dbd72d58878ed83742b1e9428891'){throw 'Mismatched FFmpeg digest'}
$zip=[IO.Compression.ZipFile]::OpenRead($Archive)
try {
    foreach($f in 'ffmpeg.exe','ffprobe.exe'){
        [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry("$name/bin/$f"),(Join-Path $OutDir $f),$true)
    }
    [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry("$name/LICENSE.txt"),(Join-Path $OutDir 'FFmpeg-LICENSE.txt'),$true)
}finally{$zip.Dispose()}
& (Join-Path $OutDir 'ffmpeg.exe') -nostdin -hide_banner -loglevel error -f lavfi -i 'sine=d=1' -af 'ebur128=peak=true' -f null -
if($LASTEXITCODE){throw 'Missing EBU R128 support'}
& (Join-Path $OutDir 'ffprobe.exe') -version | Select-Object -First 1
if($LASTEXITCODE){throw 'ffprobe failed'}
