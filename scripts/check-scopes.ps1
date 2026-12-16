# Compile a test executable outside the application bundle. Run in the
# shader directory so the D3D compiler uses production include files.
param([string]$Clang=$env:PV_CLANG,[switch]$Warp,[string]$Csv)
$ErrorActionPreference='Stop'
if(!$Clang){ $Clang='clang++.exe' }
$root=(Resolve-Path "$PSScriptRoot/..").Path
$target=if($env:CARGO_TARGET_DIR){[IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)}else{"$root/target"}
$dir=(New-Item -ItemType Directory -Path "$target/calibration" -Force).FullName
if(!$Csv){$Csv=Join-Path $dir $(if($Warp){'warp.csv'}else{'gpu.csv'})}
$Csv=[IO.Path]::GetFullPath($Csv)
$exe=Join-Path $dir 'check-scopes.exe'
& $Clang '-std=c++20' '-O2' '-static' '-DNOMINMAX' '-DWIN32_LEAN_AND_MEAN' "-I$root/native/HDRScopes/src" "$root/tests/scopes_gpu.cpp" -ld3d11 -ld3dcompiler -o $exe
if($LASTEXITCODE){throw 'Scope calibration compilation failed'}
Push-Location "$root/native/HDRScopes/shaders"
try{
    $driver=if($Warp){'--warp'}else{'--hardware'}
    $lines=& $exe $driver
    $rc=$LASTEXITCODE
    if($lines){$lines|Set-Content -Encoding utf8 -LiteralPath $Csv; $lines}
    if($rc -or !$lines){throw "Scope calibration failed ($driver, $rc)"}
}finally{Pop-Location}
