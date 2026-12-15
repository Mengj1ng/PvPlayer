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
$source=[IO.File]::ReadAllText("$PSScriptRoot/Install.ps1").Replace('[Windows.SystemParameters]::ClientAreaAnimation','$true')
$driver=@'
$window.ShowInTaskbar=$false
$window.ShowActivated=$false
$PathBox.Text='%LocalAppData%\Programs\PvPlayer'
[PvFlow]::CheckThreshold()
$pageInput.KeyboardPage=$true
Show-PvPage 1
if($RailTwo.RenderTransform.HasAnimatedProperties -or $RailTwo.RenderTransform.ScaleX -ne 1){throw 'Keyboard navigation must settle immediately'}
Show-PvPage 0
$seq=@(0,1,0,1,3,4)
$times=@(0,1740,1860,2020,3580,5490)
$script:k=0
$script:button=0
$script:clicks=[Collections.Generic.List[string]]::new()
$holds=@(640,920,1100,1370,2730,3010,4370,4650,6520,6800)
$sw=[Diagnostics.Stopwatch]::new()
$run=[Windows.Threading.DispatcherTimer]::new()
$run.Interval=[TimeSpan]::FromMilliseconds(26)
$run.Add_Tick({
    if($script:button -lt $holds.Count -and $sw.ElapsedMilliseconds -ge $holds[$script:button] -and
       ($script:button % 2 -eq 0 -or $flow.Now - $script:startTime -ge 180)){
        $surface=if($script:button -in 2,3){$Header}else{$Brand}
        $down=($script:button % 2 -eq 0)
        if($down){$script:startTime=$flow.Now}
        [PvFlow]::Button($surface,$down)
        if($down -and !$surface.IsMouseCaptured){throw 'Press did not reach drag surface'}
        if(!$down){
            if($surface.IsMouseCaptured){throw 'Button release retained capture'}
            $script:clicks.Add("$($surface.Name) $script:startTime $($flow.Now)")
        }
        $script:button++
    }
    if($script:button -eq 4 -and $sw.ElapsedMilliseconds -ge 1480 -and !$script:rapid){
        $script:rapid=$true
        for($i=0;$i -lt 5;$i++){
            [PvFlow]::Button($Brand,$true)
            [PvFlow]::Button($Brand,$false)
            if($Brand.IsMouseCaptured){throw 'Rapid clicks retained capture'}
        }
    }
    if($script:k -lt 5 -and $sw.ElapsedMilliseconds -ge $times[$script:k+1]){
        $script:k++
        Show-PvPage $seq[$script:k]
    }
    if($sw.ElapsedMilliseconds -gt 7650){
        $run.Stop()
        if(!$script:rapid){throw 'Rapid clicks were not exercised'}
        [IO.File]::WriteAllLines("$PSScriptRoot/holds.txt",$script:clicks)
        [IO.File]::WriteAllLines("$PSScriptRoot/times.txt",[string[]]$flow.Times)
        $window.Close()
    }
})
$window.Add_Loaded({$sw.Start();$run.Start()})
[void]$window.ShowDialog()
'@
[IO.File]::WriteAllText("$dir/Install.ps1",$source.Substring(0,$source.IndexOf('if($InterfaceTest){'))+$driver,[Text.UTF8Encoding]::new($true))
& "$dir/flow.ps1" -Target $dir
$p=Start-Process powershell.exe -ArgumentList ('-NoProfile -NonInteractive -STA -ExecutionPolicy Bypass -File "'+$dir+'\InstallerUI.ps1" -InterfaceTest') -PassThru -WindowStyle Hidden -RedirectStandardError "$dir/errors.txt"
if(!$p.WaitForExit(24000) -or $p.ExitCode){Get-Content "$dir/errors.txt" -Tail 10;throw 'WPF test failed'}
$frames=@(Get-Content "$dir/times.txt"|ForEach-Object {[double]$_}|Where-Object {$_ -ge 500})
$samples=Get-Content "$dir/holds.txt"
if($samples.Count -ne 5){throw 'Missing press or release'}
foreach($row in $samples){
    $name,$start,$end=$row.Split(' ')
    $held=@($frames|Where-Object {$_ -ge [double]$start -and $_ -le [double]$end})
    $gaps=for($i=1;$i -lt $frames.Count;$i++){
        if($frames[$i] -ge [double]$start -and $frames[$i-1] -le [double]$end){$frames[$i]-$frames[$i-1]}
    }
    $max=[math]::Round(($gaps|Measure-Object -Maximum).Maximum,2)
    $duration=[math]::Round([double]$end-[double]$start)
    Write-Host "$name press: $duration ms, $($held.Count) redraws, max gap $max ms"
    if($held.Count -lt 2 -or $max -ge 100){throw 'Press blocked the artwork dispatcher'}
}
if($frames.Count -lt 2){throw 'No motion observed'}
$diff=@(for($i=1;$i -lt $frames.Count;$i++){$frames[$i]-$frames[$i-1]})|Sort-Object
[pscustomobject]@{Redraws=$frames.Count;Fps=[math]::Round(($frames.Count-1)*1000/($frames[-1]-$frames[0]),2);MedianMs=[math]::Round($diff[[int]($diff.Count*.5)],2);P95ms=[math]::Round($diff[[int]($diff.Count*.95)],2);Over25ms=@($diff|Where-Object {$_ -gt 25}).Count;Log=$dir}
