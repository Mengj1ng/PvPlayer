param([string]$Target,[string]$Version,[string]$Msi,[string]$Setup,[string[]]$Formats)
$ErrorActionPreference='Stop'
$fx="$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319"
if($Version -notmatch '^\d+\.\d+\.\d+$' -or ($Formats|Where-Object {$_ -notmatch '^[a-z0-9]{1,5}$'})){throw 'Invalid version or file type'}
$hash=(Get-FileHash -LiteralPath $Msi).Hash
[IO.File]::WriteAllText("$Target\PvPayload.cs",@"
[assembly:System.Reflection.AssemblyVersion("$Version.0")]
static class Payload {
    public const string Version="$Version", Sha="$hash", Formats="$($Formats -join ',')";
}
"@)
& "$PSScriptRoot\export-icon.ps1" -Target "$Target\SetupLogo.png"
& "$fx\csc.exe" /nologo /codepage:65001 /target:winexe /platform:x64 /optimize+ "/out:$Setup" "/r:$fx\WPF\WindowsBase.dll" "/r:$fx\WPF\PresentationCore.dll" "/r:$fx\WPF\PresentationFramework.dll" "/r:$fx\System.Xaml.dll" "/win32icon:$PSScriptRoot\..\assets\PvPlayer.ico" "/resource:$Msi,PvPlayer.msi" "/resource:$Target\SetupLogo.png,Logo.png" "/r:$fx\System.Drawing.dll" "/resource:$PSScriptRoot\Setup.xaml,Setup.xaml" "$PSScriptRoot\Flow.cs" "$PSScriptRoot\Folder.cs" "$PSScriptRoot\Setup.cs" "$PSScriptRoot\PlayerDialog.cs" "$Target\PvPayload.cs"
if($LASTEXITCODE){throw 'Setup compiler failed'}
