<h1><img src="assets/PvPlayer.svg" alt="" width="36" align="absmiddle"> PvPlayer</h1>

**为视频设计师打造的 Windows 播放器。** 快速打开刚导出的成片，逐帧对鼓点，同屏看两版特效。

[**下载安装版**](https://github.com/Mengj1ng/PvPlayer/releases/download/v1.4.2/PvPlayer-v1.4.2-win-x64-Setup.exe)　·　[便携版](https://github.com/Mengj1ng/PvPlayer/releases/download/v1.4.2/PvPlayer-v1.4.2-win-x64.zip)　·　[MSI 与校验值](https://github.com/Mengj1ng/PvPlayer/releases/latest)　·　Windows x64

<p align="center"><img src="docs/pv-player.png" width="65.4%" alt="《原神》茜特菈莉角色预告第 4986 帧，底部可见音频波形和镜头色带"> <img src="docs/pv-scopes.png" width="32.7%" alt="同一帧的 RGB 波形、CIE 色度图、直方图与矢量图"></p>

## 快速预览

- **打开快**　从启动到看见第一帧，1080p MP4 **0.40 秒**，4K ProRes MOV **0.46 秒**。
- **播放稳**　4K60、8K24 和 4K 透明 MOV 按原尺寸各播放 30 秒，解码和视频输出均为 **0 丢帧**。
- **找帧快**　拖动时间线时用预览帧找切点，松手自动回到原片，看清动作和特效细节。

<sub>本机实测 · Ryzen 9 9950X + RTX 3080 Ti · 每段预热后独立启动 8 次，取首帧耗时中位数。丢帧数据来自播放器计数器。</sub> [测试方法与原始数据](docs/acceptance-1.4.2.md#打开视频到看见首帧)

## 动效与合成

- **渲染序列直接播**　拖入一张 PNG 或 EXR，就能按项目帧率播放整段动画。多通道 EXR 还可以定帧切换图层。
- **换底色查透明边缘**　给透明 MOV、PNG 或 EXR 切换黑底、白底和棋盘格，放大看发丝和粒子有没有黑边。
- **一段动作反复看**　设好起止帧循环播放，仔细看角色起手、镜头缓动和特效收尾是否自然。
- **同屏比较两版特效**　同步播放新旧版本，拖动分界线看前后效果，切到差值模式找细微的位移。

## 剪辑与交付

- **核对音乐卡点**　对着音频波形和镜头色带逐帧看，角色出招、特效炸开、画面切换有没有踩准鼓点。
- **检查曝光和偏色**　把假色、RGB 分量和矢量图放到副屏，检查高光是否过曝、相邻镜头的色调是否一致。
- **批量排查导出问题**　一次扫描多条成片，点击结果就能跳到疑似黑帧或闪变处。需要返修的画面可带标注和时间码导出。

<p align="center"><img src="docs/pv-frame.png" width="65.4%" alt="《原神》茜特菈莉角色预告第 2826 帧"> <img src="docs/pv-exposure.png" width="32.7%" alt="同一帧的七档假色图和各档占比"></p>
<p align="center"><sub>《原神》角色预告「茜特菈莉：星之眼的注视」 · 原画面与假色监看。视频版权归原权利人所有，仓库不含原片。</sub></p>

[使用手册](docs/guide.md) · [开发与构建](docs/DEV.md) · [AGPL-3.0-or-later](notices/Argus-AGPL-3.0.txt) · [第三方声明](THIRD_PARTY.md)

<details>
<summary><strong>v1.4.2 更新详情</strong></summary>

- 安装向导识别已安装版本和目录，支持原地更新。便携版仍可单独使用。
- 切图时复用视频输出，减少缓存图片的误合并。短 4K、8K 片段暂停时会预先准备拖动预览。
- 播放列表可直接搜索，长文件名悬停滚动。双击批注保留原文，右键退出绘制。
- 全屏控制栏移到边缘才出现。监看区分素材位深和输出变换，重复选择同一标签会保留缩放。
- 更新下载可查看速度与进度，网络中断后可重试。安装包未签名，请核对发布页的 SHA-256。

[完整更新说明](docs/release-1.4.2.md) · [实机验证](docs/acceptance-1.4.2.md) · [历次更新](CHANGELOG.md)

</details>
