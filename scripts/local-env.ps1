# Optional. Activate the portable GNU toolchain staged for this workspace.
# Dot-source from PowerShell with . ./scripts/local-env.ps1 -ToolRoot <path>
param([Parameter(Mandatory)][string]$ToolRoot)
$toolDir = (Resolve-Path -LiteralPath $ToolRoot).Path
$llvm = Join-Path $toolDir 'rust/lib/rustlib/x86_64-pc-windows-gnu/bin'
if (!(Test-Path "$llvm/llvm-dlltool.exe")) { throw "Portable toolchain unavailable under $toolDir" }
$env:PATH = "$toolDir\rust\bin;$llvm\self-contained;$env:PATH"
# The older cache/config.toml points at a vendor snapshot predating zune-jpeg.
$env:CARGO_HOME = if (Test-Path -LiteralPath "$toolDir/kit-home/config.toml") {
    Join-Path $toolDir 'kit-home'
} else {
    Join-Path $toolDir 'cache'
}
$env:CARGO_TARGET_DIR = Join-Path $toolDir 'target'
$env:RUSTFLAGS = $null
$pvRustFlags = @('-C','link-self-contained=yes','-C',"dlltool=$llvm\llvm-dlltool.exe")
# Vendored dependencies can embed the build user's full path in panic sites
# even after stripping symbols. Map both path separators without splitting
# paths at spaces. Do not rewrite an entire drive when the tools are at root.
$pvWorkspace = Split-Path -Parent $toolDir
if ($pvWorkspace -and $pvWorkspace -ne [IO.Path]::GetPathRoot($pvWorkspace)) {
    $pvRustFlags += "--remap-path-prefix=$pvWorkspace=/pvplayer"
    $pvRustFlags += "--remap-path-prefix=$($pvWorkspace.Replace('\','/'))=/pvplayer"
}
$env:CARGO_ENCODED_RUSTFLAGS = $pvRustFlags -join [char]31
$clang=Join-Path $toolDir "llvm-mingw-20261202-ucrt-x86_64/bin/clang++.exe"
if(Test-Path $clang){$env:PV_CLANG=$clang}
if (Test-Path -LiteralPath "$toolDir/wix314/candle.exe") {
    $env:PV_WIX = Join-Path $toolDir 'wix314'
}
if (Test-Path -LiteralPath "$toolDir/ff90.zip") {
    $env:PV_FFMPEG_ARCHIVE = Join-Path $toolDir 'ff90.zip'
}
# Keep a system build with encoders first for generating test fixtures.
$mediaBin = Join-Path $toolDir 'ff90/ffmpeg-n8.1.4-24-ge1b5b997de-win64-lgpl-8.1/bin'
if (Test-Path -LiteralPath "$mediaBin/ffmpeg.exe") {
    $env:PATH += ";$mediaBin"
}
