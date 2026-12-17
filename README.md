<h1><img src="assets/PvPlayer.svg" alt="" width="36" align="absmiddle"> PvPlayer</h1>

**给游戏 PV、动画和特效制作团队的 Windows 播放器。**

- **整组渲染图直接播**　打开一张编号 PNG 或 EXR，就能连起来看整段动画，省去转视频的时间。
- **新旧两版同步看**　并排看动作，拖动分界线看细节，切到差值图就能找出哪里改了。
- **换底色查黑边**　给透明 MOV、PNG 和 EXR 换上黑底、白底或棋盘格，看清发丝和粒子的边缘。
- **快速找到要改的那一帧**　拖动进度条先看预览，松手回到原片，还能逐帧微调。
- **对着鼓点看切镜**　镜头色带和声音波形放在同一条时间线上，方便检查画面切换得早了还是晚了。
- **自动找出可疑帧**　把疑似黑帧与单帧闪变列出来，点时间码就能跳过去检查。
- **边播边看颜色和响度**　示波器和响度表能单独放在右边或副屏，视频画面保持原来的大小。
- **框出要改的地方**　给单帧或一段镜头写意见，循环复查，最后导出 CSV 或 HTML 报告。

<p align="center"><img src="docs/pv-player.png" width="65.4%" alt="PvPlayer 播放茜特菈莉角色预告，底部为音频波形、镜头色带和第 4986 帧的时间码"> <img src="docs/pv-scopes.png" width="32.7%" alt="同一帧的 RGB 波形、CIE 色度图、直方图和矢量图"></p>

<p align="center"><sub>同一帧的画面与色彩监看　·　片内时码 00:01:23:06　·　第 4986 帧</sub></p>

[1.4.2 原目录更新、图片识别与后台优化](docs/release-1.4.2.md) · [1.4.1 交互与下载更新](docs/release-1.4.1.md) · [1.4.0 时间线、监看与均衡器](docs/release-1.4.0.md)

## Windows x64 · 1.3.0

**[下载安装向导](https://github.com/Mengj1ng/PvPlayer/releases/download/v1.3.0/PvPlayer-v1.3.0-win-x64-Setup.exe)**　·　[便携包](https://github.com/Mengj1ng/PvPlayer/releases/download/v1.3.0/PvPlayer-v1.3.0-win-x64.zip)　·　[MSI](https://github.com/Mengj1ng/PvPlayer/releases/download/v1.3.0/PvPlayer-v1.3.0-win-x64.msi)　·　[校验值与版本说明](https://github.com/Mengj1ng/PvPlayer/releases/tag/v1.3.0)

- **把意见直接画在视频上**　按 Ctrl + N 打开右栏，拖出箭头、方框、椭圆或手绘线，选「文字」后在画面上点击打字。按 N 写当前帧意见，两次 Shift + N 标记区间。
- **改名或移动也能接着审**　批注默认在本机自动保存，通常可以按文件内容找回。换电脑用 .pvreview 备份，保留标记和历史记录。
- **把带图的报告发给同事**　点「图文报告」导出单个离线 HTML，浏览器可隐藏标记或另存 PDF。[保存、恢复和报告示例说明](docs/release-1.3.0.md)
- **Ctrl + 滚轮** 围绕鼠标放大，按住左键平移，**Ctrl + 0** 回到适配窗口。
- **拖动更跟手**　拖动时跳过不变的标题栏和整幅画面的重复复制。部分单视频轨 H.264 的 MKV、TS 也能用快速预览。[可见窗口实测](docs/visible-drag.md)
- **看颜色有据可查**　用灰阶和色条检查波形刻度、矢量靶心、色度坐标和直方图。[验证方法和误差](docs/scope-calibration.md)

[![图文报告展示三个镜头的箭头、框选、文字和跟进记录。点击查看单帧示例](docs/review-1.3.0.png)](docs/annotation-1.3.0.png)

从旧版升级请先从托盘完全退出，再用安装向导在原路径更新。MSI 适合部署，便携版解压后打开 **PvPlayer.exe**。三个包均含 FFmpeg、ffprobe、libmpv 和监看组件，当前未签名。[安装与升级说明](docs/publishing.md)

## 文件管理和质检

- **整批检查交付视频**　按 Shift+F8，在右侧「素材质检」点「扫描列表」。可暂停、继续或取消。点时间跳到对应素材，检查后标为已核，还能导出 CSV。
- **更容易找到同一条片子的不同版本**　单独打开视频时，自动查找同目录下片名相近、语言或版本标记不同的文件。可在 F5 → 播放 → 同目录视频关闭。
- **性能吃紧时优先播放**　快速拖动可选择自动、低负载或固定清晰度。低负载模式在暂停时准备附近的预览，拖完回原片确认。
- **中文输入法下也能用快捷键**　播放器单独处理按键，搜索和批注仍可输入中文。Esc 默认先收起面板或退出当前模式，再关闭窗口。可在 F5 → 鼠标与键盘改为直接关闭。
- **PNG 和 EXR 可分别关联**　安装向导和 F5 → 文件关联都可以选择。两项默认不勾选，Windows 默认打开方式由你确认。

[本机验证与质检范围](docs/release-1.1.0.md)

## 其他实用功能

- **MOV 也能快速拖动**　符合条件的 MP4 和 MOV 短片会提前生成预览。长片暂停时，只缓存附近的片段。
- **EXR 能看原始数值**　可以切换 ACEScg、ACES2065-1，调整曝光，读取当前图层的浮点 RGBA。
- **亮暗区域一眼分开**　假色图把画面分成七档，用不同颜色标出暗部、中间调和高光。
- **连续比较多个版本**　保持 A 片不动，依次换入不同的 B 片。差值图能告诉你改动有多大、涉及多少采样点。
- **直接在批注里改字**　单击定位原帧，双击修改意见。按时码逐条回看，区间批注可以循环播放。
- **更新由你决定**　启动时默认不检查更新。打开「关于」会向 GitHub 查询最新正式版。可在基本设置里选择启动提醒或下载安装包，校验通过后由你手动安装。

<p align="center"><img src="docs/pv-frame.png" width="65.4%" alt="第 2826 帧，粉色天空与人物面部的高光"> <img src="docs/pv-exposure.png" width="32.7%" alt="同一帧的七档假色图和各档占比"></p>

<p align="center"><sub>同一帧的原画面与假色图　·　片内时码 00:00:47:06　·　黑边也参与亮度统计</sub></p>

<details>
<summary><strong>看同一段片子的亮度、RGB 分量和声音分析</strong></summary>

<p align="center"><img src="docs/pv-basic.png" width="54%" alt="基础四分屏，显示亮度波形、RGB 分量、矢量图与直方图"> <img src="docs/pv-audio.png" width="36.75%" alt="响度、真峰值、立体声相关度和频谱"></p>

左侧四张图来自上面的第 2826 帧。右侧显示这段片子的音轨分析，综合响度和真峰值描述的是整段声音。

</details>

<sub>演示素材为《原神》角色预告「茜特菈莉：星之眼的注视」。画面版权归原权利人所有，仅用于展示播放器功能。PvPlayer 是独立项目，与游戏官方无隶属关系。仓库不含该视频。</sub>

## 播放和拖动有多快？

用 1080p60 的 MP4 实际拖动进度条。额外加压时测得的 GPU 利用率约为 48% 至 52%。数据来自桌面合成后的画面变化，延迟只统计能匹配原片的画面。

| 加压拖动 | 1.1.1 | 1.3.0 |
|---|---:|---:|
| 刚打开，每秒画面变化 | 48.7 次 | **85.8 次** |
| 刚打开，匹配延迟 P95 | 304.9 毫秒 | **25.6 毫秒** |
| 预热后，每秒画面变化 | 93.5 次 | **115.3 次** |
| 预热后，匹配延迟 P95 | 18.4 毫秒 | **12.8 毫秒** |

拖动跨越多个原片帧，变化次数可以超过 60。预热后最长可见间隔为 43.8 毫秒，旧版为 38.8 毫秒。个别停顿仍然存在。[查看样本量、复测脚本和其他封装结果](docs/visible-drag.md)

<details>
<summary>1.0.0 历史测试与程序内部耗时</summary>

| 1.0.0 本机实测 | 结果 |
| --- | --- |
| 5.89 GB 的 4K 59.94 fps ProRes 原片 | 完整播放约 28.5 秒，显示和解码均 **0 掉帧** |
| 8K24 MP4、4K60 MOV、4K 透明 MOV | 各播放约 6 秒，显示和解码均 **0 掉帧** |
| 1080p60 MP4 拖动预览 | 360 个位置中 **359 个**在 16.67 毫秒内完成绘制，P95 为 **1.38 毫秒** |
| 1080p60 MOV 双屏同步预览 | 360 个位置中 **359 个**在 16.67 毫秒内完成绘制，P95 为 **1.93 毫秒** |
| 4K 原片开启实时监看 | 8 秒内图表更新 **161 次**，期间未增加掉帧 |

拖动测试先预热短片 5 秒，计时到预览绘制完成，不含屏幕刷新时间。P95 表示 95% 的操作在该时间内完成。松手后，MP4 三次回到原片分别用了 53、63、100 毫秒。首次打开或缓存未命中时会更慢。8K MP4 原片精确定位的中位数为 357 毫秒。

[完整测试数据与硬件限制](docs/release-1.0.0.md) · [动效与交互复核](docs/motion-audit.md) · [各版变化](CHANGELOG.md)

</details>

<details>
<summary><strong>和 PotPlayer 比，打开一段片子要多久？</strong>（0.8.5 历史测试）</summary>

![同机启动到首帧的中位耗时对照](docs/first-frame-0.8.5.svg)

| 本地视频 | PvPlayer 0.8.5 | PotPlayer 64 位 26.07.01 | 本机少等 |
| --- | ---: | ---: | ---: |
| 1080p60 H.264 MP4 | **0.390 秒** | 2.720 秒 | 2.33 秒 |
| 4K30 ProRes 422 HQ MOV | **0.436 秒** | 2.837 秒 | 2.40 秒 |

在同一台 Windows 电脑上，从**启动新进程**计时到**视频色块在屏幕上出现**。每种素材各预热一次，再交替启动 8 轮，取中位数。两款软件各 16 次正式测试都检测到首帧。这台电脑上，PotPlayer 约 1.65 秒后才出现可见窗口，启动过程占了差距的很大一部分。结果只代表本机配置，不能据此比较纯解码速度或已经打开的播放器切换文件的速度。[原始数据](docs/open-0.8.5.csv) · [方法与限制](docs/validation-0.8.5.md)

**直接打开渲染序列**　 同样只传入第 1 张图，PvPlayer 在 PNG 16 位、EXR HALF 各两轮中都自动播到了第 13 张的换色位置，约用 0.49 秒，符合 24 fps 的节奏。本机 PotPlayer 4 轮都出现了窗口，但在 4 秒内均未检测到首图色块或后续换色。这个对照只覆盖直接打开首图的操作，未尝试其他导入方式或插件。

</details>

<details>
<summary><strong>查看色彩、帧率与多通道 EXR 测试</strong></summary>

- **色彩**　两组 10 位 BT.709 测试图共 128 个采样点。视频范围与全范围的数字回读平均 ΔE₀₀ 分别为 0.00725 和 0.01214。显示器本身仍需校准。
- **帧率**　PNG 8/16 位、EXR HALF/FLOAT 各切换 4 次帧率，16 次都保留了当前帧。24 张图按 29.97 fps 播放是 0.8008 秒，按 60 fps 是 0.4 秒。
- **多通道 EXR**　支持切换平面 EXR 的图层，暂不支持 Deep EXR。首遍解码速度取决于通道数量和压缩方式。[一组 103 通道素材](docs/validation-0.8.2.md)在历史测试中首遍用了 64 秒，缓存后为 9.16 秒。与 AE 对照时，请统一帧率、色彩空间、Alpha 解释和显示变换。
- **预览切回原片**　0.8.5 修正过 MP4 拖动松手后闪回旧画面的问题。[24 次复测记录](docs/handoff-0.8.5.csv)

</details>

## 使用指南

[序列与 AE](docs/sequences.md) · [双片对比与批注](docs/studio.md) · [色彩监看](docs/scopes.md) · [格式支持](docs/formats-0.9.0.md) · [安装与卸载](docs/publishing.md)

<details>
<summary><strong>查看操作方法、快捷键和兼容性说明</strong></summary>

### 快速上手

**图像序列**　打开任意一张编号 PNG 或 EXR，在画面上方点击当前 fps 数值调整帧率。默认 24 fps。切换时重新索引，选择会保存为下次打开序列的默认值。多通道 EXR 可在同一栏切换图层。

**拖动预览**　支持符合条件的单视频轨 SDR MP4、MOV、M4V 和 QT。拖动时看到「代理预览」标记，说明当前画面仅供定位。松手后等原片恢复再检查画质。按住 Shift 拖动可绕过自动预览。[0.9.0 双屏实测](docs/release-0.9.0.md) · [1.0.0 预览范围](docs/release-1.0.0.md)

**F5 → 基本** 可在简体中文、English、日本語、한국어 间切换。按 **Ctrl+B** 切换无边框窗口，按 **Esc** 返回。无边框窗口上沿可拖动。全屏和无边框默认静止 3 秒收起控制栏。

- **F5 → 基本** 选择日常播放、专业审片、色彩监看或音频检查工作区。设置按分类连续滚动。多窗口、复用窗口和追加队列也在这里设置。
- **F5 → 声音** 选择输出设备、独占、声道、PCM 或数字直通。主轨可调混音、延迟、十段均衡与动态处理。
- **Shift+W** 开关音频波形，**Shift+M** 开关响度与频谱。也可从「声音」菜单进入。**F8** 的「分析与代理」可设置自动切镜和逐帧代理。松开进度条后回到源画面。
- **F5 → 文件关联** 选择格式并在 Windows 中确认默认应用。含 PNG、EXR 在内的 66 种扩展名共用播放器图标，右下角的格式名随扩展名变化。不同尺寸的文件缩略图与 Windows 图标缓存会影响实际显示。
- F5 → 时间线可设置缩略图开关、大小、延时和拖动清晰度。F5 → 基本可选择关闭窗口后退出或保留后台。默认在托盘保留 5 分钟，右键可立即退出。

[安装与发布流程](docs/publishing.md) · [旧版性能记录](docs/validation-0.6.md)

### 第一次播放

双击便携目录的 **PvPlayer.exe**。请保留同目录下的 libmpv-2.dll、PvScopes.dll、shaders 和 charts。点“打开文件”或拖入文件、文件夹。多选时按文件名自然排序，文件夹只读取首层。右键或点左上角 PvPlayer 打开功能菜单。使用 F5 打开选项，F6 打开播放列表，F7 进入画面调节。使用右键菜单的「关于 PvPlayer」查看项目地址、版本和更新提示，许可见 notices 文件夹。

[深色窗口](docs/ui-dark.png) · [外观设置](docs/appearance.png) · [右键菜单布局](docs/menus.png) · [视频选项](docs/preferences.png) · [时间线预览](docs/timeline.png)

### 操作与设置

试播随附的 **alpha-4444.mov**，按空格暂停。画面从左到右依次为全透明、半透明和不透明测试区。按 **Shift + G** 或在 F5 → 视频 → 透明背景中选择，切换棋盘格、黑、白、绿四种背景。右侧应基本保持不变。按 **Tab** 查看像素格式、帧率、解码方式及 Alpha 分量。

MOV 是容器。仅含不透明画面的文件切换底色后不会产生透明效果。含 Alpha 分量也可能每个像素都完全不透明。此功能在播放器内合成预览，不修改源文件，不会让窗口透出桌面。

|操作|快捷键|
|---|---|
|打开媒体、添加外挂字幕|F3 或 Ctrl + O|
|打开文件夹、关闭播放、重开当前文件|F2、F4、Ctrl + Y|
|审片菜单、实时监看、独立监看窗口|F8、F9、Shift + F9|
|批注面板、帧批注、标记区间起止|Ctrl + N、N、Shift + N|
|批注栏当前帧撤销、重做画面标记|Ctrl + Z、Ctrl + Shift + Z|
|画面内框选批注、定位缩放、复位|Ctrl + 左键拖动、Ctrl + 滚轮、Ctrl + 0|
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
|批量质检、切换待复核点|Shift+F8，面板打开时 Ctrl+↑ / ↓|
|上一个或下一个对比版本 B|Ctrl+PageUp / PageDown|
|上一个或下一个 EXR 图层|Shift+PageUp / PageDown|
|快捷键列表、项目主页和版本|F5 → 快捷键、右键 → 关于 PvPlayer|
|音频波形、右侧响度与频谱|Shift + W、Shift + M|
|无边框窗口|Ctrl + B，Esc 退出|

常用键位按本机 PotPlayer 中文版默认菜单核对。PvPlayer 保留 F8 审片、F9 监看等专用操作，尚未覆盖 PotPlayer 的全部菜单或自定义键位。

**设置保存**　F5 左侧选择分类，右侧更改选项。支持搜索、鼠标滚轮、滚动条与 Page Up / Page Down 连续浏览。外观即时预览，取消时恢复上次应用的主题。“应用”保留窗口，“确定”应用后关闭。Esc 取消尚未应用的更改。Tab 在分类和选项之间切换，方向键选择，空格切换开关。需要重置时选“恢复默认”并点击“应用”。应用会把偏好写入程序同目录的 pvplayer-settings.ini，播放进度默认不保存，开启后在本机按路径散列保存最近 100 项。同目录中没有新配置时会读取旧版 mplayer-settings.ini 或 luma-settings.ini。请先解压到有写权限的目录。

**大文件操作**　F5 → 播放 → 时间线可关闭缩略图，或只在松手时更新主画面。F5 → 滤镜可以改为软件解码，按 Ctrl + Y 重开生效。F7 的亮度、对比度、饱和度和伽马是手动预览修正，核对原始信号时均设为 0。

时间线上悬停稍候可见关键帧缩略图，停稳约 110 毫秒后请求精确预览。长 GOP 编码可能需要额外解码时间。松手后播放头精确跳转，保留之前的暂停或播放状态。先拖到附近，再按住 Shift 微调，保持 Shift 按下至松开鼠标。缩略图只用于定位，监看色彩请以主画面为准。

时间码优先使用视频轨、容器的起始标记，无标记时从零计算。以 01:00:01;10 为例，按 G 后输入 01000110。分号表示丢帧编号 DF，冒号表示非丢帧编号 NDF。时间码按标称帧率换算，可变帧率、非连续时间码和多段编辑列表暂不保证逐帧对齐。

默认按编码选择硬解，H.264、HEVC 等 MOV 可使用 D3D11VA，ProRes、PNG、QTRLE 保持软件解码。按 Tab 检查实际解码器、帧率、帧序号、色彩信号和丢帧计数。手动 HDR10 仅适用于已启用 HDR 的兼容屏幕。普通屏幕建议自动或 Rec.709，详见[审片指南与测试结果](docs/review.md)。

### 兼容性与进度

[0.3 播放回归](docs/regression.md) · [视觉规范](docs/identity.md) · [待评审的专业功能](docs/proposals.md) · [0.2 测试结果](docs/review.md) · [0.1 基线](docs/validation.md) · [开源调研与复用](docs/reuse.md) · [开发计划与 Git 工作流](docs/project.md) · [第三方声明](THIRD_PARTY.md)

实测覆盖 20 种样片组合，以及大体积 4K、8K 文件。暂未验证 Apple HEVC with Alpha、HDR 实屏色准、预乘边缘精度和整片长时间负载。提供安装包和可选文件关联。线上更新依赖项目仓库和访问权限。

</details>

## 代码与许可

[GPUI Kit 1.0.0](docs/identity.md) 提供图标和尺寸基准。Rust 主程序按 [AGPL-3.0-or-later](notices/Argus-AGPL-3.0.txt) 提供，保留其他组件的原始声明。便携包的 source 目录包含应用源码、构建脚本与锁文件。独立运行组件的版本和来源见 [第三方声明](THIRD_PARTY.md)。尚未完成面向公众分发的依赖审计。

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

开发索引、回归与缓存维护见[开发手册](docs/DEV.md)。本机工作区额外提供了便携 GNU 工具链。下列第一行只对当前 PowerShell 会话生效，无需全局安装。此命令依赖当前工作区的目录结构，普通克隆按上面的标准流程构建。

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
