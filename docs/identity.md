# PvPlayer 视觉规范

## 符号

标志由连续曲率圆角底和单个圆角播放三角组成。三角左侧垂直，上下镜像，尖端留出光学补偿。保持平面填色，缩到 16 像素仍可区分轮廓。

母版在 assets/PvPlayer.svg。运行 scripts/export-icon.ps1 输出 assets/PvPlayer.ico。包含 16、20、24、32、40、48、64、96、128、256 像素图标。主窗口与 EXE 共用符号，桌面和两套主题共用 #113E76 底板与白色三角。三角相较 0.6 左移 24 个母版单位，标题栏图标为 26 个逻辑像素。文件类型使用独立 ICO，三角缩小上移，为右下角的格式名留白。便携版母版在 source/assets。

|用途|浅色|深色|
|---|---|---|
|主要文字|#18192A|#F4F5FF|
|主操作|#113E76|#91BCF4|
|控制栏|#FFFFFF|#171B22|
|面板底色|#F5F7FA|#101216|
|激活背景|#DFEBFC|#192F4D|
|标志底色|#113E76|#113E76|
|播放三角|#FFFFFF|#FFFFFF|

窗口和菜单保持平面填充。按钮短边在 16–24、25–32、33–40、41–56 逻辑像素时，普通圆角半径上限依次为 3、4、5、6 像素。标志和大面板可用连续曲率，圆形播放键和滑杆保持原形。Windows 管理系统文件选择器。示波器固定使用暗色底和原版刻度，避免主题切换改变轨迹对比度。监看图表按原生 DPI 栅格化，控件使用系统 Segoe UI，并根据语言为中、日、韩字形合并微软雅黑、游ゴシック和 Malgun Gothic。缺失语言字体可能导致缺字。

## 安装向导

左右两栏各宽 324 和 486 个逻辑像素。左侧用 57 条矢量曲线组成播放符号、波形、轨道和完成标记。切换目标时保留当前速度。右栏操作区位置固定，标题和说明依次淡入，选项行在 100 毫秒内错开启动。复选框圆角 3 像素，主按钮和路径输入框圆角 5 像素。旧页文字用 88 毫秒退出，新页在第 79 毫秒开始进入，降低标题叠影。Windows 关闭动画后跳过主转场和波形循环。

版面层级参考 [Linear](https://linear.app/now/behind-the-latest-design-refresh) 和 [Raycast Windows](https://www.raycast.com/windows)，转场参考 [Microsoft 动效指南](https://learn.microsoft.com/en-us/windows/apps/design/motion/timing-and-easing)。图形由安装器在本地绘制。参考 [AI for UI](https://aiforui.dev/skills) 的动画性能与中断检查方法，用 [WPF 测试程序](../scripts/test-flow.ps1) 记录绘制间隔。

## 字体与动画

设置、侧栏与确认窗口沿用同一套明暗色板、文字层级和关闭按钮。整行命中范围与可见边界一致，窗口缩放后重算。键盘导航只移动焦点，确认才执行操作。放弃修改、清空等按钮使用危险色，默认焦点在取消。

依据 [Argus 固定版本的主题](https://github.com/Ray-lea/Argus/blob/acddf326d76863180b2b4ccaf1eb55c910cc7e91/resources/theme.json)选择字体和时长。下表使用 96 DPI 逻辑像素，随窗口 DPI 调整，不打包系统字体。DirectWrite 通过 GDI 互操作绘制到物理像素，按字体度量对齐文字与图标。缺少模块时使用 GDI 回退。深色界面的文字与激活按钮使用浅蓝衍生色保证对比度。

|用途|字号|字体与字重|
|---|---|---|
|产品名与设置标题|34 / 24|Segoe UI Variable Display，中文使用微软雅黑 UI，600|
|主要操作与侧栏|15 / 14|Segoe UI Variable Text 或 Segoe UI，中文使用微软雅黑 UI，400–600|
|菜单与说明|13 / 12|正文 400，强调 500 或 600|
|时间码、帧号与数值|13 / 14|Cascadia Mono，依次回退到 Cascadia Code、Consolas|

空窗口启动时，标志、字标和操作组依次从第 0、50、90 毫秒入场，280 毫秒收束。打开文件与文件夹按钮从第一帧起就固定在最终位置。文件参数在动画之前提交给解码器。加载图形在 167 ms 内轻移，首帧到达后用 250 ms 显示片名和播放头提示。标题与播放头跟随实际进度，动画不阻塞解码，不对画面做淡入。关闭“界面动画”或系统减少动态效果时直接呈现。悬停、播放状态与面板过渡复用 Argus 的姿态及缓动函数。

## 图标

0.8.0 参照 [Argus 的图标映射与线宽](https://github.com/Ray-lea/Argus/blob/acddf326d76863180b2b4ccaf1eb55c910cc7e91/src-gpui/src/frontend/assets.rs)，使用 [GPUI Kit 1.0.0](https://crates.io/crates/gpui-kit/1.0.0) 和配套 [gpui-kit-assets](https://crates.io/crates/gpui-kit-assets/1.0.0) 内的 Lucide 1.43.0 图标。从 0.8.1 起，使用 48 个源符号映射到 50 个控件图标定义。scripts/solid-icons.cjs 保留可直接填充的轮廓，对开放曲线、负形和状态标记进行实心适配与重绘。生成器产出闭合路径，使用奇偶填充规则，镂空区域显示当前控件的真实底色。[图标预览](icons-solid.png)。品牌标志、格式角标和示波器信号图形单独保留。

[设计规范](https://github.com/longbridge/gpui-kit/blob/v1.0.0/skills/gpui-kit-design-guides/references/design-guides.md) 的控件层级在现有 Win32 宿主中实现。标题栏工具采用 32 高的点击区域、4 间距和 16 图标。底栏采用 32 的操作区，分组间增加 8 的空隙。控件色彩来自 PvPlayer 的蓝色主题。播放键维持主要操作层级，循环状态只改变底色和前景。文件、设置、播放信息和透明底色入口保留在菜单及快捷键中。

### 重新生成图标和尺寸

常规离线构建直接读取已提交的 assets/gpui-icons.rs 和 assets/gpui-scale.rs。需要刷新时，在可访问 crates.io 的 Windows Rust 开发环境中安装 Windows SDK 和 Node 依赖 svgpath@2.6.0。令 Node 可解析该依赖，运行 `./scripts/refresh-ui.ps1`。工具通过 `gpui_kit::assets::AllAssets` 读取清单中的 SVG，通过 `SpacingTokens` 和 `TypographyTokens` 导出尺寸。Kit 的窗口事件循环和 GPU 渲染器不在播放器进程里运行。

无 Windows SDK 的 LLVM-MinGW 构建机可通过 GPUI_SHADERS_DIR 指向同版本 gpui_renderer_d3d11 的预编译着色器，并使用 `-Linker <x86_64-w64-mingw32-clang.exe>`。本机使用系统 D3DCompiler 编译随包 HLSL 的 8 组顶点与像素着色器。资源导出器必须能运行并写出实际 SVG，不能仅凭 Cargo 完成链接判断安装成功。资源更新后核对 notices/Lucide.txt，并检查亮色、深色、四语、最小窗口和操作热区。

菜单和子菜单原位淡入 130 ms。文字、箭头与点击位置固定。普通全屏默认静止 3 秒后收起控制栏，收起约 180 ms，唤回约 135 ms。系统关闭动画或关闭界面动画后直接显示。
