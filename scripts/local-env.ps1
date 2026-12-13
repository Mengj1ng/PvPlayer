# Optional. Activate the portable GNU toolchain staged for this workspace.
# Dot-source from PowerShell with . ./scripts/local-env.ps1 -ToolRoot <path>
param([Parameter(Mandatory)][string]$ToolRoot)
$toolDir = (Resolve-Path -LiteralPath $ToolRoot).Path
$llvm = Join-Path $toolDir 'rust/lib/rustlib/x86_64-pc-windows-gnu/bin'
if (!(Test-Path "$llvm/llvm-dlltool.exe")) { throw "Portable toolchain unavailable under $toolDir" }
$env:PATH = "$toolDir\rust\bin;$llvm\self-contained;$env:PATH"
$env:CARGO_HOME = Join-Path $toolDir 'cache'
$env:CARGO_TARGET_DIR = Join-Path $toolDir 'target'
$env:RUSTFLAGS = $null
$env:CARGO_ENCODED_RUSTFLAGS = @('-C','link-self-contained=yes','-C',"dlltool=$llvm\llvm-dlltool.exe") -join [char]31
$clang=Join-Path $toolDir "llvm-mingw-20261202-ucrt-x86_64/bin/clang++.exe"
if(Test-Path $clang){$env:PV_CLANG=$clang}
