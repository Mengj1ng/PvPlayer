<p align="center"><img alt="PvPlayer 标志" src="assets/PvPlayer.svg" width="76"></p>
<h1 align="center">PvPlayer</h1>
<p align="center"><strong>给游戏 PV、动画和视效团队的 Windows 审片播放器</strong></p>
<p align="center">0.9.1　·　Windows x64　·　Rust + libmpv　·　Mengjing_moe</p>

<p align="center">
  <a href="https://github.com/Mengj1ng/PvPlayer/releases/download/v0.9.1/PvPlayer-v0.9.1-win-x64-Setup.exe">下载安装包</a>　·　
  <a href="https://github.com/Mengj1ng/PvPlayer/releases/download/v0.9.1/PvPlayer-v0.9.1-win-x64.zip">便携版 ZIP</a>　·　
  <a href="https://github.com/Mengj1ng/PvPlayer/releases/download/v0.9.1/PvPlayer-v0.9.1-win-x64-SHA256.txt">SHA-256</a>　·　
  <a href="CHANGELOG.md">更新记录</a>
</p>

**刚渲染完一组特效，想知道节奏对不对、透明边缘干不干净、这次改动影响了哪几帧？** PvPlayer 能直接播放编号的 PNG、EXR 和带透明通道的 MOV。你可以在原片上检查边缘，把两个版本叠起来看差异，再把问题帧和时间码一起发给制作同事。整个检查过程都能在本地完成。

**0.9.1 · 色彩监看**　暗部的细线、RGB 三个峰和灰色是否偏色，现在可以分开看。直方图连续填色，悬停仍显示原始像素计数。SDR 图表按输出码值定位。安装时可以在 Windows 文件夹窗口里直接粘贴路径。

**双片审片**　把新版本拖到画面左侧可直接替换，拖到右侧就能与原片并排看。文件名结尾的版本号会保留在列表里。按 F8 可查黑帧、闪帧、定格和音画间隔。安装包和便携版都带好音频分析工具。

<p align="center"><img src="docs/setup-0.9.1.png" width="64%" alt="安装向导与内置播放、音频分析和色彩监看组件"><img src="docs/scopes-0.9.1.png" width="32.9%" alt="独立色彩监看窗口"></p>

[监看定位实测](docs/release-0.9.1.md) · [双屏与安装](docs/release-0.9.0.md) · [格式支持范围](docs/formats-0.9.0.md) · [安装与卸载](docs/publishing.md)

<p align="center"><img src="docs/player-0.8.5.png" width="64.7%" alt="PvPlayer 播放合成色彩样片"> <img src="docs/monitor-0.8.5.png" width="32.9%" alt="同步显示的波形、色度图、直方图和矢量图"></p>

*同一时刻的主画面和独立监看窗口。示波器跟随播放，打开后主画面保持原尺寸。*

## 和 PotPlayer 比，打开一段片子要多久？

![同机启动到首帧的中位耗时对照](docs/first-frame-0.8.5.svg)

| 本地视频 | PvPlayer 0.8.5 | PotPlayer 64 位 26.07.01 | 本机少等 |
| --- | ---: | ---: | ---: |
| 1080p60 H.264 MP4 | **0.390 秒** | 2.720 秒 | 2.33 秒 |
| 4K30 ProRes 422 HQ MOV | **0.436 秒** | 2.837 秒 | 2.40 秒 |

在同一台 Windows 电脑上，从**启动新进程**计时到**视频色块在屏幕上出现**。每种素材各预热一次，再交替启动 8 轮，取中位数。两款软件各 16 次正式测试都检测到首帧。这台电脑上，PotPlayer 约 1.65 秒后才出现可见窗口，启动过程占了差距的很大一部分。结果只代表本机配置，不能据此比较纯解码速度或已经打开的播放器切换文件的速度。[原始数据](docs/open-0.8.5.csv) · [方法与限制](docs/validation-0.8.5.md)

**更能体现审片差异的是直接看渲染序列。** 同样只传入第 1 张图，PvPlayer 在 PNG 16 位、EXR HALF 各两轮中都自动播到了第 13 张的换色位置，约用 0.49 秒，符合 24 fps 的节奏。本机 PotPlayer 4 轮都出现了窗口，但在 4 秒内均未检测到首图色块或后续换色。这个对照只覆盖直接打开首图的操作，未尝试其他导入方式或插件。

## 审片时能解决什么问题

| 制作现场的问题 | 在 PvPlayer 里怎么看 |
| --- | --- |
| **这段特效节奏对吗？** | 一张编号图就能打开整段。14 档帧率覆盖 12–120 fps，支持 23.976、29.97、59.94 等分数帧率。改帧率时保留当前帧。240 张图按 24 fps 播放是 10 秒，按 60 fps 播放是 4 秒。 |
| **透明边缘为什么发黑？** | 在黑、白、绿和棋盘背景间切换，单看 Alpha 或忽略透明度看 RGB。可以分别检查直通和预乘，分层 EXR 可以挑出单独的渲染层。 |
| **这次只改了字幕吗？** | 两版用源时码或片内时间对齐，左右并排、划像、瞬切，或看 RGB 绝对差值。相同区域在差值图里是黑色，变化的像素会亮起来。 |
| **调色后暗部还有细节吗？** | 用波形看亮度分布，用矢量图看饱和度和色相，再用 CIE 色度图和直方图检查颜色分布。独立窗口可放到副屏。 |
| **哪个音效突然变响？** | 时间线波形帮你找到位置，响度窗口显示瞬时、短时、综合响度和真峰值。频谱与左右声道相关度可辅助排查低频堆积或相位问题。 |
| **如何让同事找到同一帧？** | 帧批注可导出 CSV，带文件名、源时码、片内时码、帧号、帧率和说明。素材没有源时码时会明确标为片内帧。 |

<p align="center"><img src="docs/review-0.8.5.png" width="77.7%" alt="透明 MOV 与媒体信息，含格式、码率和掉帧计数"> <img src="docs/audio-0.8.5.png" width="20.5%" alt="响度、真峰值、频谱及立体声相关度"></p>

## 这些数据说明了什么

- **高码率原片**　5.89 GB、平均 1.65 Gbit/s 的 4K 59.94 fps ProRes 422 HQ 实片，从头播放约 28.5 秒，解码和显示丢帧均为 **0**。另测 8K 24 fps MP4、4K 透明 MOV，各连续播放约 6 秒，同样未报告丢帧。
- **拖动闪屏**　同一段 MP4 交替跳转，旧版 11 次有效拖动中有 10 次采到旧画面，新版 **24 次均未采到闪回**。[逐次记录](docs/handoff-0.8.5.csv)
- **帧率切换**　PNG 8/16 位、EXR HALF/FLOAT 各切换 4 次，**16/16** 次回到同一张源图。24 张图在 29.97 fps 下实测长 **0.8008 秒**，60 fps 下 **0.4 秒**。
- **色彩与监看**　两组 10 位 BT.709 测试图共 128 个采样点，视频范围和全范围平均 ΔE₀₀ 分别为 **0.00725、0.01214**。这是播放器数字输出与参考值的差异，显示器本身仍需校准。4K 实片播放时，示波器在 8 秒内更新 **153 次**，约 **19 次/秒**。

以上是 PvPlayer 的独立验证。大文件表现因磁盘、编码和硬件而异。复杂多通道 EXR 第一遍解码可能赶不上实时播放，[一组 103 通道素材](docs/validation-0.8.2.md)在旧版测试中首遍用了 64 秒，缓存后的第二遍为 9.16 秒。当前不支持 Deep EXR。要与 AE 对照，还需要统一帧率、色彩空间、Alpha 解释和显示变换。

[完整测试方法与限制](docs/validation-0.8.5.md) · [图像序列与 AE](docs/sequences.md) · [双片对比与批注](docs/studio.md) · [色彩监看](docs/scopes.md) · [安装与文件关联](docs/publishing.md)

两个版本都包含 FFmpeg、ffprobe、libmpv、监看模块和着色器。安装包和便携包均未签名，下载后可校验 SHA-256。

<details>
<summary><strong>查看操作方法、快捷键和兼容性说明</strong></summary>

## 快速上手

**图像序列**　打开任意一张编号 PNG 或 EXR，在画面上方点击当前 fps 数值调整帧率。默认 24 fps。切换时重新索引，选择会保存为下次打开序列的默认值。多通道 EXR 可在同一栏切换图层。

**MP4 快速拖动**　默认开启。符合条件的短片会在后台逐帧生成预览，均衡模式短片最高 960 × 540，高清模式最高 1280 × 720。拖到想看的镜头后，松手或停住约 90 毫秒会请求原片。标有「代理预览」的画面只用于定位，画质检查请等原片恢复。Shift 拖动可绕过自动预览。[双屏实测与限制](docs/release-0.9.0.md)

**F5 → 基本** 可在简体中文、English、日本語、한국어 间切换。按 **Ctrl+B** 切换无边框窗口，按 **Esc** 返回。无边框窗口上沿可拖动。全屏和无边框默认静止 3 秒收起控制栏。

- **F5 → 基本** 选择日常播放、专业审片、色彩监看或音频检查工作区。设置按分类连续滚动。多窗口、复用窗口和追加队列也在这里设置。
- **F5 → 声音** 选择输出设备、独占、声道、PCM 或数字直通。主轨可调混音、延迟、十段均衡与动态处理。
- **F8** 可直接开关波形和响度。自动切镜和逐帧代理位于「分析与代理」。代理只服务于拖动，松开后回到源画面。F8 的双片对比新增 RGB 绝对差值。
- **F5 → 文件关联** 选择格式并在 Windows 中确认默认应用。64 种媒体扩展名共用播放器图标，右下角的格式名随扩展名变化。不同尺寸的文件缩略图与 Windows 图标缓存会影响实际显示。
- F5 → 时间线可设置缩略图开关、大小、延时和拖动清晰度。F5 → 基本可选择关闭窗口后退出或保留后台。默认在托盘保留 5 分钟，右键可立即退出。

[安装与发布流程](docs/publishing.md) · [旧版性能记录](docs/validation-0.6.md)

## 第一次播放

双击便携目录的 **PvPlayer.exe**。请保留同目录下的 libmpv-2.dll、PvScopes.dll、shaders 和 charts。点“打开文件”或拖入文件、文件夹。多选时按文件名自然排序，文件夹只读取首层。右键或点左上角 PvPlayer 打开功能菜单。使用 F5 打开选项，F6 打开播放列表，F7 进入画面调节。使用右键菜单的「关于 PvPlayer」查看作者主页，许可见 notices 文件夹。

![主窗口](docs/ui.png)

[深色窗口](docs/ui-dark.png) · [外观设置](docs/appearance.png) · [右键菜单布局](docs/menus.png) · [视频选项](docs/preferences.png) · [时间线预览](docs/timeline.png)

## 操作与设置

试播随附的 **alpha-4444.mov**，按空格暂停。画面从左到右依次为全透明、半透明和不透明测试区。按 **Shift + G** 或在 F5 → 视频 → 透明背景中选择，切换棋盘格、黑、白、绿四种背景。右侧应基本保持不变。按 **Tab** 查看像素格式、帧率、解码方式及 Alpha 分量。

MOV 是容器。仅含不透明画面的文件切换底色后不会产生透明效果。含 Alpha 分量也可能每个像素都完全不透明。此功能在播放器内合成预览，不修改源文件，不会让窗口透出桌面。

|操作|快捷键|
|---|---|
|打开媒体、添加外挂字幕|F3 或 Ctrl + O|
|打开文件夹、关闭播放、重开当前文件|F2、F4、Ctrl + Y|
|审片菜单、实时监看、独立监看窗口|F8、F9、Shift + F9|
|选项、播放列表、画面调节|F5、F6、F7|
|播放信息和码率|Tab、Ctrl + F1|
|暂停或继续、按默认步长跳转|空格、← / →|
|跳转 30 秒、1 分钟、5 分钟|Ctrl、Shift、Ctrl + Alt 配合 ← / →|
|回到开头、到中间、距片尾 30 秒|Backspace、Ctrl + Backspace、Shift + Backspace|
|音量、静音|↑ / ↓、滚轮、M|
|上一帧、下一帧|D、F|
|上一项、下一项|Page Up、Page Down|
|减速、恢复或切换原速、加速|X、Z、C|
|时间码跳转、章节与标记|G、H|
|字幕、音轨、视频轨菜单|L、A、V|
|切换字幕、音轨、视频轨|Alt + L、Alt + A、Alt + V|
|字幕同步、恢复同步|逗号或句号、斜线|
|设起点、设止点、区段菜单、循环|[、]、B、反斜线|
|截图菜单、源画面、显示画面|K、Ctrl + E、Ctrl + Alt + E|
|恢复图像属性、亮度、对比度、饱和度、色相|Q、W/E、R/T、Y/U、I/O|
|窗口 50%、100%、150%、200%|1、2、3、4|
|全屏、退出面板或全屏、置顶|Enter 或双击、Esc、Ctrl + T|
|背景、色彩菜单、循环播放|Shift + G、Shift + H、Shift + R|
|载入 B、瞬切 A/B|Shift + B、Shift + V|
|取样、切换 LUT|暂停后按住 Ctrl + Shift + X、Shift + U|
|帧批注、镜头色带|N、Shift + K|
|进度、源时码、片内帧切换|Shift + T 或单击左侧计数器|
|按时间码定位|G，输入八位数字后按 Enter|
|精细拖动|按住 Shift 拖动，默认每个逻辑像素移动一帧|
|键盘打开菜单|菜单键或 Shift + F10|
|快捷键列表、作者主页|F5 → 快捷键、右键 → 关于 PvPlayer|
|音频波形、右侧响度与频谱|Shift + W、Shift + M|
|无边框窗口|Ctrl + B，Esc 退出|

常用键位按本机 PotPlayer 中文版默认菜单核对。PvPlayer 保留 F8 审片、F9 监看等专用操作，尚未覆盖 PotPlayer 的全部菜单或自定义键位。

**设置保存**　F5 左侧选择分类，右侧更改选项。支持搜索、鼠标滚轮、滚动条与 Page Up / Page Down 连续浏览。外观即时预览，取消时恢复上次应用的主题。“应用”保留窗口，“确定”应用后关闭。Esc 取消尚未应用的更改。Tab 在分类和选项之间切换，方向键选择，空格切换开关。需要重置时选“恢复默认”并点击“应用”。应用会把偏好写入程序同目录的 pvplayer-settings.ini，播放进度默认不保存，开启后在本机按路径散列保存最近 100 项。同目录中没有新配置时会读取旧版 mplayer-settings.ini 或 luma-settings.ini。请先解压到有写权限的目录。

**大文件操作**　F5 → 播放 → 时间线可关闭缩略图，或只在松手时更新主画面。F5 → 滤镜可以改为软件解码，按 Ctrl + Y 重开生效。F7 的亮度、对比度、饱和度和伽马是手动预览修正，核对原始信号时均设为 0。

时间线上悬停稍候可见关键帧缩略图，停稳约 110 毫秒后请求精确预览。长 GOP 编码可能需要额外解码时间。松手后播放头精确跳转，保留之前的暂停或播放状态。先拖到附近，再按住 Shift 微调，保持 Shift 按下至松开鼠标。缩略图只用于定位，监看色彩请以主画面为准。

时间码优先使用视频轨、容器的起始标记，无标记时从零计算。以 01:00:01;10 为例，按 G 后输入 01000110。分号表示丢帧编号 DF，冒号表示非丢帧编号 NDF。时间码按标称帧率换算，可变帧率、非连续时间码和多段编辑列表暂不保证逐帧对齐。

默认按编码选择硬解，H.264、HEVC 等 MOV 可使用 D3D11VA，ProRes、PNG、QTRLE 保持软件解码。按 Tab 检查实际解码器、帧率、帧序号、色彩信号和丢帧计数。手动 HDR10 仅适用于已启用 HDR 的兼容屏幕。普通屏幕建议自动或 Rec.709，详见[审片指南与测试结果](docs/review.md)。

## 兼容性与进度

[0.3 播放回归](docs/regression.md) · [视觉规范](docs/identity.md) · [待评审的专业功能](docs/proposals.md) · [0.2 测试结果](docs/review.md) · [0.1 基线](docs/validation.md) · [开源调研与复用](docs/reuse.md) · [开发计划与 Git 工作流](docs/project.md) · [第三方声明](THIRD_PARTY.md)

实测覆盖 20 种样片组合，以及大体积 4K、8K 文件。暂未验证 Apple HEVC with Alpha、HDR 实屏色准、预乘边缘精度和整片长时间负载。提供安装包和可选文件关联。线上更新依赖项目仓库和访问权限。

</details>

## 代码与许可

项目曾用名为 Mplayer、Luma Player，与 [MPlayer](https://mplayerhq.hu/) 无关联。


[GPUI Kit 1.0.0](docs/identity.md) 提供图标和尺寸基准。主程序复用了 [Argus](https://github.com/Ray-lea/Argus/tree/acddf326d76863180b2b4ccaf1eb55c910cc7e91) 的主题、图标动作与缓动代码。Rust 主程序按 [AGPL-3.0-or-later](notices/Argus-AGPL-3.0.txt) 提供，保留其他组件的原始声明。便携包的 source 目录包含应用源码、构建脚本与锁文件。独立运行组件的版本和来源见 [第三方声明](THIRD_PARTY.md)。尚未完成面向公众分发的依赖审计。

## 从仓库构建

<details>
<summary>展开 Windows 开发、测试与打包步骤</summary>


面向 Windows x64，推荐使用近期稳定版 Rust、Cargo、rustfmt、Clippy 和 MSVC C++ 构建工具。全新克隆还需要 7-Zip 命令行工具，或手动将匹配的 DLL 放在 vendor/libmpv 下。PowerShell 命令在项目根目录执行。

~~~powershell
./scripts/build.ps1
~~~

脚本使用 Cargo.lock，检查格式、Clippy、单元测试和 DLL，生成 release 目录的可执行文件及运行库。依赖下载位置与哈希在 scripts/runtime.ps1 中。若上游旧版构建不可用，可使用本地已验证的 DLL，或传入原始 7z 归档。

~~~powershell
./scripts/runtime.ps1 -Archive 'D:/downloads/mpv-dev.7z' -SevenZip 'C:/Program Files/7-Zip/7z.exe'
~~~

本机工作区额外提供了便携 GNU 工具链。下列第一行只对当前 PowerShell 会话生效，无需全局安装。此命令依赖当前工作区的目录结构，普通克隆按上面的标准流程构建。

~~~powershell
. ./scripts/local-env.ps1 -ToolRoot ../../work
./scripts/build.ps1 -MediaTests
~~~

完整打包使用 PowerShell 7 和 [llvm-mingw](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261202) x64 UCRT 的 clang++.exe。可设置环境变量 PV_CLANG 指向其完整路径。scripts/scopes.ps1 编译随仓库提供的 C++20、ImGui、D3D11 渲染器，并将 DLL 和着色器复制到 Cargo 目标目录。不编译本模块时可用 Rust 基础视图。

首次生成完整测试集需要带 ProRes、libx264、libx265、libvpx 与 libaom 编码器的 FFmpeg。生成脚本会拒绝覆盖已有文件。额外 10 种格式和 4K、8K 测试请按[复测步骤](docs/review.md)执行。

~~~powershell
./scripts/fixtures.ps1
./scripts/extra-fixtures.ps1
./scripts/qc-fixtures.ps1
./scripts/reference.ps1
./scripts/build.ps1 -Package -ReferenceClip 'D:/素材/4K60-ProRes-HQ.mov'
~~~

打包将生成 dist/PvPlayer-x64。发布验收需要本地高码率原片，仅在测试中读取。若已生成压力样片，增加 -Stress 同时测试 4K、8K 与透明大文件。详见[具体规格和通过条件](docs/regression.md)。

开发时可使用 cargo run -- "D:/素材/镜头.mov"。调试构建也会在 vendor/libmpv 中找 DLL。仅需检查源码时运行 cargo test --locked。

</details>
