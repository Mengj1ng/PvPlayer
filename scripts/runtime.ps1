# Fetch the pinned Windows x64 build only when it isn't present.
param([string]$Archive, [string]$SevenZip = "7z")
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$folder = Join-Path $root 'vendor/libmpv'
$dll = Join-Path $folder 'libmpv-2.dll'
$expected = 'b29179c942106965c572ab41f8745f280ce41fd8f2bced8d3debe697b99c45bf'
$archiveHash = '75e04f585df219aba663f00121834955e4e838eb9a419f60af2ed27e1865c6d9'
$url = 'https://github.com/zhongfly/mpv-winbuild/releases/download/2026-12-13-55de5f1627/mpv-dev-lgpl-x86_64-20261213-git-55de5f1627.7z'
function Assert-Artifact([string]$Path, [string]$Digest) {
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash -ne $Digest) {
        throw "SHA-256 mismatch for $Path"
    }
}
New-Item -ItemType Directory -Force $folder | Out-Null
if (!(Test-Path -LiteralPath $dll)) {
    if (!$Archive) {
        $Archive = Join-Path $folder 'libmpv.7z'
        if (!(Test-Path -LiteralPath $Archive)) {
            Invoke-WebRequest -Uri $url -OutFile $Archive
        }
    }
    Assert-Artifact $Archive $archiveHash
    & $SevenZip e $Archive "-o$folder" -y libmpv-2.dll
    if ($LASTEXITCODE) { throw "7-Zip extraction failed" }
}
Assert-Artifact $dll $expected
Write-Host 'libmpv-2.dll verified.'
