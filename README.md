# Luma Player · 0.1.0

Windows x64 本地视频播放器，针对剪辑与动效素材提供透明背景预览。Rust 负责 Win32 窗口、队列和控制逻辑，libmpv 负责播放与渲染。当前版本是可运行的开发预览。

## 第一次播放

双击便携目录的 **LumaPlayer.exe**，保持 **libmpv-2.dll** 在同一目录。点“打开媒体文件”或拖入文件、文件夹。多选时按文件名自然排序，文件夹只读取首层。右键打开功能菜单。

试播随附的 **alpha-4444.mov**，按空格暂停。画面从左到右依次为全透明、半透明和不透明测试区。按 **G** 或点控制栏的棋盘格图标，切换棋盘格、黑、白、绿四种背景。右侧应基本保持不变。按 **I** 查看像素格式、帧率、解码方式及 Alpha 分量。

MOV 是容器。仅含不透明画面的文件切换底色后不会产生透明效果。含 Alpha 分量也可能每个像素都完全不透明。此功能在播放器内合成预览，不修改源文件，不会让窗口透出桌面。

|操作|快捷键|
|---|---|
|打开媒体、添加外挂字幕|Ctrl + O|
|暂停或继续、跳转 5 秒|空格、← / →|
|音量、静音|↑ / ↓、滚轮、M|
|上一帧、下一帧|逗号、句号|
|上一项、下一项|[、]|
|切换背景、媒体信息、播放列表|G、I、L|
|设 A 点、设 B 点、清空区间|依次按 B|
|单曲循环、选择音轨、字幕|R、A、S|
|全屏、退出面板或全屏、置顶|F 或双击、Esc、T|
|快捷键列表|F1|

控制栏提供 0.25× 至 4× 变速。默认对 MOV 和 QT 使用软件解码，其他文件请求安全的自动硬件解码。4K 以上高码率文件请关注丢帧计数。

## 兼容性与进度

[本机测试结果](docs/validation.md) · [开源调研与复用](docs/reuse.md) · [开发计划与 Git 工作流](docs/project.md) · [第三方声明](THIRD_PARTY.md)

实测覆盖 MP4、MKV、WebM、AVI、常规 MOV 和四种带 Alpha 的 MOV。暂未验证 Apple HEVC with Alpha、HDR 监看、预乘素材边缘精度或长时间高码率播放。未配置安装器、系统文件关联和自动更新。

## 从仓库构建

面向 Windows x64，推荐使用近期稳定版 Rust、Cargo、rustfmt、Clippy 和 MSVC C++ 构建工具。全新克隆还需要 7-Zip 命令行工具，或手动将匹配的 DLL 放在 vendor/libmpv 下。PowerShell 命令在项目根目录执行。

~~~powershell
./scripts/build.ps1 -Package
~~~

脚本使用 Cargo.lock，检查格式、Clippy、单元测试和 DLL，再生成 dist/LumaPlayer-x64。依赖下载位置与哈希在 scripts/runtime.ps1 中。若上游旧版构建不可用，可使用本地已验证的 DLL，或传入原始 7z 归档。

~~~powershell
./scripts/runtime.ps1 -Archive 'D:/downloads/mpv-dev.7z' -SevenZip 'C:/Program Files/7-Zip/7z.exe'
~~~

本机工作区额外提供了便携 GNU 工具链。下列第一行只对当前 PowerShell 会话生效，无需全局安装。此命令依赖当前工作区的目录结构，普通克隆按上面的标准流程构建。

~~~powershell
. ./scripts/local-env.ps1 -ToolRoot ../../work
./scripts/build.ps1 -MediaTests -Package
~~~

首次生成完整测试集需要带 ProRes、libx264、libx265、libvpx 与 libaom 编码器的 FFmpeg。当前工作区已生成样片，脚本会拒绝覆盖已有文件。

~~~powershell
./scripts/fixtures.ps1
./scripts/build.ps1 -MediaTests -Package
~~~

开发时可使用 cargo run -- "D:/素材/镜头.mov"。调试构建也会在 vendor/libmpv 中找 DLL。仅需检查源码时运行 cargo test --locked。
