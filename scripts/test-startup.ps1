# Inspect the actual Windows executable. Rust's test harness can discard
# the playback entry point, including its static DLL imports.
param(
    [Parameter(Mandatory)][string]$Exe,
    [switch]$Launch
)
$ErrorActionPreference='Stop'
$path=(Get-Item -LiteralPath $Exe).FullName
$pe=[System.Reflection.PortableExecutable.PEReader]::new([IO.File]::OpenRead($path))
try {
    $directory=$pe.PEHeaders.PEHeader.ImportTableDirectory
    $imports=$pe.GetSectionData($directory.RelativeVirtualAddress)
    $names=for($i=0;$i+20 -le $directory.Size;$i+=20){
        # The fourth DWORD of IMAGE_IMPORT_DESCRIPTOR is the DLL name RVA.
        $rva=[BitConverter]::ToInt32([byte[]]$imports.GetContent(($i+12),4),0)
        if (!$rva){break}
        $name=$pe.GetSectionData($rva)
        $bytes=[byte[]]$name.GetContent(0,[Math]::Min(512,$name.Length))
        $end=[Array]::IndexOf($bytes,[byte]0)
        if($end -lt 1){throw 'Invalid DLL import name'}
        [Text.Encoding]::ASCII.GetString($bytes,0,$end)
    }
    $invalid=$names | Where-Object {$_ -match '\.dll\.dll$'}
    if ($invalid){throw "Duplicate DLL extension in release binary: $invalid"}
    if ($names -notcontains 'imm32.dll'){throw 'Expected the Windows IME library imm32.dll'}
    Write-Host "Release imports OK ($($names.Count) descriptors, imm32.dll)"
} finally {
    $pe.Dispose()
}
if ($Launch){
    $dir=Split-Path -Parent $path
    if (!(Test-Path -LiteralPath "$dir/libmpv-2.dll")){throw 'Missing libmpv next to player'}
    $player=Start-Process -FilePath $path -WorkingDirectory $dir -ArgumentList '--verify-startup' -WindowStyle Hidden -PassThru
    try {
        if (!$player.WaitForExit(30000)){
            $player.Kill()
            throw 'Timed out waiting for hidden player startup'
        }
        if ($player.ExitCode -ne 0){throw "Player startup failed: $($player.ExitCode)"}
        Write-Host 'Release startup OK (window, input, libmpv)'
    } finally {
        $player.Dispose()
    }
}
