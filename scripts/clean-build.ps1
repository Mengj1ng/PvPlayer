# PowerShell 7. Preview by default. Never follow CARGO_TARGET_DIR into a shared cache.
[CmdletBinding(SupportsShouldProcess)]
param(
    [ValidateRange(0,3650)][int]$Days = 14,
    [switch]$Workspace,
    [switch]$Apply
)
$ErrorActionPreference = 'Stop'
$repo = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
if (!(Test-Path -LiteralPath "$repo/Cargo.toml" -PathType Leaf) -or
    !(Select-String -LiteralPath "$repo/Cargo.toml" -Pattern '^name = "pvplayer"$' -Quiet)) {
    throw 'Run the script from the PvPlayer source tree.'
}
$base = $repo
$targets = @('target')
if ($Workspace) {
    $base = [IO.Directory]::GetParent($repo).Parent.FullName
    if ($repo -ne (Join-Path $base 'outputs/Mplayer') -or
        !(Test-Path -LiteralPath "$repo/.git") -or !(Test-Path -LiteralPath "$base/work/rust/bin/cargo.exe")) {
        throw 'Expected outputs/Mplayer and the portable toolchain in work/rust.'
    }
    $targets = @('work/target','work/kit-target')
}

function Test-PvDirectory([string]$Path) {
    $dir = Get-Item -LiteralPath $Path -Force
    $resolved = (Resolve-Path -LiteralPath $dir.FullName).ProviderPath
    if (!$dir.PSIsContainer -or ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        $resolved -ne [IO.Path]::GetFullPath($Path) -or
        !$resolved.StartsWith(($base + [IO.Path]::DirectorySeparatorChar),[StringComparison]::OrdinalIgnoreCase)) {
        throw "Unsafe build directory: $Path"
    }
    return $resolved
}

function Get-PvBuildCache {
    $cutoff = [DateTime]::UtcNow.AddDays(-$Days)
    if ($Workspace) { $null = Test-PvDirectory (Join-Path $base 'work') }
    foreach ($target in $targets) {
        $root = Join-Path $base $target
        if (!(Test-Path -LiteralPath $root)) { continue }
        $root = Test-PvDirectory $root
        $marker = Join-Path $root 'CACHEDIR.TAG'
        if (!(Test-Path -LiteralPath $marker -PathType Leaf) -or
            (Get-Content -LiteralPath $marker -TotalCount 1) -ne 'Signature: 8a477f597d28d172789f06886806bc55') {
            Write-Warning "Skipping unmarked directory $root"
            continue
        }
        # Retain top-level binaries and tool assets. Cargo regenerates these five trees together.
        foreach ($profile in 'debug','release') {
            $path = Join-Path $root $profile
            if (!(Test-Path -LiteralPath $path)) { continue }
            $path = Test-PvDirectory $path
            if (!(Test-Path -LiteralPath "$path/.cargo-lock" -PathType Leaf)) { continue }
            $children = foreach ($name in '.fingerprint','deps','build','examples','incremental') {
                $child = Join-Path $path $name
                if (Test-Path -LiteralPath $child) { Test-PvDirectory $child }
            }
            if (!$children) { continue }
            $latest = [DateTime]::MinValue
            [long]$bytes = 0
            $files = 0
            foreach ($child in $children) {
                $tree = @(Get-Item -LiteralPath $child -Force) + @(Get-ChildItem -LiteralPath $child -Recurse -Force)
                foreach ($item in $tree) {
                    if (($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
                        $item.Name -in '.git','.svn','Cargo.toml' -or
                        $item.Extension -in '.ini','.mov','.mp4','.exr','.aep','.psd') {
                        throw "Unexpected input or link in cache: $($item.FullName)"
                    }
                    if ($item.LastWriteTimeUtc -gt $latest) { $latest = $item.LastWriteTimeUtc }
                    if (!$item.PSIsContainer) { $bytes += $item.Length; $files++ }
                }
            }
            [pscustomobject]@{
                Path=$path; Trees=@($children); Files=$files; Bytes=$bytes
                LastWriteUtc=$latest; Eligible=($latest -le $cutoff)
            }
        }
    }
}

$plan = @(Get-PvBuildCache)
if (!$plan.Count) { Write-Host 'No managed build caches found.'; return }
$plan | Select-Object Path,Files,@{Name='MiB';Expression={[math]::Round($_.Bytes / 1MB,1)}},LastWriteUtc,Eligible | Format-Table -AutoSize
if (!$Apply) { Write-Host 'Preview only. Add -Apply to remove eligible build trees.'; return }
if (Get-Process -Name cargo,rustc,rustdoc -ErrorAction SilentlyContinue) {
    throw 'A Rust build is running. Retry when builds have finished.'
}
foreach ($entry in $plan) {
    if (!$entry.Eligible) { continue }
    foreach ($tree in $entry.Trees) {
        $path = Test-PvDirectory $tree
        if ((Split-Path -Parent $path) -ne $entry.Path) { throw 'Build path changed' }
        if ($PSCmdlet.ShouldProcess($path,'Remove generated build tree')) {
            Remove-Item -LiteralPath $path -Force -Recurse
        }
    }
}
