# 4K 透明 MOV 样片复现

用 PowerShell 7。把 `$dir` 指向内含 FFmpeg 与 FFprobe 的便携目录，把 `$lab` 指向新的空目录，预留 12 GB 以上。下方命令不覆盖同名文件。采用固定种子噪声、动态分形、变色和移动遮罩，生成 40 帧画面再循环封装，PCM 音轨为静音。样片用来制造持续读盘和解码负载，不能代表不同摄影机、合成内容、编码器或整首 MV。

```powershell
$ErrorActionPreference = 'Stop'
$filter="mandelbrot=size=1920x1080:rate=30:end_pts=60:end_scale=0.005,scale=3840:2160:flags=bicubic,format=yuv444p,hue=h='t*90+120*gte(t,0.65)',noise=alls=3:allf=t+u:all_seed=128[art];nullsrc=size=960x540:rate=30,format=gray,geq=lum='clip(14*(130+40*cos(N*0.36)-abs(Y-265-95*sin(X*0.02+N*0.15)))+clip(24*(70-hypot(X-480-150*sin(N*0.16),Y-270-150*cos(N*0.16))),0,255),0,255)',scale=3840:2160:flags=bicubic[mask];[art][mask]alphamerge,format=yuva444p10le"
foreach($name in @('ap4h','ap4x','cfhd')){
  $options=switch($name){'ap4h'{@('-c:v','prores_ks','-profile:v','4','-alpha_bits','16')};'ap4x'{@('-c:v','prores_ks','-profile:v','5','-alpha_bits','16')};'cfhd'{@('-c:v','cfhd','-quality','high','-pix_fmt','gbrap12le')}}
  & "$dir/ffmpeg.exe" -hide_banner -v error -nostdin -n -f lavfi -i $filter -frames:v 40 -threads 8 @options -color_trc bt709 -colorspace bt709 -color_primaries bt709 "$lab/mv-$name.mov"
  if($LASTEXITCODE){throw $name}
  & "$dir/ffprobe.exe" -v error -show_entries stream=codec_tag_string,width,height,pix_fmt,bit_rate,duration -of compact "$lab/mv-$name.mov"
}
foreach($pair in @(@("mv-ap4h",6),@("mv-cfhd",9),@("mv-ap4x",3))){
    $name=$pair[0];$loops=$pair[1]-1
    & "$dir/ffmpeg.exe" -nostdin -v error -n -stream_loop $loops -i "$lab/$name.mov" -f lavfi -i 'anullsrc=r=48000:cl=stereo' -shortest -c:v copy -c:a pcm_s16le -movflags +faststart "$lab/bench-$name.mov"
    if($LASTEXITCODE){throw $name}
    & "$dir/ffprobe.exe" -v error -show_entries stream=codec_tag_string,width,height,pix_fmt,bit_rate,duration -of compact "$lab/bench-$name.mov"
}
```

如需加测 60 fps，额外预留 4 GB。将 4444 XQ 帧序列按两倍速度重封装为 240 帧，画面不插帧。

```powershell
& "$dir/ffmpeg.exe" -nostdin -v error -n -stream_loop 1 -i "$lab/bench-mv-ap4x.mov" -f lavfi -i 'anullsrc=r=48000:cl=stereo:d=4' -map 0:v -map 1:a -c:v copy -bsf:v "setts=pts=PTS/2:dts=DTS/2:duration=DURATION/2" -c:a pcm_s16le -movflags +faststart "$lab/bench-mv-xq4k60.mov"
```

选用 `bench-mv-*.mov`。测试机械盘时先用 `robocopy /J` 将文件写入新的空目录，直接将副本路径交给测试进程，避免先用其他程序打开副本。不同构建的 FFmpeg 可能产生不同码率，按实测文件大小和时长计算 MB/s。测试命令与计时口径见 [开发手册](DEV.md)。

[Apple ProRes 格式说明](https://support.apple.com/en-us/102207) · [mpv 视频解码队列参数](https://mpv.io/manual/stable/#options-vd-queue-enable)
