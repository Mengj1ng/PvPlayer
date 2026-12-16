# 用桌面上的播放器测跟手程度

## 如何复跑

准备 Windows x64 交互桌面，PowerShell 7、LLVM-MinGW 的 clang++.exe 和解压的便携版。保持屏幕解锁，测试窗口完全可见，关闭会盖住视频的悬浮窗。脚本使用单独的设置文件，运行期间会移动鼠标并按下左键。不要同时使用这台电脑，按 Esc 可中断。脚本仅将目标视频范围内的采样缩成小型亮度特征，CSV 只写时间、差值、编号和计数。

```powershell
$player = 'D:\PvPlayer-x64\PvPlayer.exe'
$env:PV_CLANG = 'D:\llvm-mingw\bin\clang++.exe'
$video = 'D:\samples\input.mp4'
foreach ($duty in 0,48) {
    foreach ($warm in 950,14500) {
        ./scripts/visible-drag.ps1 -Player $player -File $video -Duty $duty -Warmup $warm -Duration 5500
    }
}
```

只用 16:9 方形像素、无旋转、恒帧率、121 到 99,999 帧的 SDR 动态素材估算延迟。黑场、静帧和重复帧会降低可判别率。CFR 以外不应按片长反推帧号。测试 MP4、MOV、MKV、TS 封装差异时，保留原 MP4，另外三份用相同的 H.264 视频轨重封装。音轨会影响时长与对齐，分别报告。下面命令对源文件只读。

```powershell
foreach ($ext in 'mov','mkv','ts') {
    ffmpeg -nostdin -v error -n -i $video -map 0:v:0 -c copy -an "test.$ext"
}
```

普通播放另用 1920 × 1080、60 fps、有连续帧号的测试片。生成样片需要带 libx264 的开发版 FFmpeg。生产播放器的 FFmpeg 只负责读取。

```powershell
./scripts/visible-reference.ps1 -OutputDir ./target/reference-60
foreach ($duty in 0,48) {
    foreach ($ext in 'mp4','mov','mkv','ts') {
        ./scripts/visible-drag.ps1 -Player $player -File "./target/reference-60/coded.$ext" -Markers -Warmup 2000 -Duty $duty
    }
}
```

## 指标如何算

- **操作** 用 SetCursorPos 和 SendInput 实际按下时间线，在 5.5 秒内从 14% 拖至 53% 再返回 19%。只在播放器 PID 的窗口内开始操作，松手后再观察 650 毫秒。记录冷启动与预热两种等待时间。冷启动表示新进程，系统磁盘缓存未清空。
- **读数** DXGI Desktop Duplication 的 LastPresentTime 与鼠标输入都换算为同一高精度计时器的毫秒。抽取画面内 72 行，降采样到 32 × 18，再用中间 14 行比较。不会把鼠标、进度条重画、FFmpeg 解码次数或预览请求数计作显示帧。
- **可见更新率** 与上次有变化的图像相比，平均亮度绝对差至少 0.65 个 8 bit 码值时算一次，除以实际拖动秒数。拖动跨越原片多秒，结果可以高于原片帧率。间隔包含首尾等待。merge 是采集过程中桌面合并更新的数量，可能导致低估。
- **延迟估计** 把可见变化与之前 850 毫秒内实际指针目标的原片缩图匹配。最佳平均绝对误差低于 12，且与最终最佳帧相距超过两帧的次佳候选差距大于 0.35 才纳入。时间从发送移动到该次桌面合成。重复内容或长时间错帧可能被排除，所以同时给出匹配数和整个窗口的最长停顿。P95 用排序后从零开始的 floor((n−1) × 0.95)。release_near_ms 仅指首次近似相似，不证明已显示精确原片。
- **普通播放** 读出画面中部 16 条黑白标记，最低两位必须是 01，其余位为帧号。首尾号差和不同帧数用于算跳号，重复桌面刷新不计帧。跳号也可能由桌面采集遗漏导致，结合 merge 查看。
- **负载** D3D11 着色器按有上限的占空比运行，随测试退出。Duty 为 0 时关闭额外负载。用 Windows GPU Engine 按适配器与物理引擎汇总，约 700 毫秒采一次最忙的 3D 或 Compute 引擎。记录实际中位数。负值表示无读数。占空比和实际利用率是两个数。
- **限制** 结果止于桌面合成。未测面板扫描和像素响应，不能代替高速摄像或光电传感器。人工负载不重现特定游戏的显存占用和调度。本次未对所有机器、HDR 模式和显卡作承诺。
