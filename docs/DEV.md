# PvPlayer 开发手册

[色彩监看校验与 Resolve 对照方法](scope-calibration.md) · [可见窗口拖动与播放测试](visible-drag.md)

在包含 Cargo.toml 的源码根目录执行命令。Windows x64 使用 PowerShell 7。工作区中唯一的开发仓库是 outputs/Mplayer，安装包内的 source 是快照。

## 2.1.9 透明 MOV 回归

- 生成独立的 3840 × 2160 透明 MOV，包含快速运动、噪点、硬切、渐变遮罩及带时间戳的 PCM 音轨。建议覆盖至少 8 秒 ProRes 4444（30 fps）、4 秒 4444 XQ（60 fps）和 12 秒 CineForm（30 fps）。用 ffprobe 确认像素格式带 Alpha。生成命令见 [样片说明](alpha-mov.md)。
- 在设备测试前设置 `PV_MV`，用英文分号分隔样片绝对路径。将 `PV_MV_CONTROL` 指向 CineForm 样片。机械盘前后对照使用同样内容、不同新目录的无缓冲副本。避免在播放器打开前预读副本。记录是否有系统缓存，不主动清空系统缓存。
- 运行 `cargo test --release --locked --offline --bin pvplayer -- high_rate_alpha_playback mov_preload_controls slow_playback_pcm_is_continuous_and_in_tune qc_patches_and_edges --ignored --test-threads=1 --nocapture`。需提供运行库及 samples/qc。设置 `PV_MV_STRICT=1` 时要求解码和显示均不丢帧、片尾恢复目标倍速，且没有一次位置更新比对应倍速的单帧时长再晚 90 ms。倍速变化时用相邻两帧中较慢的倍速计算。另保留绝对间隔超过 90 ms 的次数和最长间隔，便于比较慢放时的观感。
- 记录从打开到首帧就绪、开始连播、片尾的三个耗时。按约 10 ms 轮询隐藏窗口内的播放器，统计开播后的播放位置变化，不把预载算进连播停顿，也不把播放位置当成显示器逐帧测量。另验自动起播、预载跳过、手动暂停、定位、切换 MP4、开始拖动、停止及固定倍速。
- 做可见窗口对照时，分别记录首帧、首帧静止时间、运动后的最长帧间隔和总时间。首帧出现就跳过旧版预载，新版直接播放。用相同大小窗口和相同内容的独立副本，排除播放器控件。必须同时报告慢放和总耗时，单看最长帧间隔无法判断原速播放性能。
- 文件识别读取 MOV 的 moov 前 16 KiB，限本地固定盘、文件大小 ≥ 96 MiB、时长 1 秒到 24 小时、至少 2560 × 1440 等量像素、文件平均速率 ≥ 48 MiB/s。信息不全时走普通路径。预载进度根据媒体缓存终点与估计解码时间计算，解码队列的精确占用不可见。

## 2.1.7 机械盘与快捷键回归

- 使用发行构建和配套 libmpv、FFmpeg。将环境变量 `PV_HDD` 指向机械盘上的长 GOP、固定帧率、含同步样本表的 4K AVC Baseline MP4，建议时长超过 5 分钟。将 `PV_SSD` 指向固态盘上的短视频（小于 90 秒）。缺少测试素材的跳过结果不作为性能证据。
- 在同一机械盘上运行 `cargo test --release --locked --offline --bin pvplayer -- storage_probe storage_playback_and_drag storage_index_time --ignored --test-threads=1 --nocapture`。先核对两块盘的检测结果。模式 2 关闭优化，模式 0 自动识别。交替测量，保留各次原始结果，记录系统缓存状态。
- `storage_playback_and_drag` 播放约 2 秒后暂停，在隐藏窗口内发出 120 次鼠标移动，每次间隔约 16 ms。记录播放器可用预览或时间位置的变化次数、松手到精确定位的时间、偏差帧数和恢复播放后的缓存。这个计数不代表屏幕显示帧数。切换到固态盘短片后验证机械盘策略已撤销。
- `storage_index_time` 单独计时，从打开文件到整片关键帧预览可用。仅适用于支持此预览路径的素材，不等于打开到首帧时间。
- `cargo test --locked --offline --bin pvplayer prefs::tests::` 检查 114 个快捷键 ID 是否无遗漏、无重复，另测折叠、按名称搜索、改键、冲突交换和取消。设置 `MPLAYER_TEST_FRAMES` 指向临时输出目录，可查看默认尺寸的分组和搜索结果（820 × 610，BGRA）。

## 2.0.0 发布复核

- [开发决策、实测数据与复测命令](decision-log-2.0.0.md) · [交付标准](delivery.md) · [EXR 解释与实机复测](sequences.md)。
- 修改交付检查时，运行 `cargo test --locked --offline --bin pvplayer deliver:: -- --include-ignored --test-threads=1`。需先准备 FFmpeg、FFprobe、H.264 和透明 MOV 样片。覆盖 16 位 PNG、浮点 EXR、异常位置、模板解析、输出转义、音量读数和并排截图。
- 修改换片、质检跳转和队列处理时，复测 `ui_test::queue_bottom_wheel_and_note_safety`。隐藏窗口测试需 Windows 图形会话。Release 构建的测试程序旁边需要放置锁定的 libmpv DLL，`scripts/verify.ps1` 可自动准备。
- 发布前在干净提交上运行 `scripts/publish.ps1 -Artifacts <发布目录> -PrepareOnly`。确认压缩包内源码与 Git 逐文件一致后再上传，逐项核对 Release 资产摘要。

## 1.4.2 安装、驻留与序列识别

[从仓库构建](guide.md#从仓库构建) · [验收记录](acceptance-1.4.2.md) · [历史性能](benchmarks-history.md)

- 用 `cargo test --locked --offline --bin pvplayer -- ui_test::active_scope_tab_preserves_zoom ui_test::sidebar_wheel_targets_visible_controls ui_test::shortcut_repeats_do_not_toggle_modes --ignored --nocapture --test-threads=1` 单独复测三个窗口交互问题。
- 更新截图时设置 `PV_DOC_CLIP` 为本地片源的绝对路径，`MPLAYER_TEST_FRAMES` 为独立输出目录。确保测试程序同目录有 PvScopes.dll、着色器和 libmpv。运行下文的 hidden_window 测试，导出第 4986 和 2826 帧对应的监看视图。仅提交审阅后的界面 PNG。
- 发布时检查 `source/scripts` 下的 PowerShell、Python、CommonJS 文件路径和内容。缺少内置 FFmpeg 时，正式版不再到其他目录查找副本。
- 安装器启动卡片与桌面图标共用 `assets/PvPlayer.svg`。启动卡片只绘制打包时生成的 256 像素透明 PNG，Windows 外壳仍用多尺寸 ICO。不要在卡片中用 .NET Framework 的 DrawIcon 绘制包含 PNG 的 ICO，曾在 150% 缩放下出现彩色噪点。`--verify` 在 100%、125%、150%、175%、200%、250%、300%、400% 下复用启动绘制函数，检查背景、蓝底和白色三角形。实机复测用 `--measure-startup`，确认首屏与进入向导前图标均正常。

- 升级依据当前用户的 MSI 产品代码、产品名、发布者和版本。产品代码生成方式须与 `scripts/msi.ps1` 的 Get-PvId 一致。旧版卸载登记只接受 PvPlayer 自己的路径和卸载命令。禁止通过查找可执行文件推断安装目录。
- 在安装包所在目录运行 `& ./PvPlayer-v1.4.2-win-x64-Setup.exe --verify | Out-String`，只读检查登记、内嵌摘要和向导状态。将参数换成 `--measure-startup`，会短暂显示禁用交互的向导并自行关闭。计时起点为进程创建时间，card_ms 是准备提示绘制完成，ready_ms 是窗口内容已呈现且安装记录读取完毕。计时不覆盖进入进程前的系统检查。
- Windows 隐藏窗口驻留复测用 `PV_OPEN_FILE=1` 与 `PV_IDLE_PROBE=1` 两个环境变量。执行 `cargo test --locked --offline --bin pvplayer ui_test::hidden_window -- --ignored --nocapture --test-threads=1`。再加 `PV_IDLE_COLD=1` 复测每轮直接从托盘唤醒。测试使用独立命名对象，模拟托盘通知与 15 秒流逝，调用真实的播放器和内存计数器。日志元组依次为私有提交量、工作集（MiB）、GDI 对象、进程句柄数。测试后移除这些环境变量。
- `cargo test --locked --offline --bin pvplayer -- sequence:: lifecycle::` 覆盖序列归组、单图回退和驻留互斥。更新后的打包测试直接查询 MSI 的 InstallExecuteSequence 顺序，并解包验证版本、产品标识和安装目录读取规则。

## 1.4.1 交互与交付

- 下载回归在已有的暂存目录运行 `./scripts/integration-package.ps1 -OutDir <暂存目录> -TestTransfers`。默认仅测试合成数据。额外的 `TransferTests.exe` 位于 Cargo 构建缓存，不能随包分发。手动向它传入 `--online` 可下载一次真实正式版到独立临时目录。传入 `--resume <已核对的最新正式版安装包>` 会在测试副本上预留最后 1 MiB，检查真实 Range 响应。两种联网测试都不会启动安装程序。复测后重新计算暂存目录校验清单。
- 更新助手按行向标准输出发送 connect、progress、retry、verify 与最终结果。主进程在后台读取。每次重连单独计算速度，历史缓存字节不计入速度。按发布摘要区分部分文件，只有长度和 SHA-256 同时匹配才会生成最终文件。应用退出后下次可用「检查并下载」再次请求。

- 网络复测使用 `cargo run --locked --offline --example update_probe -- <PvPlayer-x64目录>`。它在临时目录复制更新助手，用进程独立的回环代理模拟连接后无响应及连接不可达。追加 `--online` 可在恢复默认网络后调用 GitHub，验证当前、旧版及同版本的返回值。Cargo 的 `--offline` 仅限制构建依赖解析。测试不会请求下载安装包。错误码 2 表示连接失败，3 表示超时，4 表示限流，5 表示服务端异常。版本检查不应让未完成的下载请求失去清理临时文件的机会。

- [1.4.1 说明](release-1.4.1.md)。侧栏标签使用 `Tab(Panel)`，重复选择同一标签保留当前位置。开关命令仍支持工具栏和快捷键。筛选结果与队列修订号关联。
- `ReviewGrid` 负责批注行与输入框定位，`bubble_bounds` 约束提示位置。播放器弹窗由 `src/prompt.rs` 管理。安装器和文件关联工具共享 `scripts/PlayerDialog.cs`。对已编译的 PvIntegration 传入 `--verify` 可在内存检查格式选择，不写注册表。
- 在 Windows 互动桌面上单独设置 `PV_EDGE_TEST=1`，运行 `cargo test --locked --offline --bin pvplayer ui_test::hidden_window -- --ignored --nocapture --test-threads=1`。这会短暂显示一个全屏测试窗口，并记录不同底栏位置的绘制时刻。仅在该次测量设置环境变量，常规构建请使用新的终端。
- 主仓库的回归用例均纳入 Rust 测试。工作区外层报告、调试探针和个人媒体禁止打包。交付时检查 source 下的文件与仓库清单和 SHA-256，校验 MSI 和便携包的文件内容。不要恢复或运行安全软件删除的文件。
- 打包时在启动自检前检查脚本清单。Git 工作区只允许随包附带已纳入 Git 的构建脚本，限定在 `source/scripts`，内容须与本次构建源码一致。无 Git 元数据的源码包回退为对照自身的 `scripts` 目录。该检查无法证明源码本身安全。

## 1.4.0 开发与复测

[操作说明](release-1.4.0.md) · [本机验收记录](acceptance-1.4.0.md)。时间线坐标在 `src/timeline.rs`，EQ 草稿和试听在 `src/prefs/equalizer.rs`，素材元数据在 `src/scopes/signal.rs`。原生监看布局通过 `pv_workspace_v1` 传 24 个 i32，保留原图像渲染接口。

- 保持 `cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings` 和 `cargo test --locked` 通过。用 `./scripts/release-fuzz.ps1 -Cases 4096 -Seed 1402026` 跑交互属性测试。
- 设置 `$env:PV_SOAK='1'` 后跑 `./scripts/build.ps1 -Package -Stress -ReferenceClip $sample -OutDir $out`。使用本地 4K60 ProRes 原片。发布配置在独立测试进程中验证一次完整播放、拖动、色带和监看。保留异常运行日志，禁止用平均值抵消失败样本。
- 压测交替打开 24 次 MP4 与透明 MOV，并反复切换全屏、监看、标注。记录进程专用内存和 GDI 对象。以第 6 轮预热数据为基线，后续增长上限为 256 MiB 和 64 个 GDI 对象。这是短程回归检查，长时间使用仍需观察。
- 验证亮色和暗色时把 `MPLAYER_TEST_FRAMES` 指向工作区外层的测试输出目录。测试截图、真实素材、用户配置、带有本机路径的日志均不得放进安装包。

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
