# 图像序列可以直接改帧率了

打开 PNG 或 EXR 序列，在画面上方点当前帧率。14 档可选，支持 12–120 fps 和 23.976、29.97、59.94 等常用帧率。改完后仍看同一张图，序列时长自动更新。切换会重建缓存。

MP4 快速拖动结束时，播放器会等目标帧就绪和桌面刷新，再撤下压缩预览。修复松手落点与最后一次移动略有偏差时容易闪回旧画面的问题。

- 4 组 PNG / EXR 样片共 16 次换帧率，原帧定位均通过。
- 5.89 GB、4K 59.94 fps ProRes 422 HQ 实片播放约 28.5 秒，显示和解码丢帧均为 0。
- [与 PotPlayer 的同机首帧对照、测试条件与限制](https://github.com/Mengj1ng/PvPlayer/blob/v0.8.5/docs/validation-0.8.5.md) · [图像序列指南](https://github.com/Mengj1ng/PvPlayer/blob/v0.8.5/docs/sequences.md)

Windows x64 可选 Setup.exe 安装包或 ZIP 便携版。两者未签名，请用 SHA256.txt 核对。MP4 快速拖动和音频分析需另备 FFmpeg，普通播放和图像序列可直接使用。
