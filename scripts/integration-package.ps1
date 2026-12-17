param([Parameter(Mandatory)][string]$OutDir,[switch]$TestTransfers)
$ErrorActionPreference='Stop'
$dest=(Get-Item -LiteralPath $OutDir).FullName
$code=Get-Content "$PSScriptRoot\../src/app/media_ext.rs" -Raw
$list=[regex]::Match($code,'SUPPORTED_MEDIA_EXTENSIONS:[^=]+=\s*&\[([^\]]+)\]').Groups[1].Value
$extensions=([regex]::Matches($list,'"([a-z0-9]{1,4})"') | ForEach-Object {$_.Groups[1].Value})
if ($extensions.Count -lt 30) { throw 'Cannot parse media extensions' }
$extensions+=@('png','exr')
New-Item -ItemType Directory -Path "$dest\icons" -Force |Out-Null
foreach($ext in $extensions) {
    & "$PSScriptRoot\export-icon.ps1" -Target "$dest\icons/$ext.ico" -Label $ext
}
$compiler="$env:SystemRoot/Microsoft.NET/Framework64/v4.0.30319/csc.exe"
$fx=Split-Path -Parent $compiler
$sources=@("$PSScriptRoot\Integration.cs","$PSScriptRoot\Transfer.cs","$PSScriptRoot\PlayerDialog.cs")
$refs=@('/r:System.Web.Extensions.dll',"/r:$fx\WPF\WindowsBase.dll","/r:$fx\WPF\PresentationCore.dll","/r:$fx\WPF\PresentationFramework.dll","/r:$fx\System.Xaml.dll")
& $compiler /nologo /codepage:65001 /target:winexe /platform:x64 /optimize+ @refs "/win32icon:$PSScriptRoot\..\assets\PvPlayer.ico" "/out:$dest\PvIntegration.exe" @sources
if($LASTEXITCODE){throw 'Integration build failed'}
if($TestTransfers){
    $target=(& cargo metadata --manifest-path "$PSScriptRoot/../Cargo.toml" --offline --no-deps --format-version 1 --locked | ConvertFrom-Json).target_directory
    if(!$target){throw 'Missing target directory'}
    $test=Join-Path $target 'TransferTests.exe'
    & $compiler /nologo /codepage:65001 /target:exe /main:TransferTests /platform:x64 /optimize+ @refs "/out:$test" @sources "$PSScriptRoot\..\tests\TransferTests.cs"
    if($LASTEXITCODE){throw 'Transfer test build failed'}
    & $test
    if($LASTEXITCODE){throw 'Transfer regression failed'}
}
$extensions|Set-Content "$dest\icons/formats.txt" -Encoding ascii
