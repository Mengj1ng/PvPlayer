# PvPlayer v0.8.5 · 序列换帧率，拖动后少闪屏

- **换帧率也能停在原图**　PNG、EXR 序列有 14 档帧率可选，从 12 到 120 fps。切换后仍能接着看刚才那一帧。
- **拖动松手时画面更稳**　MP4 会等原片的目标帧准备好再撤掉预览，减少闪回旧画面的情况。
- **大文件播放有实测**　一段 5.89 GB 的 4K 59.94 fps ProRes 原片在测试机上完整播放约 28.5 秒，显示和解码均为 0 掉帧。

**Windows x64**　[下载安装包](https://github.com/Mengj1ng/PvPlayer/releases/download/v0.8.5/PvPlayer-v0.8.5-win-x64-Setup.exe)　·　[下载便携版](https://github.com/Mengj1ng/PvPlayer/releases/download/v0.8.5/PvPlayer-v0.8.5-win-x64.zip)　·　[校验文件](https://github.com/Mengj1ng/PvPlayer/releases/download/v0.8.5/PvPlayer-v0.8.5-win-x64-SHA256.txt)

本版的 MP4 快速拖动和音频分析需要另装 FFmpeg。普通播放和图像序列可直接使用。升级前请先从托盘退出播放器。安装包和便携版均未签名，下载后可核对 SHA-256。

<details>
<summary><strong>查看操作方法、实测数据和已知限制</strong></summary>

打开 PNG 或 EXR 序列，在画面上方点当前帧率。14 档可选，支持 12–120 fps 和 23.976、29.97、59.94 等常用帧率。改完后仍看同一张图，序列时长自动更新。切换会重建缓存。

MP4 快速拖动结束时，播放器会等目标帧就绪和桌面刷新，再撤下压缩预览。修复松手落点与最后一次移动略有偏差时容易闪回旧画面的问题。

- 4 组 PNG / EXR 样片共 16 次换帧率，原帧定位均通过。
- 5.89 GB、4K 59.94 fps ProRes 422 HQ 实片播放约 28.5 秒，显示和解码丢帧均为 0。
- [与 PotPlayer 的同机首帧对照、测试条件与限制](https://github.com/Mengj1ng/PvPlayer/blob/v0.8.5/docs/validation-0.8.5.md) · [图像序列指南](https://github.com/Mengj1ng/PvPlayer/blob/v0.8.5/docs/sequences.md)

</details>
