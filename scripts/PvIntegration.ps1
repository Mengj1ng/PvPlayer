param([ValidateSet('Manage','Check','Repair','Register','Unregister')][string]$Task='Manage',[string]$Formats='')
$ErrorActionPreference='Stop'
$exe=Join-Path $PSScriptRoot 'PvPlayer.exe'
$types=@(Get-Content -LiteralPath "$PSScriptRoot\icons\formats.txt" -Encoding ASCII)
if(!$types.Count -or !(Test-Path -LiteralPath $exe -PathType Leaf)){throw 'Incomplete PvPlayer installation'}
foreach($ext in $types){
    if($ext -cnotmatch '^[a-z0-9]{1,4}$' -or !(Test-Path -LiteralPath "$PSScriptRoot\icons\$ext.ico" -PathType Leaf)){throw "Invalid icon $ext"}
}
if($Task -eq 'Check'){Write-Output "OK $($types.Count) file types";return}
$hk=[Microsoft.Win32.Registry]::CurrentUser
$cap='Software\PvPlayer\Capabilities'
$assoc="$cap\FileAssociations"
$apps='Software\RegisteredApplications'
$command='"'+$exe+'" "%1"'
function Write-PvValue([string]$Key,[string]$Name,[string]$Value){
    $reg=$hk.CreateSubKey($Key)
    try{$reg.SetValue($Name,$Value,[Microsoft.Win32.RegistryValueKind]::String)}finally{$reg.Close()}
}
function Read-PvValue([string]$Key,[string]$Name){
    $reg=$hk.OpenSubKey($Key)
    if($reg){try{return $reg.GetValue($Name)}finally{$reg.Close()}}
}
function Remove-PvValue([string]$Key,[string]$Name,[string]$Expected){
    $reg=$hk.OpenSubKey($Key,$true)
    if($reg){try{if($reg.GetValue($Name) -eq $Expected){$reg.DeleteValue($Name,$false)}}finally{$reg.Close()}}
}
$old=@($types|Where-Object {(Read-PvValue $assoc ".$_") -eq "PvPlayer.$_"})
function Save-PvFormats([string[]]$Chosen){
    if($Chosen.Count){
        Write-PvValue $cap ApplicationName 'PvPlayer'
        Write-PvValue $cap ApplicationDescription 'PvPlayer · 视频播放与逐帧审片'
        Write-PvValue $cap ApplicationIcon ('"'+$exe+'",0')
        Write-PvValue $apps PvPlayer $cap
    }
    foreach($ext in $types){
        $id="PvPlayer.$ext"
        $key="Software\Classes\$id"
        $with="Software\Classes\.$ext\OpenWithProgids"
        if($Chosen -contains $ext){
            Write-PvValue $key '' ($ext.ToUpperInvariant()+' 媒体文件')
            Write-PvValue "$key\DefaultIcon" '' ('"'+$PSScriptRoot+'\icons\'+$ext+'.ico",0')
            Write-PvValue "$key\shell\open\command" '' $command
            Write-PvValue $assoc ".$ext" $id
            Write-PvValue $with $id ''
        }elseif(($old -contains $ext) -and (Read-PvValue "$key\shell\open\command" '') -eq $command){
            Remove-PvValue $assoc ".$ext" $id
            Remove-PvValue $with $id ''
            $hk.DeleteSubKeyTree($key,$false)
        }
    }
    $left=$hk.OpenSubKey($assoc)
    if($left){
        $n=$left.ValueCount
        $left.Close()
        if(!$n){Remove-PvValue $apps PvPlayer $cap}
    }
    Add-Type -Namespace Pv -Name Shell -MemberDefinition '[System.Runtime.InteropServices.DllImport("shell32.dll")] public static extern void SHChangeNotify(int id, uint flags, System.IntPtr a, System.IntPtr b);'
    [Pv.Shell]::SHChangeNotify(0x8000000,0,[IntPtr]::Zero,[IntPtr]::Zero)
}
if($Task -eq 'Register'){
    $requested=$Formats -split ','
    Save-PvFormats @($types|Where-Object {$_ -in $requested -or $_ -in $old})
    return
}
if($Task -eq 'Repair'){Save-PvFormats $old;return}
if($Task -eq 'Unregister'){Save-PvFormats @();return}
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[Windows.Forms.Application]::EnableVisualStyles()
$form=[Windows.Forms.Form]::new()
$form.Text='PvPlayer   /   文件关联'
$form.Icon=[Drawing.Icon]::ExtractAssociatedIcon($exe)
$form.AutoScaleMode='Dpi'
$form.Font=[Drawing.Font]::new('Microsoft YaHei UI',10)
$form.ClientSize=[Drawing.Size]::new(580,494)
$form.FormBorderStyle='FixedDialog'
$form.StartPosition='CenterScreen'
$form.MaximizeBox=$false
$hint=[Windows.Forms.Label]::new()
$hint.SetBounds(20,16,540,56)
$hint.Text="勾选要注册的格式。取消勾选将移除本目录注册的对应格式。"+[Environment]::NewLine+"应用后请在 Windows 默认应用中选择 PvPlayer。"
$form.Controls.Add($hint)
$list=[Windows.Forms.CheckedListBox]::new()
$list.SetBounds(20,76,540,340)
$list.CheckOnClick=$true
$list.MultiColumn=$true
$list.ColumnWidth=128
$list.BorderStyle='None'
foreach($ext in $types){[void]$list.Items.Add($ext.ToUpperInvariant(),$old -contains $ext)}
$form.Controls.Add($list)
function New-PvButton($X,$Width,$Title,$Event){
    $btn=[Windows.Forms.Button]::new()
    $btn.SetBounds($X,432,$Width,40)
    $btn.Text=$Title
    $btn.Add_Click($Event)
    $form.Controls.Add($btn)
    return $btn
}
$audio='mp3','flac','wav','ogg','aac','m4a','opus','mka','wma','aiff','alac','ac3','eac3','dts','ape','aif','m4b','oga','caf','wv','amr','mp2'
[void](New-PvButton 20 78 '视频' {for($k=0;$k -lt $types.Count;$k++){$list.SetItemChecked($k,$types[$k] -notin $audio)}})
[void](New-PvButton 104 78 '音频' {for($k=0;$k -lt $types.Count;$k++){$list.SetItemChecked($k,$types[$k] -in $audio)}})
[void](New-PvButton 188 78 '全选' {for($k=0;$k -lt $types.Count;$k++){$list.SetItemChecked($k,$true)}})
[void](New-PvButton 272 78 '全不选' {for($k=0;$k -lt $types.Count;$k++){$list.SetItemChecked($k,$false)}})
$ok=New-PvButton 382 178 '应用并打开默认应用' {
    try{
        $chosen=@($list.CheckedIndices|ForEach-Object {$types[$_]})
        Save-PvFormats $chosen
        $uri=if([Environment]::OSVersion.Version.Build -ge 22000){'ms-settings:defaultapps?registeredAppUser=PvPlayer'}else{'ms-settings:defaultapps'}
        Start-Process $uri
        $form.Close()
    }catch{[void][Windows.Forms.MessageBox]::Show($_.Exception.Message,'PvPlayer')}
}
$ok.FlatStyle='Flat'
$ok.BackColor=[Drawing.Color]::FromArgb(17,62,118)
$ok.ForeColor=[Drawing.Color]::White
[void]$form.ShowDialog()
$form.Dispose()
