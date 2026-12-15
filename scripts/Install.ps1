param([string]$Payload,[switch]$VerifyOnly,[switch]$Remove,[string]$Root,[switch]$Worker,[string]$Formats,[switch]$Keep,[switch]$SandboxTest,[switch]$InterfaceTest)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$regPath='HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\PvPlayer'
function Resolve-PvItem($dir,$sub){
    if(!$sub -or $sub -match '(^[\\/]|:|(^|[\\/])\.\.?([\\/]|$))'){throw "非法路径 $sub"}
    $current=$dir
    foreach($segment in ($sub -split '[/\\]')){
        $current=[IO.Path]::Combine($current,$segment)
        if((Test-Path -LiteralPath $current) -and ((Get-Item -LiteralPath $current -Force).Attributes -band [IO.FileAttributes]::ReparsePoint)){throw "不允许链接目录 $current"}
    }
    $target=[IO.Path]::GetFullPath($current)
    if(!$target.StartsWith($dir+'\',[StringComparison]::OrdinalIgnoreCase)){throw "超出安装目录 $sub"}
    return $target
}
function Read-PvPayload($dir) {
    $archive=Join-Path $PSScriptRoot 'Payload.zip'
    try {
        $source=[IO.File]::OpenRead($Payload)
        try {
            $length=New-Object byte[] 8
            $source.Position=$source.Length-8
            if($source.Read($length,0,8) -ne 8){throw '安装文件不完整'}
            $n=[BitConverter]::ToInt64($length,0)
            if($n -lt 100 -or $n -gt $source.Length-8){throw '安装文件不完整'}
            $source.Position=$source.Length-8-$n
            $dst=[IO.File]::Open($archive,[IO.FileMode]::CreateNew)
            try{$source.CopyTo($dst);$dst.SetLength($n)}finally{$dst.Dispose()}
        }finally{$source.Dispose()}
        $zip=[IO.Compression.ZipFile]::OpenRead($archive)
        try{
            $prefix='PvPlayer-x64/'
            $reader=[IO.StreamReader]::new($zip.GetEntry($prefix+'SHA256SUMS.txt').Open())
            $sums=@{}
            try{while(($line=$reader.ReadLine()) -ne $null){$hash,$name=$line -split '  ',2;$sums[$name]=$hash}}finally{$reader.Dispose()}
            foreach($file in 'PvPlayer.exe','Uninstall.exe','ffmpeg.exe','ffprobe.exe','libmpv-2.dll','PvScopes.dll','PvIntegration.ps1'){
                if(!$sums[$file]){throw "安装文件缺失 $file"}
            }
            $sha=[Security.Cryptography.SHA256]::Create()
            try{
                foreach($entry in $zip.Entries){
                    if(!$entry.FullName.StartsWith($prefix)){throw '无效的安装清单'}
                    if(!$entry.Name){continue}
                    $name=$entry.FullName.Substring($prefix.Length)
                    $target=Resolve-PvItem $dir $name
                    if($name -match '(?i)(\.ini$|\.pvjpg$|^Cache/)'){throw "无效的安装项 $name"}
                    if($sums.ContainsKey($name)){
                        $stream=$entry.Open()
                        try{$digest=[BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','')}finally{$stream.Dispose()}
                        if($sums[$name] -ne $digest){throw "校验失败 $name"}
                        $sums.Remove($name)
                    }
                    if(!$VerifyOnly){
                        [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($target))
                        [IO.Compression.ZipFileExtensions]::ExtractToFile($entry,$target,$false)
                    }
                    $name
                }
                if($sums.Count){throw '文件校验不完整'}
            }finally{$sha.Dispose()}
        }finally{$zip.Dispose()}
    }finally{if([IO.File]::Exists($archive)){[IO.File]::Delete($archive)}}
}
function Invoke-PvSetup {
    if($VerifyOnly){$null=Read-PvPayload $PSScriptRoot;return}
    if(!$Root -or $Root -notmatch '^[a-zA-Z]:[\\/]' -or ![IO.Path]::IsPathRooted($Root)){throw '请选择绝对路径'}
    $dir=[IO.Path]::GetFullPath($Root).TrimEnd('\')
    if($dir.Length -lt 4 -or $dir.StartsWith('\\')){throw '请选择本地磁盘中的独立文件夹'}
    $exe=Join-Path $dir 'PvPlayer.exe'
    if(Get-Process -Name PvPlayer -ErrorAction SilentlyContinue|Where-Object {$_.Path -eq $exe}){throw '请从托盘退出 PvPlayer 后重试'}
    if((Test-Path -LiteralPath $dir) -and ((Get-Item -LiteralPath $dir).Attributes -band [IO.FileAttributes]::ReparsePoint)){throw '请选择非链接目录'}
    $record=Resolve-PvItem $dir 'pv-installed.txt'
    $shell=New-Object -ComObject WScript.Shell
    $links=@('DesktopDirectory','Programs')|ForEach-Object {Join-Path ([Environment]::GetFolderPath($_)) 'PvPlayer.lnk'}
    if($Remove){
        if(!(Test-Path -LiteralPath $record)){throw '未找到安装清单。未删除任何文件。'}
        if(!$SandboxTest -and (Get-ItemProperty -LiteralPath $regPath).InstallLocation -ne $dir){throw '目录与当前安装不匹配'}
        $files=@(Get-Content -LiteralPath $record -Encoding UTF8)
        if(!$Keep){$files+=@('pvplayer-settings.ini','pv-layout.ini','pv-progress.ini')}
        $parents=@{}
        $targets=foreach($file in $files){Resolve-PvItem $dir $file}
        if(!$SandboxTest){
            if(Test-Path -LiteralPath "$dir\PvIntegration.ps1"){& "$dir\PvIntegration.ps1" -Task Unregister}
            foreach($ln in $links){if([IO.File]::Exists($ln) -and $shell.CreateShortcut($ln).TargetPath -eq $exe){[IO.File]::Delete($ln)}}
            $run='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
            if((Get-ItemProperty -LiteralPath $run -Name PvPlayer -ErrorAction SilentlyContinue).PvPlayer -eq ('"'+$exe+'" --background')){Remove-ItemProperty -LiteralPath $run -Name PvPlayer}
        }
        foreach($target in $targets){
            if([IO.File]::Exists($target)){[IO.File]::Delete($target)}
            $parent=[IO.Path]::GetDirectoryName($target)
            while($parent -and $parent -ne $dir){$parents[$parent]=$true;$parent=[IO.Path]::GetDirectoryName($parent)}
        }
        [IO.File]::Delete($record)
        if(!$SandboxTest){Remove-Item -LiteralPath $regPath}
        foreach($path in @($parents.Keys|Sort-Object Length -Descending)+@($dir)){if([IO.Directory]::Exists($path) -and ![IO.Directory]::GetFileSystemEntries($path).Length){[IO.Directory]::Delete($path)}}
        return
    }
    $old=Get-ItemProperty -LiteralPath $regPath -ErrorAction SilentlyContinue
    if(!$SandboxTest -and $old.InstallLocation -and $old.InstallLocation -ne $dir){throw '请在原目录升级，或先卸载旧版本再更换目录'}
    if([IO.Directory]::Exists($dir) -and [IO.Directory]::GetFileSystemEntries($dir).Length -and ![IO.File]::Exists($record) -and !([IO.File]::Exists($exe) -and [IO.File]::Exists("$dir\SHA256SUMS.txt"))){
        $unknown=Get-ChildItem -LiteralPath $dir -Force|Where-Object Name -NotIn 'pvplayer-settings.ini','pv-layout.ini','pv-progress.ini'
        if($unknown){throw '请选择空目录，避免覆盖其它文件'}
    }
    [void][IO.Directory]::CreateDirectory($dir)
    $stage=Join-Path $dir ('.pv-'+[guid]::NewGuid().ToString('N'))
    $backup=Join-Path $stage '.old'
    $written=[Collections.Generic.List[string]]::new()
    $restored=@{}
    $savedLinks=@{}
    [void][IO.Directory]::CreateDirectory($stage)
    try{
        $names=@(Read-PvPayload $stage)
        [IO.File]::WriteAllLines("$stage\pv-installed.txt",[string[]]$names)
        foreach($name in $names+@('pv-installed.txt')){
            $target=Resolve-PvItem $dir $name
            [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($target))
            if([IO.File]::Exists($target)){
                $prior=Join-Path $backup $name
                [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($prior))
                [IO.File]::Move($target,$prior)
                $restored[$target]=$prior
            }
            [IO.File]::Move((Join-Path $stage $name),$target)
            $written.Add($target)
        }
        if($SandboxTest){return}
        $ver=([regex]::Match([IO.File]::ReadAllText("$dir\source\Cargo.toml"),'(?m)^version = "([\d.]+)"')).Groups[1].Value
        foreach($ln in $links){
            if([IO.File]::Exists($ln)){$savedLinks[$ln]=[IO.File]::ReadAllBytes($ln)}else{$savedLinks[$ln]=$null}
            $link=$shell.CreateShortcut($ln)
            $link.TargetPath=$exe;$link.WorkingDirectory=$dir;$link.IconLocation=$exe+',0';$link.Arguments='';$link.Save()
        }
        if(!(Test-Path -LiteralPath $regPath)){[void](New-Item -Path $regPath)}
        $values=@{DisplayName='PvPlayer';DisplayVersion=$ver;Publisher='Mengjing_moe';InstallLocation=$dir;DisplayIcon=$exe;UninstallString=('"'+$dir+'\Uninstall.exe"');NoModify=1;NoRepair=1}
        foreach($key in $values.Keys){Set-ItemProperty -LiteralPath $regPath -Name $key -Value $values[$key]}
        if($Formats){& "$dir\PvIntegration.ps1" -Task Register -Formats $Formats}else{& "$dir\PvIntegration.ps1" -Task Repair}
    }catch{
        $failure=$_
        foreach($target in $written){[IO.File]::Delete($target)}
        foreach($target in $restored.Keys){[IO.File]::Move($restored[$target],$target)}
        foreach($ln in $savedLinks.Keys){if($savedLinks[$ln]){[IO.File]::WriteAllBytes($ln,$savedLinks[$ln])}else{[IO.File]::Delete($ln)}}
        if(!$SandboxTest -and $values){
            if($old){foreach($key in $values.Keys){if($null -ne $old.$key){Set-ItemProperty -LiteralPath $regPath -Name $key -Value $old.$key}}}
            elseif(Test-Path -LiteralPath $regPath){Remove-Item -LiteralPath $regPath}
        }
        throw $failure
    }finally{
        if($stage.StartsWith($dir+'\.pv-',[StringComparison]::OrdinalIgnoreCase) -and [IO.Path]::GetDirectoryName($stage) -eq $dir -and [IO.Directory]::Exists($stage)){[IO.Directory]::Delete($stage,$true)}
    }
}
if($Worker -or $VerifyOnly){Invoke-PvSetup;return}

$script:setupScript=$PSCommandPath
Add-Type -AssemblyName PresentationFramework,PresentationCore,WindowsBase,System.Windows.Forms
[xml]$xaml=@'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Title="PvPlayer" WindowStartupLocation="CenterScreen" WindowStyle="None" ResizeMode="NoResize" AllowsTransparency="True" Background="Transparent" Width="834" Height="528" FontFamily="Microsoft YaHei UI, Segoe UI" Foreground="#F3F5FA" UseLayoutRounding="True" TextOptions.TextFormattingMode="Display" TextOptions.TextRenderingMode="ClearType">
<Window.Resources>
<Style TargetType="Button"><Setter Property="Cursor" Value="Hand"/><Setter Property="Height" Value="38"/><Setter Property="Padding" Value="17,0"/><Setter Property="Margin" Value="6,0,0,0"/><Setter Property="FontSize" Value="14"/><Setter Property="Background" Value="#22252C"/><Setter Property="Foreground" Value="#DAE0EA"/>
<Setter Property="Template"><Setter.Value><ControlTemplate TargetType="Button">
<Grid RenderTransformOrigin=".5,.5"><Grid.RenderTransform><ScaleTransform/></Grid.RenderTransform>
<Border Name="Face" Background="{TemplateBinding Background}" Padding="{TemplateBinding Padding}" CornerRadius="5"><ContentPresenter HorizontalAlignment="Center" VerticalAlignment="Center"/></Border>
<Border Name="Sheen" Background="White" CornerRadius="5" Opacity="0" IsHitTestVisible="False"/></Grid>
<ControlTemplate.Triggers>
<Trigger Property="IsMouseOver" Value="True"><Trigger.EnterActions><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetName="Sheen" Storyboard.TargetProperty="Opacity" To=".09" Duration="0:0:0.1"/></Storyboard></BeginStoryboard></Trigger.EnterActions><Trigger.ExitActions><BeginStoryboard><Storyboard><DoubleAnimation Storyboard.TargetName="Sheen" Storyboard.TargetProperty="Opacity" To="0" Duration="0:0:0.14"/></Storyboard></BeginStoryboard></Trigger.ExitActions></Trigger>
<Trigger Property="IsKeyboardFocused" Value="True"><Setter TargetName="Face" Property="BorderBrush" Value="#A5C8FF"/><Setter TargetName="Face" Property="BorderThickness" Value="1"/></Trigger>
<Trigger Property="IsPressed" Value="True"><Setter TargetName="Face" Property="Opacity" Value=".74"/></Trigger></ControlTemplate.Triggers>
</ControlTemplate></Setter.Value></Setter></Style>
<Style TargetType="CheckBox"><Setter Property="Foreground" Value="#E4E7EF"/><Setter Property="FontSize" Value="14"/><Setter Property="Cursor" Value="Hand"/>
<Setter Property="Template"><Setter.Value><ControlTemplate TargetType="CheckBox">
<Border Name="Tile" Background="Transparent" Padding="0,14" BorderBrush="#272A31" BorderThickness="0,0,0,1"><DockPanel>
<Border Name="Box" DockPanel.Dock="Left" Width="17" Height="17" Background="#2C3039" CornerRadius="3" Margin="0,0,13,0"><Path Name="Tick" Stroke="#10223D" StrokeThickness="2" StrokeStartLineCap="Round" StrokeEndLineCap="Round" StrokeLineJoin="Round" Data="M 4,9 L 7,12 L 13,5" Visibility="Hidden"/></Border>
<ContentPresenter VerticalAlignment="Center"/></DockPanel></Border>
<ControlTemplate.Triggers><Trigger Property="IsChecked" Value="True"><Setter TargetName="Box" Property="Background" Value="#92BCFF"/><Setter TargetName="Tick" Property="Visibility" Value="Visible"/></Trigger>
<Trigger Property="IsMouseOver" Value="True"><Setter TargetName="Tile" Property="Background" Value="#171B22"/></Trigger>
<Trigger Property="IsKeyboardFocused" Value="True"><Setter TargetName="Box" Property="BorderBrush" Value="#D0E4FF"/><Setter TargetName="Box" Property="BorderThickness" Value="1"/></Trigger>
</ControlTemplate.Triggers></ControlTemplate></Setter.Value></Setter></Style>
<Style TargetType="TextBlock" x:Key="Small" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"><Setter Property="FontSize" Value="12"/><Setter Property="Foreground" Value="#909AAB"/><Setter Property="VerticalAlignment" Value="Center"/><Setter Property="HorizontalAlignment" Value="Right"/></Style>
</Window.Resources>
<Viewbox StretchDirection="DownOnly">
<Border Background="#121419" Width="810" Height="504" CornerRadius="13" Margin="12">
<Border.Effect><DropShadowEffect BlurRadius="15" ShadowDepth="3" Opacity=".45"/></Border.Effect>
<Grid Name="Frame"><Grid.ColumnDefinitions><ColumnDefinition Width="324"/><ColumnDefinition/></Grid.ColumnDefinitions>
<Grid Name="Brand" ClipToBounds="True">
<Grid.Clip><RectangleGeometry Rect="0,0,337,504" RadiusX="13" RadiusY="13"/></Grid.Clip>
<Grid.Background><LinearGradientBrush StartPoint=".1,0" EndPoint=".75,1"><GradientStop Color="#101B34"/><GradientStop Color="#081227" Offset=".42"/><GradientStop Color="#10132C" Offset=".78"/><GradientStop Color="#0C1020" Offset="1"/></LinearGradientBrush></Grid.Background>
<Canvas Width="324" Height="504" ClipToBounds="True">
<Ellipse Width="550" Height="535" Canvas.Left="-185" Canvas.Top="-44"><Ellipse.Fill><RadialGradientBrush><GradientStop Color="#913344BD"/><GradientStop Color="#002A3DB5" Offset="1"/></RadialGradientBrush></Ellipse.Fill></Ellipse>
<Ellipse Width="370" Height="338" Canvas.Left="35" Canvas.Top="112"><Ellipse.Fill><RadialGradientBrush><GradientStop Color="#75336DDB"/><GradientStop Color="#00083EAE" Offset="1"/></RadialGradientBrush></Ellipse.Fill></Ellipse>
<Canvas Name="GridLines" Opacity=".20"/>
<Canvas Name="Signal" Width="324" Height="504" RenderTransformOrigin=".5,.5" IsHitTestVisible="False"><Canvas.RenderTransform><ScaleTransform/></Canvas.RenderTransform></Canvas>
<Path Stroke="#8EBDD9FF" StrokeThickness="1" Data="M29,134 L29,123 L40,123 M284,123 L295,123 L295,134 M29,370 L29,381 L40,381 M284,381 L295,381 L295,370"/>
</Canvas>
<StackPanel Orientation="Horizontal" VerticalAlignment="Top" Margin="28,26,0,0">
<Border Width="26" Height="26" Background="#E7F0FF" CornerRadius="8"><Path Fill="#142653" Data="M 9,6.5 Q 9,5 11,6 L 20,12 Q 21.5,13 20,14 L 11,20 Q 9,21 9,19.5 Z"/></Border>
<TextBlock FontSize="19" FontWeight="SemiBold" Margin="9,-1,0,0" VerticalAlignment="Center">PvPlayer</TextBlock></StackPanel>
<Grid VerticalAlignment="Bottom" Margin="29,0,29,27">
<TextBlock FontFamily="Consolas" FontSize="12" Foreground="#B9C7E0" Name="VersionLabel">v0.9.0</TextBlock>
<TextBlock HorizontalAlignment="Right" FontFamily="Consolas" FontSize="12" Foreground="#9FAEC9" Name="Status">Windows  /  x64</TextBlock></Grid>
</Grid>
<Grid Grid.Column="1"><Grid.RowDefinitions><RowDefinition Height="76"/><RowDefinition/><RowDefinition Height="85"/></Grid.RowDefinitions>
<Grid Name="Header" Background="Transparent">
<StackPanel Margin="42,4,0,0" Orientation="Horizontal" VerticalAlignment="Center">
<Border Background="#29313E" Width="42" Height="3" CornerRadius="1"><Border Name="RailOne" Background="#8DBAFF" CornerRadius="1"/></Border>
<Border Background="#29313E" Width="42" Height="3" CornerRadius="1" Margin="5,0,0,0"><Border Name="RailTwo" Background="#8DBAFF" CornerRadius="1" RenderTransformOrigin="0,.5"><Border.RenderTransform><ScaleTransform ScaleX="0"/></Border.RenderTransform></Border></Border>
<TextBlock Name="Step" FontSize="13" Margin="13,0,0,0" FontWeight="Medium" Foreground="#9BA7BE"/></StackPanel>
<Button Name="Cancel" Background="Transparent" HorizontalAlignment="Right" VerticalAlignment="Top" Margin="0,12,12,0" Width="34" Height="34" Padding="0" IsCancel="True" ToolTip="关闭"><Path Stroke="#CED3DF" StrokeThickness="1.35" Data="M 0,0 L 11,11 M 11,0 L 0,11"/></Button>
</Grid>
<Grid Grid.Row="1" Margin="42,0" ClipToBounds="True">
<StackPanel Name="Page" Margin="0,2,0,0">
<TextBlock Name="Heading" FontFamily="Microsoft YaHei UI" FontSize="27" Margin="0,0,0,9" FontWeight="Bold"/>
<TextBlock Name="Body" Foreground="#B3BDCE" FontSize="14" LineHeight="22" TextWrapping="Wrap" Margin="0,0,0,22"/>
<StackPanel Name="Location">
<TextBlock FontSize="13" FontWeight="SemiBold" Foreground="#E6E8F0" Margin="0,0,0,9">安装位置</TextBlock>
<Grid><Grid.ColumnDefinitions><ColumnDefinition/><ColumnDefinition Width="80"/></Grid.ColumnDefinitions>
<Border Background="#1E2128" CornerRadius="5"><DockPanel>
<Path Margin="13,0,0,0" VerticalAlignment="Center" Stroke="#A9BCD8" StrokeThickness="1.35" StrokeLineJoin="Round" Data="M0,2 Q0,0 2,0 L6,0 L8,2 L15,2 Q17,2 17,4 L17,12 Q17,14 15,14 L2,14 Q0,14 0,12 Z M0,5 L17,5"/>
<TextBox Name="PathBox" FontFamily="Segoe UI, Microsoft YaHei UI" Background="Transparent" Foreground="#E0E7F1" BorderThickness="0" VerticalAlignment="Center" Margin="8,0" FontSize="13" CaretBrush="White"/></DockPanel></Border>
<Button Grid.Column="1" Name="Browse" Content="浏览"/></Grid></StackPanel>
<StackPanel Name="Includes" Margin="0,26,0,0">
<TextBlock FontSize="12" Foreground="#8992A4" Margin="0,0,0,9">随附组件</TextBlock>
<Grid Height="31"><Path HorizontalAlignment="Left" VerticalAlignment="Center" Data="M1,1 H17 V13 H1 Z M7,4 L12,7 L7,10 Z" Stroke="#8AB4F8" StrokeThickness="1.25" StrokeLineJoin="Round"/><TextBlock VerticalAlignment="Center" Margin="32,0" FontSize="13">视频播放</TextBlock><TextBlock Style="{StaticResource Small}">libmpv</TextBlock></Grid>
<Grid Height="31"><Path HorizontalAlignment="Left" VerticalAlignment="Center" StrokeStartLineCap="Round" StrokeEndLineCap="Round" Data="M1,11 V6 M5,14 V1 M9,12 V4 M13,15 V0 M17,11 V6" Stroke="#8AB4F8" StrokeThickness="1.6"/><TextBlock VerticalAlignment="Center" Margin="32,0" FontSize="13">音频分析与媒体探测</TextBlock><TextBlock Style="{StaticResource Small}">FFmpeg  /  ffprobe</TextBlock></Grid>
<Grid Height="31"><Path HorizontalAlignment="Left" VerticalAlignment="Center" Data="M1,0 V14 H18 M3,10 L7,5 L11,8 L17,1" Stroke="#8AB4F8" StrokeThickness="1.4" StrokeLineJoin="Round"/><TextBlock VerticalAlignment="Center" Margin="32,0" FontSize="13">色彩监看</TextBlock><TextBlock Style="{StaticResource Small}">HDRScopes</TextBlock></Grid>
</StackPanel>
<StackPanel Name="Options">
<CheckBox Name="Video"><Grid><TextBlock>视频文件</TextBlock><TextBlock Style="{StaticResource Small}">MP4   MOV   MKV   WebM   MXF</TextBlock></Grid></CheckBox>
<CheckBox Name="Audio"><Grid><TextBlock>音频文件</TextBlock><TextBlock Style="{StaticResource Small}">WAV   FLAC   AAC   MP3</TextBlock></Grid></CheckBox>
<CheckBox Name="Transport"><Grid><TextBlock>传输流</TextBlock><TextBlock Style="{StaticResource Small}">TS   M2TS   MTS</TextBlock></Grid></CheckBox>
</StackPanel>
<CheckBox Name="KeepBox" IsChecked="True" Content="保留偏好设置、进度和工作区"/>
<ProgressBar Name="Busy" Height="4" Margin="0,26" Foreground="#90BFFF" Background="#29384B" BorderThickness="0"/>
</StackPanel><Image Name="Previous" IsHitTestVisible="False" Stretch="None" VerticalAlignment="Top" HorizontalAlignment="Left" Margin="0,2,0,0" Opacity="0"/>
</Grid>
<Grid Grid.Row="2" Margin="42,0,42,8"><Grid.ColumnDefinitions><ColumnDefinition/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
<Button Name="Back" Margin="-10,0,0,0" Padding="10,0" Background="Transparent" Foreground="#BAC3D3" HorizontalAlignment="Left" Content="返回"/>
<Button Grid.Column="1" Name="Next" IsDefault="True" Background="#9FC4FF" Foreground="#0E203A" FontSize="14" FontWeight="SemiBold" MinWidth="116"/>
</Grid></Grid></Grid></Border></Viewbox></Window>
'@
$window=[Windows.Markup.XamlReader]::Load([Xml.XmlNodeReader]::new($xaml))
$space=[Windows.SystemParameters]::WorkArea
$fit=[Math]::Min(1.0,[Math]::Min($space.Width/$window.Width,$space.Height/$window.Height))
$window.Width*=$fit;$window.Height*=$fit
foreach($name in 'Brand','Signal','GridLines','RailTwo','Previous','Page','Includes','Step','Heading','Body','Location','PathBox','Browse','Options','Video','Audio','Transport','KeepBox','Busy','Status','Next','Back','Cancel','Header'){Set-Variable -Name $name -Value $window.FindName($name)}
$installed=(Get-ItemProperty -LiteralPath $regPath -ErrorAction SilentlyContinue).InstallLocation
$PathBox.Text=if($Remove){$Root}elseif($installed){$installed}else{Join-Path $env:LOCALAPPDATA 'Programs\PvPlayer'}
$Header.Add_MouseLeftButtonDown({if($_.LeftButton -eq 'Pressed'){$window.DragMove()}})
$Browse.Add_Click({
    $dialog=[Windows.Forms.FolderBrowserDialog]::new()
    $dialog.Description='选择安装目录，自动创建 PvPlayer 文件夹'
    if($dialog.ShowDialog() -eq 'OK'){
        $folder=$dialog.SelectedPath
        if([IO.Path]::GetFileName($folder) -ne 'PvPlayer'){$folder=Join-Path $folder 'PvPlayer'}
        $PathBox.Text=$folder
    }
    $dialog.Dispose()
})
$Brand.Add_MouseLeftButtonDown({if($_.LeftButton -eq 'Pressed'){$window.DragMove()}})
# Vector artwork stays at native resolution on mixed-DPI displays.
$grid=[Windows.Shapes.Path]::new()
$grid.Stroke='#7AA6F9';$grid.StrokeThickness=0.55
$lines=[Text.StringBuilder]::new()
for($i=-4;$i -le 4;$i++){
    $x=162+32*$i;$y=252+32*$i
    [void]$lines.Append("M$x,124 V380 M30,$y H294 ")
}
$grid.Data=[Windows.Media.Geometry]::Parse($lines.ToString())
[void]$GridLines.Children.Add($grid)
$ink=[Windows.Media.LinearGradientBrush]::new()
$ink.StartPoint=[Windows.Point]::new(0.24,0.05)
$ink.EndPoint=[Windows.Point]::new(0.74,0.96)
foreach($stop in @(@(0,'#B1FCFF'),@(.18,'#45D5FF'),@(.43,'#368AFF'),@(.63,'#7970FF'),@(.84,'#C99DFF'),@(1,'#FFCBED'))){
    $ink.GradientStops.Add([Windows.Media.GradientStop]::new([Windows.Media.ColorConverter]::ConvertFromString($stop[1]),$stop[0]))
}
# A single pass of light traces the film edge on first paint.
if([Windows.SystemParameters]::ClientAreaAnimation){
    $window.Add_Loaded({
        for($i=1;$i -le 4;$i++){
            $light=[Windows.Media.Animation.ColorAnimation]::new()
            $light.To=[Windows.Media.ColorConverter]::ConvertFromString('#C7EEFF')
            $light.BeginTime=[TimeSpan]::FromMilliseconds(240+$i*125)
            $light.Duration=[Windows.Duration]::new([TimeSpan]::FromMilliseconds(365))
            $light.AutoReverse=$true;$light.FillBehavior='Stop'
            $ink.GradientStops[$i].BeginAnimation([Windows.Media.GradientStop]::ColorProperty,$light)
        }
    })
}
$forms=@()
foreach($style in 'play','wave','done'){
    $canvas=[Windows.Controls.Canvas]::new()
    $canvas.Width=324;$canvas.Height=504;$canvas.Opacity=0
    $canvas.RenderTransformOrigin=[Windows.Point]::new(.5,.5)
    $canvas.RenderTransform=[Windows.Media.ScaleTransform]::new()
    [void]$Signal.Children.Add($canvas)
    $forms+=$canvas
    for($i=0;$i -le 52;$i++){
        $u=$i/52.0
        $v=[Math]::Sin($u*[Math]::PI)
        $line=[Windows.Shapes.Path]::new()
        $line.Stroke=$ink;$line.StrokeThickness=.85
        $line.Opacity=.55+.38*[Math]::Pow(2*$u-1,4)
        if($style -eq 'play'){
            # Vary the three bends independently so each strand crosses the next.
            $a=@(69,202, 59,127, 88,127, 157,163, 211,191, 302,218, 269,267, 249,297, 154,374, 104,352, 58,331, 79,274, 69,202)
            $b=@(118,186, 104,134, 167,198, 190,216, 223,242, 249,280, 207,303, 145,337, 114,294, 102,275, 83,246, 126,215, 118,186)
            $bend=@(-18,-15, 3,0, -12,16, 9,12, 28,-12, 9,19, -6,1, -24,-26, 27,-9, 8,-12, -36,15, 30,13, -18,-15)
            $p=for($k=0;$k -lt $a.Length;$k++){[Math]::Round($a[$k]*(1-$u)+$b[$k]*$u+$v*$bend[$k],2)}
            $d="M $($p[0]) $($p[1]) C "
            $d+=$p[2..25] -join ' '
        }elseif($style -eq 'wave'){
            $y=296-88*$u;$x=119+73*$u
            $d="M 0,252 C 50,$y 72,$(119+227*$u) $x,252 C 209,$(390-314*$u) 266,$(311-93*$u) 324,252"
        }else{
            $d="M 66,$(229+34*$u) Q 100,$(249+38*$u) 136,$(299+26*$u) Q 186,$(218+63*$u) 260,$(179+34*$u)"
        }
        $line.Data=[Windows.Media.Geometry]::Parse($d)
        $line.Data.Freeze()
        [void]$canvas.Children.Add($line)
    }
}
function Move-PvValue($obj,$prop,[double]$to,[int]$ms){
    $from=[double]$obj.GetValue($prop)
    $obj.BeginAnimation($prop,$null)
    $obj.SetValue($prop,$to)
    if([Windows.SystemParameters]::ClientAreaAnimation -and $from -ne $to){
        $anim=[Windows.Media.Animation.DoubleAnimation]::new($from,$to,[Windows.Duration]::new([TimeSpan]::FromMilliseconds($ms)))
        $anim.EasingFunction=[Windows.Media.Animation.CubicEase]::new()
        $anim.EasingFunction.EasingMode='EaseOut'
        $anim.FillBehavior='Stop'
        $obj.BeginAnimation($prop,$anim)
    }
}
function Set-PvSignal([int]$id){
    $target=if($id -eq 4){2}elseif($id -eq 1 -or $id -eq 3){1}else{0}
    Move-PvValue $RailTwo.RenderTransform ([Windows.Media.ScaleTransform]::ScaleXProperty) ([int]($id -ne 0)) 280
    for($j=0;$j -lt $forms.Count;$j++){
        $form=$forms[$j];$t=$form.RenderTransform
        $enter=$j -eq $target
        if($enter -and $form.Opacity -lt .01){
            $t.ScaleX=.76;$t.ScaleY=if($j -eq 1){.12}else{.8}
        }
        Move-PvValue $form ([Windows.UIElement]::OpacityProperty) ([int]$enter) $(if($enter){395}else{170})
        $size=if($enter){1.0}else{1.14}
        Move-PvValue $t ([Windows.Media.ScaleTransform]::ScaleXProperty) $size 530
        Move-PvValue $t ([Windows.Media.ScaleTransform]::ScaleYProperty) $size 600
    }
    $Signal.RenderTransform.BeginAnimation([Windows.Media.ScaleTransform]::ScaleYProperty,$null)
    if([Windows.SystemParameters]::ClientAreaAnimation -and $id -eq 3){
        $pulse=[Windows.Media.Animation.DoubleAnimation]::new(1.0,.44,[Windows.Duration]::new([TimeSpan]::FromMilliseconds(690)))
        $pulse.AutoReverse=$true;$pulse.RepeatBehavior=[Windows.Media.Animation.RepeatBehavior]::Forever
        $pulse.EasingFunction=[Windows.Media.Animation.SineEase]::new()
        $pulse.EasingFunction.EasingMode='EaseInOut'
        $Signal.RenderTransform.BeginAnimation([Windows.Media.ScaleTransform]::ScaleYProperty,$pulse)
    }
}
$script:index=-1
function Show-PvPage([int]$id){
    $direction=if($id -lt $script:index){-1}else{1}
    $first=$script:index -lt 0
    if(!$first -and $Page.ActualWidth -gt 0 -and $Page.ActualHeight -gt 0 -and [Windows.SystemParameters]::ClientAreaAnimation){
        $oldPage=[Windows.Media.Imaging.RenderTargetBitmap]::new([int]$Page.ActualWidth,[int]$Page.ActualHeight,96,96,[Windows.Media.PixelFormats]::Pbgra32)
        $oldPage.Render($Page)
        $Previous.Source=$oldPage
        $short=[Windows.Duration]::new([TimeSpan]::FromMilliseconds(88))
        $Previous.BeginAnimation([Windows.UIElement]::OpacityProperty,[Windows.Media.Animation.DoubleAnimation]::new(0.9,0.0,$short))
        $Previous.RenderTransform=[Windows.Media.TranslateTransform]::new()
        $Previous.RenderTransform.BeginAnimation([Windows.Media.TranslateTransform]::XProperty,[Windows.Media.Animation.DoubleAnimation]::new(0.0,[double](-18*$direction),$short))
    }
    $script:index=$id
    if($first -and [Windows.SystemParameters]::ClientAreaAnimation){
        $window.Add_Loaded({Set-PvSignal $script:index})
    }else{Set-PvSignal $id}
    foreach($item in $Location,$Includes,$Options,$KeepBox,$Busy,$Back){$item.Visibility='Collapsed'}
    $Next.Visibility='Visible';$Cancel.IsEnabled=$true
    $Busy.IsIndeterminate=$false
    $Step.Text=if($Remove){'移除应用'}else{'安装向导'}
    switch($id){
        0 {$Heading.Text='安装 PvPlayer';$Step.Text='01   安装位置';$Body.Text='选择程序的存放位置。更新时将保留你的偏好设置。';$Location.Visibility='Visible';$Includes.Visibility='Visible';$Back.Visibility='Visible';$Back.Content='取消';$Next.Content='下一步   →'}
        1 {$Step.Text='02   文件关联';$Heading.Text='选择文件关联';$Body.Text='安装后，在 Windows 默认应用中确认所选格式。
留空可保留原有的打开方式。';$Options.Visibility='Visible';$Back.Visibility='Visible';$Back.Content='←   返回';$Next.Content='开始安装'}
        2 {$Heading.Text='卸载 PvPlayer？';$Back.Visibility='Visible';$Back.Content='取消';$Body.Text='将移除程序、快捷方式和文件关联。你的素材会保留。';$KeepBox.Visibility='Visible';$Next.Content='卸载'}
        3 {$Step.Text=if($Remove){'正在卸载'}else{'正在安装'};$Heading.Text=if($Remove){'正在移除程序'}else{'正在校验和安装'};$Body.Text=$PathBox.Text;$Busy.Visibility='Visible';$Busy.IsIndeterminate=$true;$Next.Visibility='Collapsed';$Cancel.IsEnabled=$false}
        4 {$Step.Text='完成';$Heading.Text=if($Remove){'卸载完成'}else{'安装完成'};$Body.Text=if($Remove){'已移除 PvPlayer。'}elseif($script:selected){'下一步将在系统默认应用中确认文件关联。'}else{'现在可以从桌面或开始菜单打开 PvPlayer。'};$Next.Content=if($script:selected){'设置默认应用'}else{'完成'}}
        5 {$Heading.Text='操作未完成';$Body.Text=$script:problem;$Next.Content='返回检查'}
    }
    if([Windows.SystemParameters]::ClientAreaAnimation){
        $ease=[Windows.Media.Animation.CubicEase]::new();$ease.EasingMode='EaseOut'
        $time=[Windows.Duration]::new([TimeSpan]::FromMilliseconds(210))
        $move=[Windows.Media.Animation.DoubleAnimation]::new([double]($direction*22),0.0,$time);$move.EasingFunction=$ease
        $Page.RenderTransform=[Windows.Media.TranslateTransform]::new()
        $Page.RenderTransform.BeginAnimation([Windows.Media.TranslateTransform]::XProperty,$move)
        # Let the previous text leave before the next heading becomes legible.
        $Page.Opacity=0.0
        $fade=[Windows.Media.Animation.DoubleAnimation]::new(0.0,1.0,[Windows.Duration]::new([TimeSpan]::FromMilliseconds(150)))
        $fade.BeginTime=[TimeSpan]::FromMilliseconds($(if($first){0}else{79}))
        $Page.BeginAnimation([Windows.UIElement]::OpacityProperty,$fade)
    }
}
$timer=[Windows.Threading.DispatcherTimer]::new()
$timer.Interval=[TimeSpan]::FromMilliseconds(70)
$timer.Add_Tick({
    if(!$script:job.IsCompleted){return}
    $timer.Stop()
    try{
        $null=$script:ps.EndInvoke($script:job)
        if($script:ps.HadErrors){throw $script:ps.Streams.Error[0]}
        Show-PvPage 4
    }catch{$script:problem=$_.Exception.GetBaseException().Message;Show-PvPage 5}finally{$script:ps.Dispose()}
    if($InterfaceTest -and $SandboxTest){$window.Close()}
})
$Back.Add_Click({if($script:index -eq 1){Show-PvPage 0}else{$window.Close()}})
$window.Add_Closing({if($script:index -eq 3){$_.Cancel=$true}})
$Next.Add_Click({
    if($script:index -eq 0){Show-PvPage 1;return}
    if($script:index -eq 5){if($Remove){Show-PvPage 2}else{Show-PvPage 0};return}
    if($script:index -eq 4){
        if($script:selected){
            $uri=if([Environment]::OSVersion.Version.Build -ge 22000){'ms-settings:defaultapps?registeredAppUser=PvPlayer'}else{'ms-settings:defaultapps'}
            Start-Process $uri
        }
        $window.Close();return
    }
    $set=@()
    if($Video.IsChecked){$set+='mp4,mov,mkv,avi,webm,m4v,mxf,flv,wmv,3gp,mpg,mpeg,m2v,qt,vob,rmvb,ogv,3g2,asf,divx,dv,hevc,h264,h265,av1,ivf,m2p,mpv,ogm,rm,m1v,mod,vro,mpv2,m4s,f4v'}
    if($Audio.IsChecked){$set+='wav,mp3,flac,ogg,aac,m4a,opus,mka,wma,aiff,alac,ac3,eac3,dts,ape,aif,m4b,oga,caf,wv,amr,mp2'}
    if($Transport.IsChecked){$set+='ts,mts,m2ts,m2t,trp,tod'}
    $script:selected=$set -join ','
    Show-PvPage 3
    $script:ps=[PowerShell]::Create()
    [void]$script:ps.AddCommand($script:setupScript).AddParameters(@{Payload=$Payload;Worker=$true;Root=$PathBox.Text;Remove=[bool]$Remove;Keep=[bool]$KeepBox.IsChecked;Formats=$script:selected;SandboxTest=[bool]$SandboxTest})
    $script:job=$script:ps.BeginInvoke();$timer.Start()
})
if($Remove){Show-PvPage 2}else{Show-PvPage 0}
if($InterfaceTest){
    if($SandboxTest){
        $PathBox.Text=$Root
        $window.Add_ContentRendered({
            if(!$Remove){Show-PvPage 1}
            $Next.RaiseEvent([Windows.RoutedEventArgs]::new([Windows.Controls.Button]::ClickEvent))
        })
    }else{0..5|ForEach-Object {Show-PvPage $_};$window.Add_ContentRendered({$window.Close()})}
}
[void]$window.ShowDialog()
if($InterfaceTest -and $script:problem){throw $script:problem}
if($Remove -and !$SandboxTest -and !$InterfaceTest -and [IO.Path]::GetFileName($PSScriptRoot) -match '^PvPlayer-\d+-\d+$' -and [IO.Path]::GetDirectoryName($PSScriptRoot) -eq [IO.Path]::GetTempPath().TrimEnd('\')){
    [IO.File]::Delete($PSCommandPath);[IO.Directory]::Delete($PSScriptRoot)
}
