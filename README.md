# PvPlayer · 0.8.4

**MP4 快速拖动**　F5 → 时间线中默认开启。本机安装 FFmpeg 后，符合条件的 SDR 短片会在后台逐帧生成内存预览。标有「代理预览」时用于找镜头，停住约 90 毫秒或松手即请求原片。按住 Shift 微调可绕过自动预览。刚打开、未缓存的位置仍由主播放器定位。详见[实测与适用条件](docs/validation-0.8.4.md)。

**标题栏**　长文件名仅显示一行，按 F6 查看完整名称。右上角分隔线左边是审片工具，右边是置顶、最小化、最大化和关闭。

![150% 缩放下的标题栏](docs/title-0.8.4.png)

**MP4 与 MOV 定位**　从空白首页打开文件前会异步预热视频输出。进度条松手复用同一目标的精确请求，已缓存的缩略图可立即显示。按住 Shift 可逐帧微调。高分辨率长 GOP 素材仍有解码延迟，可在 F5 → 时间线启用逐帧代理，生成后用于预览。参见[分阶段实测、反例与覆盖范围](docs/validation-0.8.3.md)。

**多通道 EXR** 打开任意编号帧，在画面上方右侧切换图层。首次读取密集渲染文件会慢，观察序列栏的缓存进度，保持当前图层再回放。F6 向右展开播放列表。F5 下拉框支持方向键、回车和 Esc。[0.8.2 序列实测与验证边界](docs/validation-0.8.2.md)

点顶栏「响度」（Shift + M）或「监看」（F9），工具窗口在播放器右侧打开。两者可以同时使用。拖动工具标题栏可移到副屏，点「停靠」重新跟随主窗口。主画面保持原尺寸。[查看窗口布局与实心图标](docs/tools.md)

打开一张带编号的 PNG 或 EXR 即可载入整段。按 F5 → 图像序列，设置帧率、传递函数、Alpha 和缺帧处理。请先阅读[序列与 AE 对照方法](docs/sequences.md)。顶栏的「波形」和「响度」分别打开时间线波形和右侧音频监看。[0.8.0 序列验证记录](docs/validation-0.8.md)。

按 G 输入时间码，按 Shift + K 显示镜头色带。对比时可直接拖动 A 的进度条，同时定位 A 和 B。

Windows x64 本地视频播放器，针对剪辑与动效素材提供透明背景预览。Rust 负责 Win32 窗口、队列和控制逻辑，libmpv 负责播放与渲染。当前版本是可运行的开发预览。本项目曾用名为 Mplayer、Luma Player，本项目与 [MPlayer](https://mplayerhq.hu/) 无关联。

**实时色彩监看**　播放时按 F9，打开 HDRScopes 的波形、CIE 色度、直方图与矢量图。按 F8 可打开四套 10 bit 测试片。详见[使用方法及信号范围](docs/scopes.md)和[本机播放与色差回归](docs/validation-0.8.md)。

![实时四联图](docs/live.png)

**审片工具**　F8 统一进入[双片对比、Alpha 取样、监看 LUT、帧批注、色带与播放诊断](docs/studio.md)。Shift + T 在进度、源时码、片内帧之间切换。已保存的偏好继续生效。[0.7 测试记录](docs/validation-0.7.md) · [早期视觉复核](docs/visual-audit.md) · [0.4 测试记录](docs/validation-0.4.md)

**0.3.0 修复**　取消 0.2.0 全局两线程限制，恢复高码率 ProRes 软解并行度。详见[实片回归与发布条件](docs/regression.md)。

F5 → 基本 → 外观默认跟随 Windows 应用颜色，可固定为浅色或深色。仍可在同页关闭动画。

## 0.8 快速上手

**F5 → 基本** 可在简体中文、English、日本語、한국어 间切换。按 **Ctrl+B** 切换无边框窗口，按 **Esc** 返回。无边框窗口上沿可拖动。全屏和无边框默认静止 3 秒收起控制栏。

- **F5 → 基本** 选择日常播放、专业审片、色彩监看或音频检查工作区。设置按分类连续滚动。多窗口、复用窗口和追加队列也在这里设置。
- **F5 → 声音** 选择输出设备、独占、声道、PCM 或数字直通。主轨可调混音、延迟、十段均衡与动态处理。
- **F8** 可直接开关波形和响度。自动切镜和逐帧代理位于「分析与代理」。代理只服务于拖动，松开后回到源画面。F8 的双片对比新增 RGB 绝对差值。
- **F5 → 文件关联** 选择格式并在 Windows 中确认默认应用。34 种媒体文件共用播放器图标，右下角的格式名随扩展名变化。不同尺寸的文件缩略图与 Windows 图标缓存会影响实际显示。
- 代理、音频分析、切镜与批注 PNG 需要本机完整的 FFmpeg 命令行工具，可放在播放器旁或放入 PATH。它与 libmpv 内部使用的解码库分开。普通播放、实时监看和色带不依赖该工具。

[安装与私有发布流程](docs/publishing.md) · [旧版性能记录](docs/validation-0.6.md)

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

**设置保存**　F5 左侧选择分类，右侧更改选项。支持搜索、鼠标滚轮、滚动条与 Page Up / Page Down 连续浏览。外观即时预览，取消时恢复上次应用的主题。“应用”保留窗口，“确定”应用后关闭。Esc 取消尚未应用的更改。Tab 在分类和选项之间切换，方向键选择，空格切换开关。需要重置时选“恢复默认”并点击“应用”。应用会把偏好写入程序同目录的 pvplayer-settings.ini，未保存私人播放记录。同目录中没有新配置时会读取旧版 mplayer-settings.ini 或 luma-settings.ini。请先解压到有写权限的目录。

**大文件操作**　F5 → 播放 → 时间线可关闭缩略图，或只在松手时更新主画面。F5 → 滤镜可以改为软件解码，按 Ctrl + Y 重开生效。F7 的亮度、对比度、饱和度和伽马是手动预览修正，核对原始信号时均设为 0。

时间线上悬停稍候可见关键帧缩略图，停稳约 110 毫秒后请求精确预览。长 GOP 编码可能需要额外解码时间。松手后播放头精确跳转，保留之前的暂停或播放状态。先拖到附近，再按住 Shift 微调，保持 Shift 按下至松开鼠标。缩略图只用于定位，监看色彩请以主画面为准。

时间码优先使用视频轨、容器的起始标记，无标记时从零计算。以 01:00:01;10 为例，按 G 后输入 01000110。分号表示丢帧编号 DF，冒号表示非丢帧编号 NDF。时间码按标称帧率换算，可变帧率、非连续时间码和多段编辑列表暂不保证逐帧对齐。

默认按编码选择硬解，H.264、HEVC 等 MOV 可使用 D3D11VA，ProRes、PNG、QTRLE 保持软件解码。按 Tab 检查实际解码器、帧率、帧序号、色彩信号和丢帧计数。手动 HDR10 仅适用于已启用 HDR 的兼容屏幕。普通屏幕建议自动或 Rec.709，详见[审片指南与测试结果](docs/review.md)。

## 兼容性与进度

[0.3 播放回归](docs/regression.md) · [视觉规范](docs/identity.md) · [待评审的专业功能](docs/proposals.md) · [0.2 测试结果](docs/review.md) · [0.1 基线](docs/validation.md) · [开源调研与复用](docs/reuse.md) · [开发计划与 Git 工作流](docs/project.md) · [第三方声明](THIRD_PARTY.md)

实测覆盖 20 种样片组合，以及大体积 4K、8K 文件。暂未验证 Apple HEVC with Alpha、HDR 实屏色准、预乘边缘精度和整片长时间负载。提供安装包和可选文件关联。线上更新依赖项目仓库和访问权限。

## 代码与许可

[GPUI Kit 1.0.0](docs/identity.md) 提供图标和尺寸基准。主程序复用了 [Argus](https://github.com/Ray-lea/Argus/tree/acddf326d76863180b2b4ccaf1eb55c910cc7e91) 的主题、图标动作与缓动代码。Rust 主程序按 [AGPL-3.0-or-later](notices/Argus-AGPL-3.0.txt) 提供，保留其他组件的原始声明。便携包的 source 目录包含应用源码、构建脚本与锁文件。独立运行组件的版本和来源见 [第三方声明](THIRD_PARTY.md)。尚未完成面向公众分发的依赖审计。

## 从仓库构建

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
