<h1><img src="assets/PvPlayer.svg" alt="" width="36" align="absmiddle"> PvPlayer</h1>

**给游戏 PV、动画和特效制作团队的 Windows 播放器。** 从第一版预览到交片，逐帧看动作、对比改动、标出问题。

[**下载安装版**](https://github.com/Mengj1ng/PvPlayer/releases/download/v1.4.2/PvPlayer-v1.4.2-win-x64-Setup.exe)　·　[便携版](https://github.com/Mengj1ng/PvPlayer/releases/download/v1.4.2/PvPlayer-v1.4.2-win-x64.zip)　·　[MSI 与校验值](https://github.com/Mengj1ng/PvPlayer/releases/latest)　·　Windows x64

<p align="center"><img src="docs/pv-player.png" width="65.4%" alt="《原神》茜特菈莉角色预告第 4986 帧，底部可见音频波形和镜头色带"> <img src="docs/pv-scopes.png" width="32.7%" alt="同一帧的 RGB 波形、CIE 色度图、直方图与矢量图"></p>

## 审一条片子，能省哪些事？

- **不用先转视频。** 直接播放 PNG、EXR 序列，切换帧率和图层。透明 MOV 还能换底色查黑边。
- **找到动作落点。** 对着波形和镜头色带拖动，松手回到原片，逐帧检查切镜和节拍。
- **看清两版改了哪里。** A/B 同步播放，拖动分界线或查看差值，局部变化一眼就能找到。
- **把意见留在画面上。** 用箭头、框选和文字标出问题，导出带截图和时间码的审片报告。
- **一次检查整批素材。** 扫描播放列表里的黑帧和闪变，点结果就能跳回原片复核。
- **看颜色，也听声音。** 波形、矢量图、假色、响度和频谱可单独开窗，不挤占画面。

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
