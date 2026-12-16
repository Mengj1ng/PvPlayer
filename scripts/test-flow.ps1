param([string]$Target)
$ErrorActionPreference='Stop'
$dir=Join-Path $Target ('flow-test-'+[guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($dir)
Copy-Item "$PSScriptRoot/flow.ps1","$PSScriptRoot/Folder.cs" -Destination $dir
$text=[IO.File]::ReadAllText("$PSScriptRoot/Flow.cs").Replace('    protected override void OnRender(DrawingContext dc) {','
    public double Now {get {return clock.Elapsed.TotalMilliseconds;}}
    public static void CheckThreshold() {
        double x=SystemParameters.MinimumHorizontalDragDistance, y=SystemParameters.MinimumVerticalDragDistance;
        if(PvWindowInput.Crossed(new Vector(0,0)) || PvWindowInput.Crossed(new Vector(-x*.99,y*.99)) ||
           !PvWindowInput.Crossed(new Vector(-x,0)) || !PvWindowInput.Crossed(new Vector(0,y)))
            throw new InvalidOperationException("Unexpected drag threshold");
    }
    // Route events only through the isolated WPF surfaces, without moving the system pointer.
    public static void Button(UIElement target, bool down) {
        var e=new MouseButtonEventArgs(Mouse.PrimaryDevice, Environment.TickCount, MouseButton.Left);
        if(down) {
            e.RoutedEvent=Mouse.PreviewMouseDownEvent;
            target.RaiseEvent(e);
        }
        e.RoutedEvent=down ? UIElement.MouseLeftButtonDownEvent : UIElement.MouseLeftButtonUpEvent;
        target.RaiseEvent(e);
    }
    public readonly System.Collections.Generic.List<double> Times=new System.Collections.Generic.List<double>();
    protected override void OnRender(DrawingContext dc) {
        Times.Add(clock.Elapsed.TotalMilliseconds);')
[IO.File]::WriteAllText("$dir/Flow.cs",$text)
$driver=@'
using System;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;
class Test {
 [STAThread] static int Main(){
    PvFlow.CheckThreshold();
    var flow=new PvFlow();
    var panel=new Grid();panel.Children.Add(flow);
    var w=new Window{Width=330,Height=530,Left=-4000,Top=-4000,ShowInTaskbar=false,ShowActivated=false,Content=panel};
    new PvWindowInput(w,panel,new Grid());
    int count=0, holds=0, before=0;
    var timer=new DispatcherTimer{Interval=TimeSpan.FromMilliseconds(65)};
    timer.Tick+=delegate{
        if(count%5==0){before=flow.Times.Count;PvFlow.Button(panel,true);flow.Select(count/5,true);}
        if(count%5==4){PvFlow.Button(panel,false);if(flow.Times.Count>before+1)holds++;}
        if(++count==20){timer.Stop();w.Close();}
    };
    timer.Start();w.ShowDialog();
    return holds==4?0:1;
 }
}
'@
[IO.File]::WriteAllText("$dir/Test.cs",$driver)
$fx="$env:SystemRoot\Microsoft.NET\Framework64\v4.0.30319"
& "$fx\csc.exe" /nologo /target:winexe /optimize+ "/out:$dir\test.exe" "/r:$fx\WPF\WindowsBase.dll" "/r:$fx\WPF\PresentationCore.dll" "/r:$fx\WPF\PresentationFramework.dll" "/r:$fx\System.Xaml.dll" "$dir\Flow.cs" "$dir\Test.cs"
if($LASTEXITCODE){throw 'compile'}
$p=Start-Process -FilePath "$dir/test.exe" -WindowStyle Hidden -Wait -PassThru
if($p.ExitCode){throw "Flow test failed $($p.ExitCode)"}
'Four click/hold cycles passed'
