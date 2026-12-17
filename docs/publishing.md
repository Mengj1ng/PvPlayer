# 安装、升级与发布

## Windows

当前提供 Windows x64 的安装向导、独立 MSI 及便携 ZIP。均未签名。先核对发行页的 SHA-256，再从托盘完全退出旧版。使用向导可选择安装位置，默认目录为当前用户的 LocalAppData/Programs/PvPlayer。1.0.0 安装版请通过向导在原目录升级，以便核对旧版卸载项。独立 MSI 面向部署，默认安装 Player 功能。需要更改位置请优先使用向导。安装后从系统「已安装的应用」卸载。个人设置和自行导出的报告不属于 MSI 载荷。

便携版需完整解压到可写目录。使用 F5 → 文件关联分别选择视频、声音、PNG 和 EXR。关联仅向当前用户注册打开方式和格式图标，仍须在 [Windows 默认应用](https://learn.microsoft.com/en-us/windows/apps/develop/launch/launch-default-apps-settings) 中确认默认值。便携版移动或删除前，请先清除由它注册的关联。

向导在用户确认后将内嵌 MSI 写入 %LOCALAPPDATA%\PvPlayer\Packages 并校验 SHA-256，随后交给 Windows Installer。此目录还保留安装日志和维护安装所需的包。安装器、更新检查和格式管理均使用预编译程序。source 中保留用于重建的开发脚本。<code>--verify</code> 校验向导载荷及界面，不执行安装。打包时还会解包 MSI，比对每个文件的 SHA-256 和可选格式表。验证范围不包括真实用户环境安装、跨版本回滚与卸载。

如果终端拦截运行，请由管理员核对告警时间、文件摘要、处置和进程链。详见 [Cortex XDR 的调查说明](https://docs-cortex.paloaltonetworks.com/r/Cortex-XDR/Cortex-XDR-5.x-Documentation/Investigate-an-issue-using-Cortex-Response-and-Remediation-playbooks)。现有信息无法确认原始告警命中的具体规则。

## 发布流程

GitHub Release 标题只用版本标签（如 `v1.4.3`），功能介绍和变更写在发布正文。发版时同步核对 [中文主页](../README.md) 与 [英文主页](../README.en.md) 的下载链接、图表和折叠更新说明。

完整打包需要 .NET Framework 4.x 及 [WiX 3.14.1](https://github.com/wixtoolset/wix3/releases/tag/wix3141rtm) 的 candle、light、dark。设置环境变量 PV_WIX 指向工具目录。构建时使用的 wix314-binaries.zip 的 SHA-256 为 6AC824E1642D6F7277D0ED7EA09411A508F6116BA6FAE0AA5F2C7DAA2FF43D31。

[GitHub CLI](https://cli.github.com/) 和 Git 使用各自的本机登录。播放器的启动检查默认关闭，开启后通过 GitHub 公开接口读取最新发行版本，使用者无需登录或安装 GitHub CLI。原有的开启状态沿用“仅提醒”。可选择“自动下载”，也可点“检查并下载”手动获取并打开目录。只接受仓库正式发布的更高版本安装器，按精确文件名、地址、文件长度和发布资产 SHA-256 检查，不运行下载的程序。文件位于 %LOCALAPPDATA%\PvPlayer\Updates。缺少摘要、预览版、同版和降级都不会触发下载。若本地同名文件校验失败，请先核对后移走该文件。GitHub Releases 按钮可直接访问发行页。

在 PowerShell 7、Rust 工具链及 [构建依赖](guide.md#从仓库构建) 准备好后，从干净的 main 发布。先创建压力测试素材，准备一条本地 4K60 ProRes 样片。在私有仓库下无需把样片提交给 GitHub。GitHub Actions 负责格式、Clippy、测试和编译。机器相关的实片、硬件解码及色彩回读在本地完成。

~~~powershell
./scripts/publish.ps1 -ReferenceClip 'D:/素材/4K60-ProRes-HQ.mov' -Artifacts ./dist -PrepareOnly
./scripts/publish.ps1 -Artifacts ./dist
~~~

离线核验允许在干净的开发分支上执行，真正发布仍限定 main。依赖发生变化后，请先用 scripts/inventory.ps1 -Write 重新生成清单并复核。第一行在空的版本目录中构建、测试并离线核验。第二行仅使用已核验的产物。单独运行第一行并省略 `-PrepareOnly` 可以连续完成。脚本会核对版本、SHA-256、包内源码、当前登录账号、远程地址和可见性，只允许现有的 [公开仓库](https://github.com/Mengj1ng/PvPlayer)，原子推送 main 和版本标签，用 [gh release create](https://cli.github.com/manual/gh_release_create) 上传三个包及校验文件。不会强推、重写已有标签或更改仓库可见性。

发布目录禁止包含个人设置、源素材或本机日志。测试色卡、合成透明 MOV、许可与对应源码随包分发。Git 只跟踪构建材料、源码、文档与项目测试记录。
