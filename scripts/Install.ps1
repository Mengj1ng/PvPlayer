param([switch]$VerifyOnly)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip=[IO.Compression.ZipFile]::OpenRead((Join-Path $PSScriptRoot 'PvPlayer.zip'))
$dest=[IO.Path]::GetFullPath((Join-Path $env:LOCALAPPDATA 'Programs\PvPlayer'))
$exe=Join-Path $dest 'PvPlayer.exe'
try{
    if(!$VerifyOnly -and (Get-Process -Name PvPlayer -ErrorAction SilentlyContinue|Where-Object {$_.Path -eq $exe})){throw 'Exit PvPlayer first'}
    $prefix='PvPlayer-x64/'
    $manifest=$zip.GetEntry($prefix+'SHA256SUMS.txt')
    if(!$manifest){throw 'Missing manifest'}
    $reader=[IO.StreamReader]::new($manifest.Open())
    try{
        $sha=[Security.Cryptography.SHA256]::Create()
        while(($line=$reader.ReadLine()) -ne $null){
            $hash,$name=$line -split '  ',2
            $stream=$zip.GetEntry($prefix+$name).Open()
            try{
                $digest=[BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','')
                if($digest -ne $hash){throw "Invalid payload $name"}
            }finally{$stream.Dispose()}
        }
    }finally{$reader.Dispose();$sha.Dispose()}
    foreach($entry in $zip.Entries){
        if(!$entry.FullName.StartsWith($prefix)){throw 'Unexpected entry'}
        if(!$entry.Name){continue}
        $sub=$entry.FullName.Substring($prefix.Length)
        $target=[IO.Path]::GetFullPath((Join-Path $dest $sub))
        if(!$target.StartsWith($dest+'\',[StringComparison]::OrdinalIgnoreCase) -or $sub -match '(?i)(\.ini$|\.pvjpg$|^Cache/)'){throw "Invalid file $sub"}
        if($VerifyOnly){continue}
        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($target))
        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,$target,$true)
    }
}finally{$zip.Dispose()}
if($VerifyOnly){return}
$shell=New-Object -ComObject WScript.Shell
foreach($location in 'DesktopDirectory','Programs'){
    $link=$shell.CreateShortcut((Join-Path ([Environment]::GetFolderPath($location)) 'PvPlayer.lnk'))
    $link.TargetPath=$exe
    $link.WorkingDirectory=$dest
    $link.IconLocation=(Join-Path $dest 'PvPlayer.ico')+',0'
    $link.Description='PvPlayer'
    $link.Arguments=''
    $link.Save()
}
