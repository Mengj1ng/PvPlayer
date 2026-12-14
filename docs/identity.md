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

窗口和菜单保持平面填充。按钮用三次贝塞尔段过渡到直边。Windows 管理系统文件选择器。示波器固定使用暗色底和原版刻度，避免主题切换改变轨迹对比度。监看图表按原生 DPI 栅格化，面板使用系统 Segoe UI 字体，缺失时回退到 ImGui 内置字体。

## 字体与动画

依据 [Argus 固定版本的主题](https://github.com/Ray-lea/Argus/blob/acddf326d76863180b2b4ccaf1eb55c910cc7e91/resources/theme.json)选择字体和时长。下表使用 96 DPI 逻辑像素，随窗口 DPI 调整，不打包系统字体。DirectWrite 通过 GDI 互操作绘制到物理像素，按字体度量对齐文字与图标。缺少模块时使用 GDI 回退。深色界面的文字与激活按钮使用浅蓝衍生色保证对比度。

|用途|字号|字体与字重|
|---|---|---|
|产品名与设置标题|34 / 24|Segoe UI Variable Display，中文使用微软雅黑 UI，600|
|主要操作与侧栏|15 / 14|Segoe UI Variable Text 或 Segoe UI，中文使用微软雅黑 UI，400–600|
|菜单与说明|13 / 12|正文 400，强调 500 或 600|
|时间码、帧号与数值|13 / 14|Cascadia Mono，依次回退到 Cascadia Code、Consolas|

空窗口启动时，标志、字标和操作组依次从第 0、75、120 毫秒入场，480 毫秒收束。文件参数在动画之前提交给解码器。加载图形在 167 ms 内轻移，首帧到达后用 250 ms 显示片名和播放头提示。标题与播放头跟随实际进度，动画不阻塞解码，不对画面做淡入。关闭“界面动画”或系统减少动态效果时直接呈现。悬停、播放状态与面板过渡复用 Argus 的姿态及缓动函数。

## 图标

遵照 [Ant Design 的 Agent 指南](https://ant.design/docs/react/for-agents-cn.md)和 [antd 技能](https://raw.githubusercontent.com/ant-design/ant-design-cli/main/skills/antd/SKILL.md)，查阅 CLI 的 Icon API、示例与设计规范。[图标文档](https://ant.design/components/icon-cn/)说明了独立图标包及主题命名。项目使用 Rust Win32，由官方 @ant-design/icons-svg 4.6.0 的 47 个矢量图形生成 GDI+ 路径。主播放键与置顶选中状态使用 Filled，其余以 Outlined 为主。停止方块和 Alpha 棋盘格保留行业通用形状。

标题区 11–16，菜单 15，选项分类 16，常规控制 18–20，主播放符号 24。命中区独立于图形尺寸。源码中的 assets/ant-icons.rs 已生成，用户播放和常规 Rust 构建均无需 Node。刷新资源时让 Node 可以解析 @ant-design/icons-svg@4.6.0 与 svgpath@2.6.0，再运行 node scripts/import-icons.cjs 和 cargo fmt。转换器展开相对坐标和圆弧，保留 SVG 填充规则。仅使用 CLI lint 无法验证原生绘制，仍需执行深浅两套界面测试。

菜单和子菜单原位淡入 130 ms。文字、箭头与点击位置固定。普通全屏默认静止 3 秒后收起控制栏，收起约 180 ms，唤回约 135 ms。系统关闭动画或关闭界面动画后直接显示。
