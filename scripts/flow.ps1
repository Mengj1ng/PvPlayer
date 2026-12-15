param([Parameter(Mandatory)][string]$Target)
$ErrorActionPreference='Stop'
$fx="$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319"
$dll=Join-Path $Target 'PvFlow.dll'
& "$fx\csc.exe" /nologo /target:library /optimize+ "/out:$dll" "/r:$fx\WPF\WindowsBase.dll" "/r:$fx\WPF\PresentationCore.dll" "/r:$fx\WPF\PresentationFramework.dll" "/r:$fx\System.Xaml.dll" "$PSScriptRoot\Flow.cs" "$PSScriptRoot\Folder.cs"
if($LASTEXITCODE){throw 'Motion renderer build failed'}
# Load from memory to avoid locking the installation or creating a second temporary DLL.
$bytes=[Convert]::ToBase64String([IO.File]::ReadAllBytes($dll))
$script=[IO.File]::ReadAllText("$PSScriptRoot\Install.ps1")
if(!$script.Contains('# EMBED_PV_FLOW')){throw 'Missing installation artwork marker'}
$body=$script.Replace('# EMBED_PV_FLOW',"[void][Reflection.Assembly]::Load([Convert]::FromBase64String('$bytes'))")
[IO.File]::WriteAllText("$Target/InstallerUI.ps1",$body,[Text.UTF8Encoding]::new($true))
