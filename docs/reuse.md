# 代码复用决策 · 2026-12-13

目标为 Windows x64 本地播放器。先完成可测的透明 MOV 路径。以下依据固定版本代码及仓库根目录许可证，未按 GitHub 星数选型。

|项目及核对入口|可复用范围|本次决定|
|---|---|---|
|[MetalMPV](https://github.com/Fan4Metal/metalmpv/tree/525084ec5af2020199518a8ed234e035e0a7862d/src/mpv) · MIT|sys.rs 解析 DLL、校验 API 和结构体。mod.rs 封装异步命令、属性、事件及生命周期|引入这两个文件及测试。用原生窗口嵌入，0.8.3 移除未使用的 OpenGL 封装，不引入 egui 整套程序。|
|[FastPlay](https://github.com/CalvinSturm/FastPlay/tree/964553f6e25f0a2c769b9a723a48fb37caae7eb2/src/app) · MIT|media_ext.rs 统一文件过滤。play_queue.rs 提供目录枚举、自然排序、去重、游标与边界测试|引入两模块和测试。扩展格式与索引选择。其独立的 FFmpeg、WASAPI、D3D11 链路与 mpv 重合。|
|[OpenPlayer](https://github.com/AreChen/OpenPlayer/blob/9c7fdd192a615cafce4039cca5de21f8312b6dc1/crates/openplayer-backend-mpv/src/lib.rs) · MIT|播放初始化、录屏预读、音轨映射|参考职责划分。依赖 libmpv2 和自身的媒体模型，避免同时维护两套绑定。|
|[flick](https://github.com/MohtashamMurshid/flick/blob/df80a347f7eb7ddb219075b9eadcf005c5dd6eff/crates/flick-core/src/playlist.rs) · MIT|独立解析和导出 M3U、PLS、XSPF，支持 CUE 等输入|第二阶段候选。需要引入 XML、编码和 URL 依赖并确定相对路径和远程条目策略。|
|[vivi](https://github.com/Loafer19/vivi/blob/675ac888cb65402797d6040f47cb2f09961d72a2/src/abloop.rs) · MIT|逐帧、A/B 点与进度条同步|参考控制逻辑。直接通过 mpv 的命令实现，避免绑定 Slint 控件。|
|[RVP](https://github.com/woffko/rvp/tree/3719cf5cb5607281ee40ba14124936a992a3367b) · GPL-3.0-or-later|接近 PotPlayer 操作习惯的 Rust 项目，分离引擎、字幕、皮肤等模块|作为交互和功能清单对照。未引入 Qt、定制 libmpv2 或 GPL 源码。|
|[mpv.net](https://github.com/mpvnet-player/mpv.net/blob/main/docs/manual.md)|Windows 快捷键、右键菜单、文件关联|交互参考，不引入代码或修改系统关联。|

## 2026-12-14 界面移植

- 直接引入 [Argus 的 icon_motion.rs](https://github.com/Ray-lea/Argus/blob/acddf326d76863180b2b4ccaf1eb55c910cc7e91/src-gpui/src/frontend/icon_motion.rs) 中独立的图标动作、姿态插值和五项测试。保留左至右映射，用原生窗口事件管理悬停与播放状态。设置齿轮旋转、上一项与下一项位移、置顶图标摆动，播放与暂停图标之间使用 Enter 动画。
- 从同次提交的 [theme.rs](https://github.com/Ray-lea/Argus/blob/acddf326d76863180b2b4ccaf1eb55c910cc7e91/src-gpui/src/frontend/theme.rs#L698-L754) 提取贝塞尔求解及四条曲线。[theme.json](https://github.com/Ray-lea/Argus/blob/acddf326d76863180b2b4ccaf1eb55c910cc7e91/resources/theme.json) 在构建时提供深色主题、强调色、文字颜色以及 167/250 ms 动画时长。设置页、标签和提示都使用这些曲线。跟随 Windows 减少动画设置，也可在 F5 中关闭。
- 原项目依赖 [GPUI Kit 及其补丁](https://github.com/Ray-lea/Argus/blob/acddf326d76863180b2b4ccaf1eb55c910cc7e91/Cargo.toml)。播放器使用原有 Win32、GDI+ 与嵌入式视频子窗口，按播放器的内容密度适配控件。未引入系统管理、采集服务、任务列表、更新器或 Argus 商标。
- 界面结构对照 [PotPlayer 菜单图示](https://www.blankom.de/assets/downloads/Encoder-4K60-HDR-Settings-Guide.pdf#page=3) 和 [快捷键参考](https://potplayer.multimediaplayer.net/tutorials/shortcuts/)。右键菜单覆盖本地播放、字幕、视频、声音、滤镜、画面比例、窗口及选项。Mplayer 保留透明背景、色彩管理和时间码专用键。未移植 PotPlayer 源码、商标、皮肤资源、直播、设备捕获或第三方滤镜管理。
- 上游许可按 [Argus 工作区声明](https://github.com/Ray-lea/Argus/blob/acddf326d76863180b2b4ccaf1eb55c910cc7e91/Cargo.toml#L10-L16) 为 AGPL-3.0-or-later。导入提交 ec8eaf3，导入前版本 3569fd4，分支 checkpoint/pre-argus。此组合构建随附应用源码与声明。没有向外部仓库推送。

## 播放内核

- 采用 [libmpv 客户端 API](https://github.com/mpv-player/mpv/blob/master/include/mpv/client.h)。直接复用解复用、解码、音画同步、字幕、缩放、变速与逐帧功能，Rust 处理状态、输入和专业审片功能。运行时单独加载 Windows DLL。
- [mpv 渲染选项](https://mpv.io/manual/stable/#options-background)支持棋盘格及纯色背景。先验证解码后像素格式，再比较同一帧不同底色的像素。只检查文件后缀或解码成功不能证明透明区域正确。
- [Apple ProRes 说明](https://support.apple.com/en-al/102207)指明 4444 和 4444 XQ 支持 Alpha。MOV 是容器。常规 H.264 MOV 同样必须正确处理。HEVC 辅助层、预乘边缘和 HDR 分列验收。
- 已引入源码的许可原文在 notices 目录。保留独立导入提交，更新时按上述 SHA 对比上游差异，重新执行测试。组合版本的许可见第三方声明。对外发布前需核对所选 [mpv 构建](https://github.com/zhongfly/mpv-winbuild) 和传递依赖的许可、源码及重建材料。
