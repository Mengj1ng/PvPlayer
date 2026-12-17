# Use an isolated staging directory from build.ps1 -Package -Stress.
param([Parameter(Mandatory)][string]$OutDir,[string]$Destination="$PSScriptRoot/../dist")
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot/..").Path
$dir=(Get-Item -LiteralPath $OutDir).FullName
if((Split-Path -Leaf $dir) -ne 'PvPlayer-x64'){throw 'Expected PvPlayer-x64 directory'}
$version=([regex]::Match((Get-Content "$root/Cargo.toml" -Raw),'(?m)^version = "([\d.]+)"')).Groups[1].Value
if(!$version){throw 'Missing version'}
$private=Get-ChildItem -LiteralPath $dir -Force -File -Recurse|Where-Object {
    $_.Extension -in '.ini','.pvjpg','.part','.log','.pdb','.mp4','.mp3','.wav','.mxf','.m4a','.srt','.ass' -or
    ($_.Extension -eq '.mov' -and $_.FullName -ne "$dir\alpha-4444.mov") -or
    ($_.Extension -eq '.mkv' -and $_.Name -notin '709-tv.mkv','709-pc.mkv','2020-pq.mkv','2020-hlg.mkv') -or
    $_.FullName -match '\\(\.git|Cache|samples)\\'
}
if($private){throw 'Personal settings, media or private cache found in staging directory'}
$target=(& cargo metadata --manifest-path "$root/Cargo.toml" --no-deps --format-version 1 --locked | ConvertFrom-Json).target_directory
foreach($file in 'ffmpeg.exe','ffprobe.exe','PvIntegration.exe'){if(!(Test-Path "$dir/$file")){throw "Missing $file"}}
$dest=(New-Item -ItemType Directory -Path $Destination -Force).FullName
$stem="PvPlayer-v$version-win-x64"
$zip="$dest\$stem.zip"
$setup="$dest\$stem-Setup.exe"
$msi="$dest\$stem.msi"
& "$PSScriptRoot/checksums.ps1" -OutDir $dir
& "$PSScriptRoot/release-fuzz.ps1" -PackageOnly -Package $dir
& "$PSScriptRoot/test-startup.ps1" -Exe "$dir/PvPlayer.exe" -Launch
& "$PSScriptRoot/msi.ps1" -OutDir $dir -File $msi -Version $version
& "$PSScriptRoot/flow.ps1" -Target $target -Version $version -Msi $msi -Setup $setup -Formats (Get-Content "$dir/icons/formats.txt")
$temp="$dest\$stem.$([Guid]::NewGuid().ToString('N')).zip"
[IO.Compression.ZipFile]::CreateFromDirectory($dir,$temp,[IO.Compression.CompressionLevel]::Optimal,$true)
[IO.File]::Move($temp,$zip,$true)
& "$PSScriptRoot/test-install.ps1" -Setup $setup -OutDir $dir
@($zip,$setup,$msi) | ForEach-Object { (Get-FileHash $_).Hash+'  '+(Split-Path -Leaf $_) }|Set-Content "$dest\$stem-SHA256.txt" -Encoding ascii
Get-Content "$dest\$stem-SHA256.txt"
