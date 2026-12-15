param([string]$Target)
$ErrorActionPreference='Stop'
$dir=Join-Path $Target ('flow-test-'+[guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($dir)
Copy-Item "$PSScriptRoot/flow.ps1","$PSScriptRoot/Folder.cs" -Destination $dir
$text=[IO.File]::ReadAllText("$PSScriptRoot/Flow.cs").Replace('    protected override void OnRender(DrawingContext dc) {','
    public readonly System.Collections.Generic.List<double> Times=new System.Collections.Generic.List<double>();
    protected override void OnRender(DrawingContext dc) {
        Times.Add(clock.Elapsed.TotalMilliseconds);')
[IO.File]::WriteAllText("$dir/Flow.cs",$text)
$source=[IO.File]::ReadAllText("$PSScriptRoot/Install.ps1").Replace('[Windows.SystemParameters]::ClientAreaAnimation','$true')
$driver=@'
$window.ShowInTaskbar=$false
$window.ShowActivated=$false
$PathBox.Text='%LocalAppData%\Programs\PvPlayer'
$script:keyboardPage=$true
Show-PvPage 1
if($RailTwo.RenderTransform.HasAnimatedProperties -or $RailTwo.RenderTransform.ScaleX -ne 1){throw 'Keyboard navigation must settle immediately'}
Show-PvPage 0
$seq=@(0,1,0,1,3,4)
$times=@(0,1740,1860,2020,3580,5490)
$script:k=0
$sw=[Diagnostics.Stopwatch]::new()
$run=[Windows.Threading.DispatcherTimer]::new()
$run.Interval=[TimeSpan]::FromMilliseconds(26)
$run.Add_Tick({
    if($script:k -lt 5 -and $sw.ElapsedMilliseconds -ge $times[$script:k+1]){
        $script:k++
        Show-PvPage $seq[$script:k]
    }
    if($sw.ElapsedMilliseconds -gt 7650){
        $run.Stop()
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
if($frames.Count -lt 2){throw 'No motion observed'}
$diff=@(for($i=1;$i -lt $frames.Count;$i++){$frames[$i]-$frames[$i-1]})|Sort-Object
[pscustomobject]@{Redraws=$frames.Count;Fps=[math]::Round(($frames.Count-1)*1000/($frames[-1]-$frames[0]),2);MedianMs=[math]::Round($diff[[int]($diff.Count*.5)],2);P95ms=[math]::Round($diff[[int]($diff.Count*.95)],2);Over25ms=@($diff|Where-Object {$_ -gt 25}).Count;Log=$dir}
