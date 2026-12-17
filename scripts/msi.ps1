# Windows Installer per-user package. Only standard MSI tables, no custom actions.
param([string]$OutDir,[string]$File,[string]$Version,[string]$Wix=$env:PV_WIX)
$ErrorActionPreference='Stop'
if(!(Test-Path "$Wix/candle.exe")){throw 'Set PV_WIX to WiX 3.14.1 binaries'}
$root=(Resolve-Path -LiteralPath $OutDir).Path
$build=Join-Path (Split-Path -Parent ([IO.Path]::GetFullPath($File))) 'pv-msi'
New-Item -ItemType Directory -Path $build -Force|Out-Null
function ConvertTo-XmlValue($s){[Security.SecurityElement]::Escape([string]$s)}
function Get-PvId([string]$path){
 $bytes=[Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($path.ToLowerInvariant()))
 [guid]::new([byte[]]$bytes[0..15]).ToString()
}
function Get-PvKey([string]$path){'K'+(Get-PvId $path).Replace('-','')}
$files=[Text.StringBuilder]::new()
$defs=[Text.StringBuilder]::new()
$refs=[Text.StringBuilder]::new()
function Add-PvTree($folder,[string]$id) {
 $relative=[IO.Path]::GetRelativePath($root,$folder)
 foreach($f in (Get-ChildItem -LiteralPath $folder -File -Force|Sort-Object Name)){
  $part=[IO.Path]::GetRelativePath($root,$f.FullName)
  $key=Get-PvKey $part
  $uid=Get-PvId $part
  $name=ConvertTo-XmlValue $f.Name
  $src=ConvertTo-XmlValue $f.FullName
  $fid=if($part -eq 'PvPlayer.exe'){'PlayerExe'}else{"F$key"}
  [void]$files.AppendLine("<Component Id='$key' Guid='$uid' Win64='yes'><RegistryValue Root='HKCU' Key='Software\PvPlayer\Installer\Files' Name='$key' Value='1' Type='integer' KeyPath='yes'/><File Id='$fid' Name='$name' Source='$src' Checksum='yes'/></Component>")
  [void]$refs.AppendLine("<ComponentRef Id='$key'/>")
 }
 foreach($d in (Get-ChildItem -LiteralPath $folder -Directory -Force |Sort-Object Name)){
  if($d.Attributes -band [IO.FileAttributes]::ReparsePoint){throw "Unexpected link $d"}
  $child=Get-PvKey ([IO.Path]::GetRelativePath($root,$d.FullName))
  [void]$files.AppendLine("<Directory Id='D$child' Name='$(ConvertTo-XmlValue $d.Name)'>")
  Add-PvTree $d.FullName "D$child"
  [void]$files.AppendLine("</Directory>")
 }
}
Add-PvTree $root INSTALLDIR
foreach($ext in Get-Content -LiteralPath "$root/icons/formats.txt"){
 if($ext -notmatch '^[a-z0-9]{1,5}$'){throw 'Invalid extension'}
 $cmd='&quot;[#PlayerExe]&quot; &quot;%1&quot;'
 [void]$files.AppendLine(@"
<Component Id='Assoc$ext' Guid='$(Get-PvId "assoc-$ext")' Win64='yes'>
<RegistryValue Root='HKCU' Key='Software\PvPlayer\Capabilities\FileAssociations' Name='.$ext' Value='PvPlayer.$ext' Type='string' KeyPath='yes'/>
<RegistryValue Root='HKCU' Key='Software\Classes\PvPlayer.$ext' Value='PvPlayer $($ext.ToUpperInvariant())' Type='string'/>
<RegistryValue Root='HKCU' Key='Software\Classes\PvPlayer.$ext\DefaultIcon' Value='&quot;[INSTALLDIR]icons\$ext.ico&quot;,0' Type='string'/>
<RegistryValue Root='HKCU' Key='Software\Classes\PvPlayer.$ext\shell\open\command' Value='$cmd' Type='string'/>
<RegistryValue Root='HKCU' Key='Software\Classes\.$ext\OpenWithProgids' Name='PvPlayer.$ext' Value='' Type='string'/>
</Component>
"@)
 [void]$defs.AppendLine("<Feature Id='Ext$ext' Level='2' Title='$ext'><ComponentRef Id='Assoc$ext'/></Feature>")
}
$xml=@"
<?xml version="1.0" encoding="utf-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
<Product Id="$(Get-PvId "msi-$Version")" Name="PvPlayer" Version="$Version" Language="1033" Manufacturer="Mengjing_moe" UpgradeCode="F640F84F-351D-410A-B0BF-758C6A2517CE">
<Package InstallerVersion="500" Compressed="yes" InstallScope="perUser" Platform="x64" InstallPrivileges="limited"/>
<MajorUpgrade DowngradeErrorMessage="A newer version of PvPlayer is already installed." Schedule="afterInstallInitialize"/>
<MediaTemplate EmbedCab="yes" CompressionLevel="high"/>
<Icon Id="Pv.ico" SourceFile="$(ConvertTo-XmlValue "$root/PvPlayer.ico")"/>
<Property Id="ARPPRODUCTICON" Value="Pv.ico"/>
<Property Id="ARPNOMODIFY" Value="1"/>
<Property Id="INSTALLLEVEL" Value="1"/>
<Property Id="INSTALLDIR" Secure="yes"><RegistrySearch Id="Previous" Type="raw" Root="HKCU" Key="Software\PvPlayer\Installer" Name="InstallPath" Win64="yes"/></Property>
<Directory Id="TARGETDIR" Name="SourceDir">
<Directory Id="DesktopFolder"/><Directory Id="ProgramMenuFolder"/>
<Directory Id="LocalAppDataFolder"><Directory Id="LocalPrograms" Name="Programs"><Directory Id="INSTALLDIR" Name="PvPlayer">
$files
<Component Id="Shell" Guid="188D8F7D-6356-4240-AD0F-8D6DAD3C0902" Win64="yes">
<RegistryValue Root="HKCU" Key="Software\PvPlayer\Installer" Name="InstallPath" Value="[INSTALLDIR]" Type="string" KeyPath="yes"/>
<RegistryValue Root="HKCU" Key="Software\PvPlayer\Installer" Name="Product" Value="[ProductCode]" Type="string"/>
<RegistryValue Root="HKCU" Key="Software\PvPlayer\Installer" Name="Version" Value="[ProductVersion]" Type="string"/>
<RegistryValue Root="HKCU" Key="Software\RegisteredApplications" Name="PvPlayer" Type="string" Value="Software\PvPlayer\Capabilities"/>
<RegistryValue Root="HKCU" Key="Software\PvPlayer\Capabilities" Name="ApplicationName" Type="string" Value="PvPlayer"/>
<RegistryValue Root="HKCU" Key="Software\PvPlayer\Capabilities" Name="ApplicationDescription" Type="string" Value="Video and image sequence review"/>
<RegistryValue Root="HKCU" Key="Software\PvPlayer\Capabilities" Name="ApplicationIcon" Type="string" Value="&quot;[#PlayerExe]&quot;,0"/>
<Shortcut Id="DesktopLink" Directory="DesktopFolder" Name="PvPlayer" Target="[#PlayerExe]" WorkingDirectory="INSTALLDIR" Icon="Pv.ico"/>
<Shortcut Id="StartLink" Directory="ProgramMenuFolder" Name="PvPlayer" Target="[#PlayerExe]" WorkingDirectory="INSTALLDIR" Icon="Pv.ico"/>
</Component>
</Directory></Directory></Directory></Directory>
<Feature Id="Player" Level="1" Absent="disallow" Title="PvPlayer"><ComponentRef Id="Shell"/>$refs</Feature>
$defs
</Product></Wix>
"@
[IO.File]::WriteAllText("$build/PvPlayer.wxs",$xml)
& "$Wix/candle.exe" -nologo -arch x64 -out "$build/PvPlayer.wixobj" "$build/PvPlayer.wxs"
if($LASTEXITCODE){throw 'MSI compiler failed'}
& "$Wix/light.exe" -nologo -sval -spdb -out $File "$build/PvPlayer.wixobj"
if($LASTEXITCODE){throw 'MSI linker failed'}
