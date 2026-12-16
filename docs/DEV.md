# PvPlayer 开发手册

[色彩监看校验与 Resolve 对照方法](scope-calibration.md) · [可见窗口拖动与播放测试](visible-drag.md)

在包含 Cargo.toml 的源码根目录执行命令。Windows x64 使用 PowerShell 7。工作区中唯一的开发仓库是 outputs/Mplayer，安装包内的 source 是快照。

## 常用入口

| 任务 | 代码 | 资料 |
|---|---|---|
| 排期、模块分工、变更 | src/main.rs、src/session.rs | [项目看板](project.md) · [变更记录](../CHANGELOG.md) |
| 播放、拖动、A/B | src/quick.rs、src/compare.rs、src/preview.rs | [回归条件](regression.md) · [格式记录](formats-0.9.0.md) |
| 审片、批注、质检 | src/notes.rs、src/ink.rs、src/report.rs、src/review.css、src/review_tools.rs、src/input.rs | [审片](studio.md) · [1.3 标注与交付](release-1.3.0.md) · [1.2 实测与复现](release-1.2.0.md) · [工具窗口](tools.md) |
| 序列、监看、色彩 | src/layers.rs、src/scopes.rs、native/ | [序列](sequences.md) · [监看](scopes.md) |
| 布局、图标、动效 | src/view.rs、src/draw.rs、src/prefs.rs | [设计规范](identity.md) · [动效审核](motion-audit.md) |
| 构建、安装、分发 | scripts/build.ps1、Setup.cs、msi.ps1 | [发布流程](publishing.md) · [启动修复](release-1.1.1.md) · [依赖声明](../THIRD_PARTY.md) |

## 本机开发

~~~powershell
. ./scripts/local-env.ps1 -ToolRoot ../../work
cargo check --locked --offline --all-targets
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
~~~

便携工具链读取 work/kit-home/config.toml，离线依赖指向 work/kit-vendor。迁移路径后检查配置中的绝对目录。普通 Git 克隆请按 [README](../README.md) 配置 Rust 与运行库，省略本机工具链和离线参数。首次生成媒体测试片还需带编码器的 FFmpeg。

## 回归与提交

- 单个问题保留复现条件、旧版与候选版、通过阈值、样本数和限制。属性测试的最小失败样例放入 proptest-regressions，原始日志和素材留在工作区外层。
- 本机媒体回归使用 scripts/verify.ps1，带 -Stress 和 -ReferenceClip。拖动用 scripts/scrub.ps1 分别跑冷启动和预热。记录命中率、松手定位耗时及帧误差，勿把消息处理耗时算成画面延迟。
- 发行前核对正式 EXE 的导入表和实际启动。运行 ./scripts/test-startup.ps1 -Exe <完整播放器路径> -Launch 时，播放器旁应有 libmpv-2.dll。打包脚本自动执行此项。
- 每个版本更新 CHANGELOG.md、docs/release-X.Y.Z.md 和依赖清单。validation-*.md 保存历史验收，带版本号的图表和 CSV 沿用旧链接。通用说明只在对应主题文档维护，入口表链接到它。不要把本机路径写入公开文档。
- 本机验收和上传分开。scripts/publish.ps1 的 -PrepareOnly 只做离线准备或核验，去掉后会推送并发布。

## 缓存维护

~~~powershell
./scripts/clean-build.ps1 -Workspace
./scripts/clean-build.ps1 -Workspace -Days 14 -Apply -WhatIf
./scripts/clean-build.ps1 -Workspace -Days 14 -Apply
~~~

默认仅预览。上例以 14 天为可调的保留期，按每个编译配置内最近的写入时间判断。-Workspace 只处理本机 work/target 和 work/kit-target，省略后只处理仓库下的 target。停止构建后再执行清理。工具只删除带 Cargo 标记的编译中间目录，保留顶层可执行文件、样片、工具链、依赖、配置和发行包。下次编译会重建所需文件。
