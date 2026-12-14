param([Parameter(Mandatory)][string]$OutDir)
$ErrorActionPreference='Stop'
$dest=(Get-Item -LiteralPath $OutDir).FullName
$code=Get-Content "$PSScriptRoot/../src/app/media_ext.rs" -Raw
$list=[regex]::Match($code,'SUPPORTED_MEDIA_EXTENSIONS:[^=]+=\s*&\[([^\]]+)\]').Groups[1].Value
$extensions=([regex]::Matches($list,'"([a-z0-9]{1,4})"') | ForEach-Object {$_.Groups[1].Value})
if ($extensions.Count -lt 30) { throw 'Cannot parse media extensions' }
New-Item -ItemType Directory -Path "$dest/icons" -Force |Out-Null
foreach($ext in $extensions) {
    & "$PSScriptRoot/export-icon.ps1" -Target "$dest/icons/$ext.ico" -Label $ext
}
Copy-Item -LiteralPath "$PSScriptRoot/PvIntegration.ps1" -Destination $dest -Force
$extensions|Set-Content "$dest/icons/formats.txt" -Encoding ascii
