# 第三方代码与运行组件

此工作区中的构建用于本地开发与验证。主项目未选定对外发布许可证。上游代码保留原有许可。

|组件|来源及改动|声明|
|---|---|---|
|MetalMPV|[525084e](https://github.com/Fan4Metal/metalmpv/tree/525084ec5af2020199518a8ed234e035e0a7862d/src/mpv)，src/mpv 目录。日志宏改为标准错误输出，接入本地宽字符串转换。|[MIT](notices/MetalMPV-MIT.txt)|
|FastPlay|[964553f](https://github.com/CalvinSturm/FastPlay/tree/964553f6e25f0a2c769b9a723a48fb37caae7eb2/src/app)，src/app 中的 play_queue 和 media_ext。扩展选择索引、媒体与字幕格式及测试。|[MIT](notices/FastPlay-MIT.txt)|
|windows-sys 0.61.2、windows-link 0.2.1|[Microsoft windows-rs](https://github.com/microsoft/windows-rs)，版本和哈希见 Cargo.lock。|[MIT](notices/windows-rs-MIT.txt)|
|libmpv-2.dll|[zhongfly Windows x64 LGPL 构建](https://github.com/zhongfly/mpv-winbuild/releases/tag/2026-12-13-55de5f1627)，使用未修改的独立 DLL。[mpv 对应源码](https://github.com/mpv-player/mpv/tree/55de5f1627) · [构建工程](https://github.com/zhongfly/mpv-winbuild)|[Copyright](notices/mpv-Copyright.txt) · [LGPL](notices/mpv-LGPL.txt)|
|FFmpeg|[同次构建标记的 FFmpeg 源码](https://github.com/FFmpeg/FFmpeg/tree/e061d2c01)。生成测试片的本机 FFmpeg 命令行程序未打包。|[许可说明](notices/FFmpeg-License.md) · [LGPL 2.1](notices/LGPL-2.1.txt)|

运行时归档名和两个 SHA-256 固定在 scripts/runtime.ps1。开发版可自行替换同架构且兼容 API 的 libmpv-2.dll。构建脚本只接受已锁定的版本，升级时需更新哈希并重新验收。

发布检查尚未完成。构建名中的 LGPL 标记不能代替审计。公开分发前，核对 DLL 的完整构建参数、第三方静态依赖和许可清单，准备对应源码和重建材料，复查解码器与发行地区要求。
