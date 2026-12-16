# 第三方代码与运行组件

此工作区中的构建用于本地开发与验证。PvPlayer 1.1.1 含 Argus 改编代码，Rust 主程序按 GNU Affero General Public License 第 3 版或更高版本提供，不提供担保。上游组件保留原有许可。用户可在该许可条款下复制、修改及再分发组合应用。许可全文随附，便携目录的 source 包含对应播放器源码与构建材料。

|组件|来源及改动|声明|
|---|---|---|
|GPUI Kit|构建工具使用 [gpui-kit 1.0.0](https://github.com/longbridge/gpui-kit/tree/v1.0.0) 提取原生尺寸和图标。Kit 的组件运行时不随播放器加载。|[Apache-2.0](notices/Apache-2.0.txt)|
|Lucide|[GPUI Kit Assets 1.0.0](https://crates.io/crates/gpui-kit-assets/1.0.0) 中的 Lucide 1.43.0。基于 48 个源符号，保留部分原轮廓，并在 scripts/solid-icons.cjs 中改绘实心版本，转换成原生填充路径。|[随包许可](notices/Lucide.txt)|
|Ant Design Icons（历史资源，0.8.3 移除未加载的代码，保留许可）|[官方 SVG 源码 7f2516a](https://github.com/ant-design/ant-design-icons/tree/7f2516ac91226d2b41f93b35cb5197c8d94f7189/packages/icons-svg)，@ant-design/icons-svg 4.6.0。提取 47 个 SVG，规范化为三次贝塞尔路径，保留主题和填充规则。|[MIT](notices/AntDesignIcons-MIT.txt)|
|FFmpeg 和 ffprobe 独立命令行工具|[Windows x64 LGPL 8.1 发行包](https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/tag/autobuild-2026-12-15-12-47) 内未修改的 n8.1.4-24-ge1b5b997de。用于分析、检索和导出。[上游源码](https://github.com/FFmpeg/FFmpeg/tree/e1b5b997de) · [构建脚本](https://github.com/FFmpeg-Builds/FFmpeg-Builds) · [固定版本与散列](scripts/ffmpeg.ps1)。|发行包原附 FFmpeg-LICENSE.txt，LGPL v3，运行 ffmpeg -buildconf 查看配置。|
|Argus contributors|[acddf326](https://github.com/Ray-lea/Argus/tree/acddf326d76863180b2b4ccaf1eb55c910cc7e91)，2026-12-14 提取 Rust 图标动作与缓动函数和测试，移除 GPUI 状态及 RTL 依赖，读取原始主题文件。详见 [移植记录](docs/reuse.md)。|[AGPL-3.0-or-later](notices/Argus-AGPL-3.0.txt)|
|MetalMPV|[525084e](https://github.com/Fan4Metal/metalmpv/tree/525084ec5af2020199518a8ed234e035e0a7862d/src/mpv)，src/mpv 目录。日志宏改为标准错误输出，接入本地宽字符串转换。|[MIT](notices/MetalMPV-MIT.txt)|
|FastPlay|[964553f](https://github.com/CalvinSturm/FastPlay/tree/964553f6e25f0a2c769b9a723a48fb37caae7eb2/src/app)，src/app 中的 play_queue 和 media_ext。扩展选择索引、媒体与字幕格式及测试。|[MIT](notices/FastPlay-MIT.txt)|
|zune-jpeg 0.5.15 与 zune-core 0.5.3|[zune-image](https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg) 用于解码拖动预览。|[MIT 许可](notices/Rust-dependencies.txt)|
|exr 1.74.2 与 Rust 依赖|[exrs](https://github.com/johannesvollmer/exrs) 读取 EXR。proptest 只用于测试。版本和校验值在 Cargo.lock 中。|[Rust 依赖声明](notices/Rust-dependencies.txt)|
|windows-sys 0.61.2、windows-link 0.2.1|[Microsoft windows-rs](https://github.com/microsoft/windows-rs)，版本和哈希见 Cargo.lock。|[MIT](notices/windows-rs-MIT.txt)|
|Shadetail / HDRScopes|[v1.0.7](https://github.com/Shadetail/HDRScopes/tree/v1.0.7)，2026-12-14 接入原版 D3D11 计算、探针、绘图与控件。保留独立的 PvScopes.dll。移除桌面采集、更新检查和独立窗口，接入视频输入，调整小尺寸采样、布局与 DPI 字体，运行时使用 Windows 系统字体。详见仓库 native/README.md。|[GPLv3](notices/HDRScopes-GPL-3.0.txt)|
|Dear ImGui、SKIV|随 HDRScopes 的 ImGui 1.90.6 和 imstb 文件，SKIV 颜色转换归属保留在 shaders/colorspaces.hlsli。|[ImGui MIT](notices/ImGui-MIT.txt) · [上游声明](notices/HDRScopes.md)|
|COOLJAPAN OU / OxiMedia|[oximedia-scopes](https://github.com/cool-japan/oximedia/tree/main/crates/oximedia-scopes) 的 overlay、preview_downsample 片段用于 Rust 基础视图。src/oxi.rs 给出 blob ID 和改动。|[Apache 2.0](notices/OxiMedia-Apache-2.0.txt)|
|LLVM 工具链|[llvm-mingw 20261202](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261202) 构建 C++ 模块，链接静态 C++ 运行库。|[LLVM 许可](notices/LLVM.txt)|
|libmpv-2.dll|[zhongfly Windows x64 LGPL 构建](https://github.com/zhongfly/mpv-winbuild/releases/tag/2026-12-13-55de5f1627)，使用未修改的独立 DLL。[mpv 对应源码](https://github.com/mpv-player/mpv/tree/55de5f1627) · [构建工程](https://github.com/zhongfly/mpv-winbuild)|[Copyright](notices/mpv-Copyright.txt) · [LGPL](notices/mpv-LGPL.txt)|
|FFmpeg|[同次构建标记的 FFmpeg 源码](https://github.com/FFmpeg/FFmpeg/tree/e061d2c01)。生成测试片的本机 FFmpeg 命令行程序未打包。|[许可说明](notices/FFmpeg-License.md) · [LGPL 2.1](notices/LGPL-2.1.txt)|

运行时归档名和两个 SHA-256 固定在 scripts/runtime.ps1。开发版可自行替换同架构且兼容 API 的 libmpv-2.dll。构建脚本只接受已锁定的版本，升级时需更新哈希并重新验收。

[Windows x64 Cargo 依赖清单](docs/dependencies-1.1.1.csv) 按 Cargo.lock 记录第三方包的版本、校验值和许可表达式，含测试和构建依赖。运行 scripts/inventory.ps1 可从本地依赖缓存复核，随包 notices/Cargo-licenses.txt 汇总各包根目录自带的声明。pulp-wasm-simd-flag 和 zune-inflate 未附独立根目录许可文件，列为待复核项。脚本 scripts/ocio-view.py 调用用户自行安装的 OpenColorIO，未打包其二进制文件。

发布检查尚未完成。构建名中的 LGPL 标记不能代替审计。公开分发前，核对 DLL 的完整构建参数、第三方静态依赖和许可清单，准备对应源码和重建材料，复查解码器与发行地区要求。
