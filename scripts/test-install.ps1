param([Parameter(Mandatory)][string]$Setup,[string]$OutDir)
$ErrorActionPreference='Stop'
$check=Start-Process -FilePath $Setup -ArgumentList '--verify' -WindowStyle Hidden -Wait -PassThru
if($check.ExitCode){throw "Invalid embedded MSI or XAML $($check.ExitCode)"}
$path=$Setup.Replace('-Setup.exe','.msi')
if(!(Test-Path $path)){throw 'Missing MSI'}
$wi=New-Object -ComObject WindowsInstaller.Installer
$db=$wi.GetType().InvokeMember('OpenDatabase','InvokeMethod',$null,$wi,@((Resolve-Path $path).Path,0))
foreach($name in 'File','Registry','Feature','Shortcut','InstallExecuteSequence','Upgrade'){
 $view=$db.GetType().InvokeMember('OpenView','InvokeMethod',$null,$db,@("SELECT * FROM "+$name))
 $view.GetType().InvokeMember('Execute','InvokeMethod',$null,$view,$null)
 if(!$view.GetType().InvokeMember('Fetch','InvokeMethod',$null,$view,$null)){throw "Missing $name"}
}
# Check the actual execution order. The WiX decompiler can infer the wrong
# MajorUpgrade schedule even when the sequence table is correct.
$view=$db.GetType().InvokeMember('OpenView','InvokeMethod',$null,$db,@('SELECT `Action`, `Sequence` FROM `InstallExecuteSequence`'))
$view.GetType().InvokeMember('Execute','InvokeMethod',$null,$view,$null)
$seq=@{}
while($row=$view.GetType().InvokeMember('Fetch','InvokeMethod',$null,$view,$null)){
 $action=$row.GetType().InvokeMember('StringData','GetProperty',$null,$row,@(1))
 $seq[$action]=$row.GetType().InvokeMember('IntegerData','GetProperty',$null,$row,@(2))
}
if(!$seq.FindRelatedProducts -or !$seq.InstallInitialize -or
    $seq.RemoveExistingProducts -le $seq.InstallInitialize -or
    $seq.RemoveExistingProducts -ge $seq.InstallFiles){throw 'Unsafe major upgrade order'}
'Validated setup, associations, MSI files and upgrade order'
if($OutDir){
 if(!$env:PV_WIX){throw 'WiX dark.exe is required for payload verification'}
 $root=(Resolve-Path -LiteralPath $OutDir).Path
 $dir=Join-Path (Split-Path -Parent $root) ('msi-check-'+[guid]::NewGuid().ToString('N'))
 [void][System.IO.Directory]::CreateDirectory($dir)
 & "$env:PV_WIX/dark.exe" -nologo -x $dir $path "$dir/package.wxs"
 if($LASTEXITCODE){throw 'MSI extraction failed'}
 [xml]$xml=Get-Content "$dir/package.wxs" -Raw
 $product=$xml.Wix.Product
 if([guid]$product.UpgradeCode -ne [guid]'F640F84F-351D-410A-B0BF-758C6A2517CE'){throw 'Wrong upgrade family'}
 $id=[Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes("msi-$($product.Version)"))
 if([guid]$product.Id -ne [guid]::new([byte[]]$id[0..15])){throw 'Unexpected MSI product ID'}
 if($xml.SelectNodes("//*[local-name()='Property' and @Id='INSTALLDIR']/*[local-name()='RegistrySearch' and @Root='HKCU' and @Key='Software\PvPlayer\Installer' and @Name='InstallPath']").Count -ne 1){throw 'Missing upgrade directory search'}
 foreach($entry in @{Product='[ProductCode]';InstallPath='[INSTALLDIR]';Version='[ProductVersion]'}.GetEnumerator()){
   if($xml.SelectNodes("//*[local-name()='RegistryValue' and @Root='HKCU' and @Key='Software\PvPlayer\Installer' and @Name='$($entry.Key)' and @Value='$($entry.Value)']").Count -ne 1){throw "Missing installer registration $($entry.Key)"}
 }
 $features=@($product.Feature | ForEach-Object {$_.Id})
 foreach($ext in Get-Content "$root/icons/formats.txt"){
   if($features -cnotcontains "Ext$ext" -or !(Test-Path -LiteralPath "$root/icons/$ext.ico")){throw "Missing file association $ext"}
 }
 if($xml.SelectNodes("//*[local-name()='CustomAction']").Count){throw 'Custom actions not allowed in setup'}
 foreach($ext in 'png','exr'){
   if($xml.SelectNodes("//*[local-name()='Feature' and @Id='Ext$ext' and @Level='2']").Count -ne 1){throw "Image format not opt-in: $ext"}
 }
 $sources=@(Get-ChildItem -LiteralPath $root -File -Force -Recurse)
 if((Get-ChildItem -LiteralPath "$dir/File" -File -Force).Count -ne $sources.Count){throw 'MSI payload count mismatch'}
 foreach($f in $sources){
   $p=[IO.Path]::GetRelativePath($root,$f.FullName)
   $id=if($p -eq 'PvPlayer.exe'){'PlayerExe'}else{
     $digest=[Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($p.ToLowerInvariant()))
     'FK'+[guid]::new([byte[]]$digest[0..15]).ToString('N')
   }
   if((Get-FileHash -LiteralPath "$dir/File/$id").Hash -ne (Get-FileHash -LiteralPath $f.FullName).Hash){throw "Payload mismatch: $p"}
 }
 Write-Host "MSI verified: $($sources.Count) files, $($features.Count-1) optional features. Extraction at $dir"
}
