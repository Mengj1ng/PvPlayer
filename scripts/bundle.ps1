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
& "$dir/PvIntegration.ps1" -Task Check
& "$PSScriptRoot/checksums.ps1" -OutDir $dir
$dest=(New-Item -ItemType Directory -Path $Destination -Force).FullName
$stem="PvPlayer-v$version-win-x64"
$zip="$dest\$stem.zip"
$setup="$dest\$stem-Setup.exe"
$temp="$dest\$stem.$([Guid]::NewGuid().ToString('N')).zip"
[IO.Compression.ZipFile]::CreateFromDirectory($dir,$temp,[IO.Compression.CompressionLevel]::Optimal,$true)
[IO.File]::Move($temp,$zip,$true)
$env:PV_ARCHIVE=$zip
$target=(& cargo metadata --manifest-path "$root/Cargo.toml" --no-deps --format-version 1 --locked | ConvertFrom-Json).target_directory
$flags=@()
if((rustc -vV) -match 'host: x86_64-pc-windows-gnu'){
    $bin=Join-Path (& rustc --print sysroot) 'lib/rustlib/x86_64-pc-windows-gnu/bin'
    if(Test-Path "$bin/llvm-dlltool.exe"){$flags+=@('-C','link-self-contained=yes','-C',"dlltool=$bin/llvm-dlltool.exe")}
}
$icon=Get-ChildItem "$target/release/build" -Recurse -Filter "pvplayer.*" -File | Where-Object Extension -in '.res','.o'|Sort-Object LastWriteTime -Descending|Select-Object -First 1
if($icon){$flags+=@('-C',"link-arg=$($icon.FullName)")}
& rustc --edition 2024 -C opt-level=s -C strip=symbols @flags "$PSScriptRoot/setup.rs" -o $setup
if($LASTEXITCODE){throw 'Installer build failed'}
$check=Start-Process -FilePath $setup -ArgumentList '--verify' -WindowStyle Hidden -Wait -PassThru
if ($check.ExitCode){throw 'Setup payload verification failed'}
@($zip,$setup) | ForEach-Object { (Get-FileHash $_).Hash+'  '+(Split-Path -Leaf $_) }|Set-Content "$dest\$stem-SHA256.txt" -Encoding ascii
Get-Content "$dest\$stem-SHA256.txt"
