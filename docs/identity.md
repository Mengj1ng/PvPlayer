# Mplayer 视觉规范

[浅色首页](ui.png) · [深色首页](ui-dark.png) · [外观设置](appearance.png) · [右键菜单](menus.png) · [视频设置](preferences.png)

## 标志与窗口

标志将前倾的小写 m 与播放三角的负形合并，左侧用薄荷绿，右侧用蓝紫色。无阴影或外轮廓。保持 2∶1 的图形比例，外侧留白至少为图形高度的四分之一。桌面图标采用 #F8F9FF 圆角底板，底板之外透明，辅色加深至 #18D8A2，适配小尺寸。主窗口、标题区、选项窗口与启动图标使用同一组路径。

矢量母版为仓库的 assets/Mplayer.svg，桌面资源为 assets/Mplayer.ico。便携版内母版在 source/assets。运行 scripts/export-icon.ps1 可重新生成 16、20、24、32、40、48、64、96、128 和 256 像素图标。图标组和产品版本嵌入 EXE。[Windows 资源头](https://learn.microsoft.com/en-us/windows/win32/menurc/resourceheader)和 [PE 资源目录](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format)定义对应结构。

按钮与选项卡用连续切线的三次贝塞尔段过渡到直边。选中和悬停状态由填充色区分。顶层窗口外角请求系统合成器处理，旧版 Windows 可能保留系统默认形状。菜单使用无系统边框的独立弹层。系统文件选择器由 Windows 管理。

|用途|浅色|深色|
|---|---|---|
|背景|#F5F6F9|#101115|
|控制栏|#FFFFFF|#18191E|
|主要文字|#18192A|#F4F5FF|
|次要文字|#606478|#A6ABC1|
|交互强调|#484BDF|#AAB5FF|
|标志主色|#484BFA|#8C90FF|
|标志辅色|#34E5B0|#52E8C1|

F5 → 基本 → 外观可选系统、浅色、深色。默认读取 Windows 应用颜色设置。颜色切换仅作用于界面，不向视频层写入新的 ICC、伽马、HDR 或 Alpha 参数。

## 字体与动画

依据 [Argus 固定版本的主题](https://github.com/Ray-lea/Argus/blob/acddf326d76863180b2b4ccaf1eb55c910cc7e91/resources/theme.json)选择字体和时长。下表使用 96 DPI 逻辑像素，随窗口 DPI 调整，不打包系统字体。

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

## 标志探索提示词

内置 imagegen 生成概念参考，最终 SVG 按标志方案手工重绘，ICO 从 SVG 导出。

~~~text
Logo-brand exploration for Mplayer, a professional video player. Design a single clean flat geometric app mark with the silhouette of a soft lowercase m leaning forward, its second arch seamlessly ending in a small right-facing rounded play triangle made of negative space. A bold flowing cut-paper ribbon with pill terminals, with a small section in cool mint and a larger saturated electric periwinkle-blue section, optically balanced, instantly legible even at 16 px. Confident playful futuristic minimalism. One symbol centered on a plain white square sheet with air around the mark. Solid flat colors, no gradients, no outlines, no shading, no 3D, no texture, no background shape, no shadow, no lettering or words, no extra objects.
~~~
