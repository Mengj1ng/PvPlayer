param([Parameter(Mandatory)][string]$OutDir)
$ErrorActionPreference='Stop'
$dest=(Get-Item -LiteralPath $OutDir).FullName
$paths=$dest,"$dest/charts","$dest/shaders","$dest/icons"
Get-ChildItem -LiteralPath $paths -File | Where-Object {$_.Name -ne 'SHA256SUMS.txt' -and $_.Extension -in '.exe','.dll','.mov','.ico','.mkv','.csv','.cube','.hlsl','.hlsli','.ps1','.txt'} |
    Sort-Object FullName | ForEach-Object { (Get-FileHash -LiteralPath $_.FullName).Hash + '  ' + $_.FullName.Substring($dest.Length+1).Replace('\','/') } |
    Set-Content -Encoding ascii (Join-Path $dest 'SHA256SUMS.txt')
