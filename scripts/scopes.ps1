# Requires PowerShell 7 and llvm-mingw (x64 UCRT).
param([string]$Clang=$env:PV_CLANG)
$ErrorActionPreference='Stop'
if(!$Clang){$Clang='clang++.exe'}
$compiler=(Get-Command $Clang -CommandType Application | Select-Object -First 1).Source
$root=(Resolve-Path "$PSScriptRoot/..").Path
$target=if($env:CARGO_TARGET_DIR){[IO.Path]::GetFullPath($env:CARGO_TARGET_DIR)}else{"$root/target"}
$obj="$target/hdrobj"
New-Item -ItemType Directory -Force $obj|Out-Null
$base="$root/native/HDRScopes"
$gui="$base/third_party/imgui"
& "$PSScriptRoot/imgui.ps1"
$files=@(Get-ChildItem "$base/src" -Filter '*.cpp' -File -Recurse)
$files+=foreach($line in Get-Content "$PSScriptRoot/imgui.sha256"){
    if($line.EndsWith('.cpp')){Get-Item -LiteralPath (Join-Path $gui ($line -split '  ',2)[1])}
}
$files+=Get-Item "$root/native/adapter.cpp","$root/native/text.cpp"
$headers=(Get-ChildItem "$root/native" -Recurse -File -Include '*.h','*.inl'|Measure-Object LastWriteTimeUtc -Maximum).Maximum
$files|ForEach-Object -ThrottleLimit 5 -Parallel {
    $o="$using:obj/$($_.Name).o"
    if((Test-Path $o) -and (Get-Item $o).LastWriteTimeUtc -gt $_.LastWriteTimeUtc -and (Get-Item $o).LastWriteTimeUtc -gt $using:headers){return}
    & $using:compiler '-std=c++20' '-O2' '-Wno-nontrivial-memcall' '-Wno-pragma-pack' '-Wno-microsoft' '-Wno-unknown-pragmas' '-Wno-missing-braces' '-Wno-nonportable-include-path' '-DNDEBUG' '-DUNICODE' '-D_UNICODE' '-DNOMINMAX' '-DWIN32_LEAN_AND_MEAN' '-DHDRSCOPES_SHADER_DIR=""' "-I$using:base/src" "-I$using:gui" -c $_.FullName -o $o 2>&1 |ForEach-Object {"$_"}
    if($LASTEXITCODE){throw "Failed to compile $_"}
}
$objects=$files|ForEach-Object { (Get-Item "$obj/$($_.Name).o").FullName }
& $compiler -shared -static -s -o "$obj/PvScopes.dll" @objects -ld3d11 -ld3dcompiler -ldxgi -ldxguid -ldwmapi -ldwrite -lgdi32 -limm32
if($LASTEXITCODE){throw 'PvScopes link failed'}
foreach($dir in 'release','release/deps','debug','debug/deps'){
    $out="$target/$dir"
    New-Item "$out/shaders" -ItemType Directory -Force|Out-Null
    Copy-Item "$base/shaders/*","$root/native/video.hlsl" "$out/shaders" -Force
    Copy-Item "$obj/PvScopes.dll" $out -Force
}
Get-FileHash "$obj/PvScopes.dll"
