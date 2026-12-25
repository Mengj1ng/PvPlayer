# PvPlayer 使用手册

[返回项目主页](../README.md) · [安装与更新](acceptance-1.4.2.md) · [历史测试](benchmarks-history.md)

[序列与 AE](sequences.md) · [双片对比与批注](studio.md) · [色彩监看](scopes.md) · [格式支持](formats-0.9.0.md) · [安装与卸载](publishing.md)

## 快速上手

**找镜头**　轻按 ← / → 或数字小键盘 4 / 6，默认后退或前进 5 秒。F5 搜索「方向键跳转」可以修改间隔。按住 → 以 3 倍速播放，按住 ← 静音快退。松开回到之前的速度或暂停状态。

**精确落帧**　快速拖动时，部分长视频会先显示附近的关键帧。停住或松开就能看到目标位置的原片。需要细调时按住 Shift 拖动。预读与缓存仅在内存中保留，关闭素材后释放。

**时间标尺**　视频播放默认显示。点击右侧 − / + 缩放，‹ / › 平移，点击倍率恢复全片。F5 → 时间线 → 时间标尺可关闭。Ctrl + 滚轮仅缩放画面。

**批注交付**　Ctrl + N 打开侧栏，Alt 拖出区间。点正文跳转，双击改文字，点区间时间码循环。图文报告可打印或另存为 PDF。导出菜单可制作[带批注视频](release-2.1.1.md)，完成后点「已导出」可定位文件。

**成片交付**　右键 → 审片 → 素材质检。Shift+F8 打开定位面板。需要一次核对多个文件时，先打开参考成片，然后从同一菜单导出[交付报告](delivery.md)。可按项目自定义分辨率、帧率、音频和色彩要求。

**浏览图片**　单图没有时间线。用 ↑ ↓ 翻看同目录图片，数字命名造成误识别时可在「创作工具」中切换单图或序列。

**图像序列**　打开任意一张编号 PNG 或 EXR。默认以 **60 fps** 播放。首次打开新版时，旧配置中的 24 fps 会切换为 60 fps，其他帧率保持不变。点击画面上方的帧率即可切换，播放器会记住你的选择。多通道 EXR 可在同一栏切换图层。

**拖动预览**　支持符合条件的单视频轨 SDR MP4、MOV、M4V 和 QT。拖动时看到「代理预览」标记，说明当前画面仅供定位。松手后等原片恢复再检查画质。按住 Shift 拖动可绕过自动预览。[0.9.0 双屏实测](release-0.9.0.md) · [1.0.0 预览范围](release-1.0.0.md)

**F5 → 基本** 可在简体中文、English、日本語、한국어 间切换。按 **Ctrl+B** 切换无边框窗口，按 **Esc** 返回。无边框窗口上沿可拖动。全屏时移动到上、下边缘分别显示顶栏和底栏，移开后收起。

- **F5 → 基本** 选择日常播放、专业审片、色彩监看或音频检查工作区。设置按分类连续滚动。多窗口、复用窗口和追加队列也在这里设置。
- **F5 → 声音** 选择输出设备、独占、声道、PCM 或数字直通。主轨可调混音、延迟、十段均衡与动态处理。
- **Shift+W** 开关音频波形，**Shift+M** 开关响度与频谱。也可从「声音」菜单进入。**F8** 的「分析与代理」可设置自动切镜和逐帧代理。松开进度条后回到源画面。
- **F5 → 文件关联** 选择格式并在 Windows 中确认默认应用。含 PNG、EXR 在内的 66 种扩展名共用播放器图标，右下角的格式名随扩展名变化。不同尺寸的文件缩略图与 Windows 图标缓存会影响实际显示。
- F5 → 时间线可设置缩略图开关、大小、延时和拖动清晰度。F5 → 基本可选择关闭窗口后退出或保留后台。默认在托盘保留 5 分钟，右键可立即退出。

[安装与发布流程](publishing.md) · [旧版性能记录](validation-0.6.md)

## 第一次播放

双击便携目录的 **PvPlayer.exe**。请保留同目录下的 libmpv-2.dll、PvScopes.dll、shaders 和 charts。点“打开文件”或拖入文件、文件夹。多选时按文件名自然排序，文件夹只读取首层。右键或点左上角 PvPlayer 打开功能菜单。使用 F5 打开选项，F6 打开播放列表，F7 进入画面调节。使用右键菜单的「关于 PvPlayer」查看项目地址、版本和更新提示，许可见 notices 文件夹。

[深色窗口](ui-dark.png) · [外观设置](appearance.png) · [右键菜单布局](menus.png) · [视频选项](preferences.png) · [时间线预览](timeline.png)

## 操作与设置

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
|在时间线上逐帧定位|向上滚动前进一帧，向下滚动后退一帧。按住 Ctrl 滚动时忽略操作|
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

默认按编码选择硬解，H.264、HEVC 等 MOV 可使用 D3D11VA，ProRes、PNG、QTRLE 保持软件解码。按 Tab 检查实际解码器、帧率、帧序号、色彩信号和丢帧计数。手动 HDR10 仅适用于已启用 HDR 的兼容屏幕。普通屏幕建议自动或 Rec.709，详见[审片指南与测试结果](review.md)。

## 兼容性与进度

[0.3 播放回归](regression.md) · [视觉规范](identity.md) · [待评审的专业功能](proposals.md) · [0.2 测试结果](review.md) · [0.1 基线](validation.md) · [开源调研与复用](reuse.md) · [开发计划与 Git 工作流](project.md) · [第三方声明](../THIRD_PARTY.md)

实测覆盖 20 种样片组合，以及大体积 4K、8K 文件。暂未验证 Apple HEVC with Alpha、HDR 实屏色准、预乘边缘精度和整片长时间负载。提供安装包和可选文件关联。线上更新依赖项目仓库和访问权限。


## 代码与许可

[GPUI Kit 1.0.0](identity.md) 提供图标和尺寸基准。Rust 主程序按 [AGPL-3.0-or-later](../notices/Argus-AGPL-3.0.txt) 提供，保留其他组件的原始声明。便携包的 source 目录包含应用源码、构建脚本与锁文件。独立运行组件的版本和来源见 [第三方声明](../THIRD_PARTY.md)。尚未完成面向公众分发的依赖审计。

## 从仓库构建


面向 Windows x64，推荐使用近期稳定版 Rust、Cargo、rustfmt、Clippy 和 MSVC C++ 构建工具。全新克隆还需要 7-Zip 命令行工具，或手动将匹配的 DLL 放在 vendor/libmpv 下。PowerShell 命令在项目根目录执行。

~~~powershell
./scripts/build.ps1
~~~

脚本使用 Cargo.lock，检查格式、Clippy、单元测试和 DLL，生成 release 目录的可执行文件及运行库。依赖下载位置与哈希在 scripts/runtime.ps1 中。若上游旧版构建不可用，可使用本地已验证的 DLL，或传入原始 7z 归档。

~~~powershell
./scripts/runtime.ps1 -Archive 'D:/downloads/mpv-dev.7z' -SevenZip 'C:/Program Files/7-Zip/7z.exe'
~~~

开发索引、回归与缓存维护见[开发手册](DEV.md)。本机工作区额外提供了便携 GNU 工具链。下列第一行只对当前 PowerShell 会话生效，无需全局安装。此命令依赖当前工作区的目录结构，普通克隆按上面的标准流程构建。

~~~powershell
. ./scripts/local-env.ps1 -ToolRoot ../../work
./scripts/build.ps1 -MediaTests
~~~

完整打包使用 PowerShell 7 和 [llvm-mingw](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261202) x64 UCRT 的 clang++.exe。可设置环境变量 PV_CLANG 指向其完整路径。scripts/scopes.ps1 编译随仓库提供的 C++20、ImGui、D3D11 渲染器，并将 DLL 和着色器复制到 Cargo 目标目录。不编译本模块时可用 Rust 基础视图。

首次生成完整测试集需要带 ProRes、libx264、libx265、libvpx 与 libaom 编码器的 FFmpeg。生成脚本会拒绝覆盖已有文件。额外 10 种格式和 4K、8K 测试请按[复测步骤](review.md)执行。

~~~powershell
./scripts/fixtures.ps1
./scripts/extra-fixtures.ps1
./scripts/qc-fixtures.ps1
./scripts/reference.ps1
./scripts/build.ps1 -Package -ReferenceClip 'D:/素材/4K60-ProRes-HQ.mov'
~~~

打包将生成 dist/PvPlayer-x64。发布验收需要本地高码率原片，仅在测试中读取。若已生成压力样片，增加 -Stress 同时测试 4K、8K 与透明大文件。详见[具体规格和通过条件](regression.md)。

开发时可使用 cargo run -- "D:/素材/镜头.mov"。调试构建也会在 vendor/libmpv 中找 DLL。仅需检查源码时运行 cargo test --locked。
