param([Parameter(Mandatory)][string]$Setup)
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
'Validated setup, associations, MSI files and upgrade tables'
