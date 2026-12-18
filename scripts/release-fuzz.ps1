# Offline release review. No installation, media opening, network or UI interaction.
[CmdletBinding()]
param(
    [string]$Package,
    [switch]$PackageOnly,
    [ValidateRange(1,100000)][int]$Cases=1024,
    [uint32]$Seed=130551
)
$ErrorActionPreference='Stop'
if ($PackageOnly -and !$Package) { throw 'Specify -Package <path to PvPlayer-x64>' }
if (!$PackageOnly) {
    $casesBefore=$env:PROPTEST_CASES
    $seedBefore=$env:PROPTEST_RNG_SEED
    Push-Location "$PSScriptRoot/.."
    try {
        $env:PROPTEST_CASES="$Cases"
        $env:PROPTEST_RNG_SEED="$Seed"
        Write-Host "Review regression suite (seed $Seed, default $Cases cases)"
        & cargo test --locked --offline --bin pvplayer -- timeline:: scopes:: prefs:: notes:: library:: locale:: ink:: view:: ui_test:: report:: skin:: preview:: deliver:: layers:: exr_color:: sequence:: quick:: lifecycle:: integration:: prompt:: --test-threads=1
        if ($LASTEXITCODE) { throw 'Review regression suite failed' }
    } finally {
        $env:PROPTEST_CASES=$casesBefore
        $env:PROPTEST_RNG_SEED=$seedBefore
        Pop-Location
    }
}
if (!$Package) { return }
$dir=(Get-Item -LiteralPath $Package).FullName
$files=Get-ChildItem -LiteralPath $dir -Force -File -Recurse
# Only tracked build sources ship scripts. Reject stray helpers and stale copies.
$repo=(Resolve-Path "$PSScriptRoot/..").Path
if (Test-Path -LiteralPath "$repo/.git") {
    $scripts=@(& git -C $repo ls-files -- 'scripts/*.ps1' 'scripts/*.cjs' 'scripts/*.py')
    if ($LASTEXITCODE -or !$scripts.Count) { throw 'Unable to verify tracked build scripts' }
} else {
    # Rebuild from a source distribution without Git metadata.
    $scripts=@(Get-ChildItem -LiteralPath $PSScriptRoot -File | Where-Object Extension -In '.ps1','.py','.cjs' | ForEach-Object { "scripts/$($_.Name)" })
}
foreach ($file in $files) {
    if ($file.Extension -notin '.ps1','.psm1','.psd1','.cmd','.bat','.js','.vbs','.wsf','.hta','.cjs','.py','.pyw','.mjs','.vbe','.jse','.wsh','.lnk','.url') { continue }
    $relative=[IO.Path]::GetRelativePath($dir,$file.FullName).Replace('\','/')
    if ($relative -cnotmatch '^source/(scripts/[^/]+\.(?:ps1|py|cjs))$' -or $Matches[1] -cnotin $scripts) {
        throw "Unexpected script in package: $relative"
    }
    $source=Join-Path $repo $Matches[1]
    if ((Get-FileHash -LiteralPath $file.FullName).Hash -ne (Get-FileHash -LiteralPath $source).Hash) {
        throw "Build script mismatch: $relative"
    }
}
$allowedClips='alpha-4444.mov','charts/709-tv.mkv','charts/709-pc.mkv','charts/2020-pq.mkv','charts/2020-hlg.mkv'
$required='PvPlayer.exe','PvCheck.exe','PvIntegration.exe','PvScopes.dll','libmpv-2.dll','ffmpeg.exe','ffprobe.exe'
$checks=@{}
foreach ($line in (Get-Content -LiteralPath "$dir/SHA256SUMS.txt")) {
    if ($line -notmatch '^([0-9A-Fa-f]{64})  ([A-Za-z0-9._/-]+)$') { throw 'Malformed SHA256SUMS entry' }
    $name=$Matches[2]
    $digest=$Matches[1]
    if ($name -match '(^/|//|(?:^|/)\.\.?(?:/|$))' -or $checks.ContainsKey($name)) { throw 'Unexpected or repeated hash path' }
    $checks[$name]=$digest
    if ((Get-FileHash -LiteralPath (Join-Path $dir $name) -Algorithm SHA256).Hash -ne $digest) {
        throw "Digest mismatch for $name"
    }
}
foreach ($name in $required) {
    if (!$checks.ContainsKey($name)) { throw "Missing checksum for $name" }
}
# Scan in chunks including overlaps for UTF-8 and UTF-16LE paths; do not print matched identities.
$paths=[regex]::new('(?i)(?:[a-z]:[\\/]Users[\\/]|[a-z]\x00:\x00[\\/]\x00U\x00s\x00e\x00r\x00s\x00[\\/]\x00)')
$buffer=[byte[]]::new(2MB)
$failures=0
foreach ($file in $files) {
    $relative=$file.FullName.Substring($dir.Length+1).Replace('\','/')
    if ($file.Extension -in '.ini','.pvjpg','.pvreview','.part','.log','.pdb','.tmp','.html','.pdf','.mp4','.mp3','.wav','.mxf','.m4a','.srt','.ass','.pngseq','.exr' -or
        ($file.Extension -in '.mov','.mkv' -and $relative -notin $allowedClips) -or
        $relative -match '(^|/)(\.git|Cache|samples)/') {
        throw 'Unexpected personal settings, cache, report or media file in package'
    }
    if ($file.Extension -in '.exe','.dll' -and !$checks.ContainsKey($relative)) { throw 'Untracked executable in package' }
    $stream=$file.OpenRead()
    try {
        $tail=''
        while (($read=$stream.Read($buffer,0,$buffer.Length)) -gt 0) {
            $chunk=$tail+[Text.Encoding]::ASCII.GetString($buffer,0,$read)
            if ($paths.IsMatch($chunk)) {
                Write-Warning "User profile path in $relative"
                $failures++
                break
            }
            $tail=$chunk.Substring([Math]::Max(0,$chunk.Length-24))
        }
    } finally { $stream.Dispose() }
}
if ($failures) { throw "Embedded profile paths found in $failures files" }
& "$PSScriptRoot/test-startup.ps1" -Exe "$dir/PvPlayer.exe"
Write-Host "Package accepted ($($files.Count) files, $($checks.Count) SHA-256 entries, no profile paths)"
