# Materialize only the pinned Dear ImGui subset. Packaged sources are self-contained.
param([string]$Archive=$env:PV_HDRSCOPES_ARCHIVE,[string]$Destination="$PSScriptRoot/../native/HDRScopes/third_party/imgui")
$ErrorActionPreference='Stop'
$expected='9B032ABF28D2D93470A9A0E1A7586B6152229DA9BD2A72B96AF9D4423766C740'
$pending=foreach($line in Get-Content -LiteralPath "$PSScriptRoot/imgui.sha256"){
    $hash,$name=$line -split '  ',2
    if($name -notmatch '^(backends/)?[A-Za-z0-9_]+[.](cpp|h|txt)$'){throw 'Unexpected ImGui file name'}
    $file=Join-Path $Destination $name
    if(Test-Path -LiteralPath $file){
        if((Get-FileHash -LiteralPath $file).Hash -ne $hash){throw "Changed ImGui source, refusing to overwrite $name"}
    }else{[pscustomobject]@{Path=$file;Name=$name;Hash=$hash}}
}
if(!$pending){return}
$temp=$null
try{
    if(!$Archive){
        $temp=[IO.Path]::GetTempFileName()
        $Archive=$temp
        Invoke-WebRequest 'https://codeload.github.com/Shadetail/HDRScopes/zip/refs/tags/v1.0.7' -OutFile $temp -TimeoutSec 90
    }
    if((Get-FileHash -LiteralPath $Archive).Hash -ne $expected){throw 'HDRScopes 1.0.7 source checksum mismatch'}
    $zip=[IO.Compression.ZipFile]::OpenRead($Archive)
    try{
        foreach($item in $pending){
            $entry=$zip.GetEntry("HDRScopes-1.0.7/third_party/imgui/$($item.Name)")
            $stream=$entry.Open()
            try{
                if([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($stream)) -ne $item.Hash){throw "Bad ImGui source $($item.Name)"}
            }finally{$stream.Dispose()}
            [void][IO.Directory]::CreateDirectory((Split-Path $item.Path))
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,$item.Path,$false)
        }
    }finally{$zip.Dispose()}
}finally{if($temp){Remove-Item -LiteralPath $temp}}