<h1><img src="assets/PvPlayer.svg" alt="" width="36" align="absmiddle"> PvPlayer</h1>

**简体中文**　|　[English](README.en.md)

**为视频设计师打造的 Windows 播放器。** 快速打开渲染结果，逐帧对鼓点，同屏看两版特效。哪里需要改，直接在画面上画出来。

[**下载安装版**](https://github.com/Mengj1ng/PvPlayer/releases/download/v2.1.9/PvPlayer-v2.1.9-win-x64-Setup.exe)　·　[便携版](https://github.com/Mengj1ng/PvPlayer/releases/download/v2.1.9/PvPlayer-v2.1.9-win-x64.zip)　·　[MSI 与校验值](https://github.com/Mengj1ng/PvPlayer/releases/latest)　·　Windows x64

<p align="center"><img src="docs/pv-player.png" width="65.4%" alt="《原神》茜特菈莉角色预告第 4986 帧，底部可见音频波形和镜头色带"> <img src="docs/pv-scopes.png" width="32.7%" alt="同一帧的 RGB 波形、CIE 色度图、直方图与矢量图"></p>

## 快速预览

**对鼓点、找切帧，拖过的地方再拖一次。** 用 16 秒的 1080p60 H.264 短片实测，播放后回拖 24 个已缓存位置，MP4 和 MOV 都命中 24 次。预览响应中位数分别为 0.92 和 0.91 毫秒。

![PvPlayer 2.0.0 在 60 Hz 窗口拖动测试中，首轮和重复拖动的跟帧比例](docs/drag-2.0.0.svg)

<sub>应用内窗口事件测试。第一轮仍受解码速度影响，缓存命中时间不含显示器延迟和松手后原片精确定位。[测试数据和限制](docs/decision-log-2.0.0.md)</sub>

<details>
<summary>历史对比 · PvPlayer 1.4.3 与 PotPlayer 的首帧和跟帧测试</summary>


**导出后，多久能看到画面？** 同一台电脑上，预热后重新打开，PvPlayer 播放 1080p MP4 和 4K ProRes MOV 的首帧用时分别为 **0.36 秒**和 **0.40 秒**，PotPlayer 分别为 **2.63 秒**和 **2.73 秒**。

![从启动新进程到桌面出现视频画面，区分本轮首次和预热后 8 次的中位数](docs/first-frame-1.4.3.svg)

**来回拖时间轴，画面跟得上鼠标吗？** 找动作起点或特效落点时，PvPlayer 的 MP4 画面有 **98.6%–99.6%** 的采样点与鼠标相差不超过 1 帧。4K MOV 也会跟着刷新，偏差中位数为 **2 帧**。本机 PotPlayer 播放这段 MOV 时，松开鼠标才更新画面。

![连续拖动 6 秒，按画面与指针相差不超过 1 帧的采样占比对比两款播放器](docs/drag-1.4.3.svg)

<sub>PvPlayer 1.4.3 与 PotPlayer 26.07.01 · Ryzen 9 9950X + RTX 3080 Ti · 每次启动新进程。未预热指本轮首次，未清系统缓存。拖动每组 2 轮，共 720 个采样点。结果受素材、播放器设置和电脑配置影响。</sub>

[测试方法与逐次数据](docs/benchmark-1.4.3.md) · [4K、8K 和透明 MOV 连续播放测试](docs/acceptance-1.4.2.md)

</details>

## 动效与合成

- **渲染序列直接播**　打开一张连续编号的 PNG 或 EXR 就能播放整组，默认 60 fps。点画面上方的帧率即可调整。EXR 支持切换图层、检查深度和按色彩标记预览。单图用 ↑ ↓ 翻看同目录图片。
- **换底色查透明边缘**　给透明 MOV、PNG 或 EXR 切换黑底、白底和棋盘格，放大看发丝和粒子有没有黑边。
- **一段动作反复看**　设好起止帧循环播放，仔细看角色起手、镜头缓动和特效收尾是否自然。
- **同屏比较两版特效**　同步播放新旧版本，拖动分界线看前后效果，切到差值模式找细微的位移。

## 把修改意见说清楚

- **找准要改的几帧**　放大时间标尺，按住 Alt 拖出一段动作。点批注正文跳回画面，点起止时间码循环看这一段。
- **直接发给同事**　圈出位置、画箭头、写说明。导出带标注的视频，或发一份能放大截图的图文报告，对方用浏览器就能看。

![放大到 8 倍的时间线。右侧列出三段批注，画面下方同时显示波形、镜头色带和区间](docs/pv-feedback.png)

## 剪辑与交付

- **核对音乐卡点**　对着音频波形和镜头色带逐帧看，角色出招、特效炸开、画面切换有没有踩准鼓点。
- **检查曝光和偏色**　把假色、RGB 分量和矢量图放到副屏，检查高光是否过曝、相邻镜头的色调是否一致。
- **按交付单检查规格**　批量核对尺寸、帧率、编码、码率、色彩标签、响度和真峰值，导出[可筛选的离线报告](docs/delivery.md)。
- **批量排查导出问题**　一次扫描多条成片，点击结果就能跳到疑似黑帧或闪变处。需要返修的画面可带标注和时间码导出。

<p align="center"><img src="docs/pv-frame.png" width="65.4%" alt="《原神》茜特菈莉角色预告第 2826 帧"> <img src="docs/pv-exposure.png" width="32.7%" alt="同一帧的七档假色图和各档占比"></p>
<p align="center"><sub>《原神》角色预告「茜特菈莉：星之眼的注视」 · 原画面与假色监看。视频版权归原权利人所有，仓库不含原片。</sub></p>

[使用手册](docs/guide.md) · [开发与构建](docs/DEV.md) · [AGPL-3.0-or-later](notices/Argus-AGPL-3.0.txt) · [第三方声明](THIRD_PARTY.md)

<details>
<summary><strong>v2.1.9 更新详情</strong></summary>

- 机械盘上的高码率透明 MOV 可以边读边看。读盘跟不上时自动慢放，缓冲够了恢复原速，画质和透明通道都保留。

- 自动识别机械盘。播放时多读几秒，拖动时优先读当前画面，减少后台抢读。
- 114 项快捷键分成 10 类。在快捷键页按 Ctrl+F，输入「倒退」「波形」或组合键就能找到对应操作。
- 方向键和小键盘 4 / 6 默认每次跳 1 秒。记住上次的窗口大小，改善宽画幅居中和部分 PIZ 深度图的黑条问题。

[操作指南](docs/guide.md) · [历次更新](CHANGELOG.md)

</details>
