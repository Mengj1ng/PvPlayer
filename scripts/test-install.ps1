param([Parameter(Mandatory)][string]$Setup)
# Exercise payload verification, upgrade, rollback and uninstall without touching the real user profile.
$ErrorActionPreference='Stop'
$test=Join-Path ([IO.Path]::GetTempPath()) ('PvPlayer-Test-'+[guid]::NewGuid().ToString('N'))
$root=Join-Path $test 'Review Player'
[void][IO.Directory]::CreateDirectory($test)
$install=Join-Path $test 'Install.ps1'
Copy-Item -LiteralPath "$PSScriptRoot/Install.ps1" -Destination $install
function Test-PvPayload {
    & $install -Worker -Root $root -Payload $Setup -SandboxTest
    if(!(Test-Path -LiteralPath "$root\Uninstall.exe")){throw 'missing uninstaller'}
}
try{
    Test-PvPayload
    $config=Join-Path $root 'pvplayer-settings.ini'
    [IO.File]::WriteAllText($config,'keep')
    $asset=Join-Path $root 'artist.txt'
    [IO.File]::WriteAllText($asset,'personal')
    $hash=(Get-FileHash -LiteralPath "$root\PvPlayer.exe").Hash
    Test-PvPayload
    if([IO.File]::ReadAllText($config) -ne 'keep'){throw 'lost preferences'}
    $lock=[IO.File]::Open("$root\Uninstall.exe",'Open','Read','None')
    try{
        $failed=$false
        try{Test-PvPayload}catch{$failed=$true}
        if(!$failed){throw 'failed to exercise rollback'}
    }finally{$lock.Dispose()}
    if($hash -ne (Get-FileHash -LiteralPath "$root\PvPlayer.exe").Hash){throw 'rollback failed'}
    & $install -Worker -Root $root -Remove -Keep -SandboxTest
    if(!(Test-Path -LiteralPath $config) -or !(Test-Path -LiteralPath $asset) -or (Test-Path -LiteralPath "$root\PvPlayer.exe")){throw 'invalid uninstall'}
    'INSTALL OK, UPGRADE OK, ROLLBACK OK, UNINSTALL OK'
}finally{
    if([IO.Path]::GetDirectoryName($test) -eq [IO.Path]::GetTempPath().TrimEnd('\') -and [IO.Path]::GetFileName($test) -match '^PvPlayer-Test-[0-9a-f]{32}$'){[IO.Directory]::Delete($test,$true)}
}
