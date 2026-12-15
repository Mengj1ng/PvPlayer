# Embedded in the player. The offline tests only exercise local fixture data.
param([string]$Current, [switch]$Download, [switch]$SelfTest)
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
function Select-PvAsset($release) {
    $tag=$release.tag_name
    if ($release.draft -or $release.prerelease -or $tag -cnotmatch '\Av(0|[1-9][0-9]{0,7})\.(0|[1-9][0-9]{0,7})\.(0|[1-9][0-9]{0,7})\z') {throw 'Version rejected'}
    if ([version]$tag.Substring(1) -le [version]$Current) {return}
    $file='PvPlayer-'+$tag+'-win-x64-Setup.exe'
    $url='https://github.com/Mengj1ng/PvPlayer/releases/download/'+$tag+'/'+$file
    $matchesFound=@($release.assets | Where-Object {$_.name -ceq $file})
    $asset=$matchesFound[0]
    if ($matchesFound.Count -ne 1 -or $asset.browser_download_url -cne $url -or
        $asset.state -cne 'uploaded' -or $asset.size -le 0 -or $asset.size -gt 1GB -or
        $asset.digest -cnotmatch '\Asha256:[a-fA-F0-9]{64}\z') {throw 'Invalid asset'}
    return $asset
}
function Test-PvDownload($path,$asset) {
    $item=Get-Item -LiteralPath $path
    if ($item.PSIsContainer -or $item.Length -ne $asset.size -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)){return $false}
    return (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -eq $asset.digest.Substring(7)
}
if($SelfTest){
    $Current='0.9.9'
    $path=[IO.Path]::GetTempFileName()
    try {
        [IO.File]::WriteAllText($path,'abc')
        $a=@{name='PvPlayer-v0.10.0-win-x64-Setup.exe';size=3;state='uploaded';digest='sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad'}
        $a.browser_download_url='https://github.com/Mengj1ng/PvPlayer/releases/download/v0.10.0/'+$a.name
        $r=@{assets=@($a);tag_name='v0.10.0'}
        $ok=Select-PvAsset $r
        if(!$ok -or !(Test-PvDownload $path $ok)){throw 'Expected a valid release'}
        [IO.File]::WriteAllText($path,'abd')
        if(Test-PvDownload $path $ok){throw 'Hash mismatch accepted'}
        $r.tag_name='v0.9.8'
        if(Select-PvAsset $r){throw 'Downgrade accepted'}
        $r.tag_name='v0.10.0'
        foreach($bad in @(@{prerelease=$true},@{tag_name='v0.10.0-rc'},@{assets=@($a,$a)},@{assets=@($a+@{extra=1})})){
            $case=$r.Clone()
            foreach($key in $bad.Keys){$case[$key]=$bad[$key]}
            if($case.assets[0].extra){$case.assets[0].browser_download_url='https://example.org/file.exe'}
            try {Select-PvAsset $case | Out-Null} catch {continue}
            throw 'Bad release accepted'
        }
        'PASS'
    } finally {Remove-Item -LiteralPath $path}
    return
}
[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
$release=Invoke-RestMethod -TimeoutSec 12 -Uri 'https://api.github.com/repos/Mengj1ng/PvPlayer/releases/latest' -Headers @{'User-Agent'='PvPlayer'}
$asset=Select-PvAsset $release
if(!$asset){'current';return}
if(!$Download){'available '+$release.tag_name;return}
$dir=Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'PvPlayer\Updates'
[void][IO.Directory]::CreateDirectory($dir)
$final=Join-Path $dir $asset.name
if(!(Test-Path -LiteralPath $final)){
    $part=Join-Path $dir ([guid]::NewGuid().ToString('N')+'.part')
    try {
        Invoke-WebRequest -UseBasicParsing -TimeoutSec 180 -Uri $asset.browser_download_url -OutFile $part
        if(!(Test-PvDownload $part $asset)){throw 'Checksum failed'}
        [IO.File]::Move($part,$final)
    } finally {if(Test-Path -LiteralPath $part){Remove-Item -LiteralPath $part}}
}
if(!(Test-PvDownload $final $asset)){throw 'Invalid cached file'}
'ready '+$release.tag_name
