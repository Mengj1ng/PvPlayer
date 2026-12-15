# 安装、升级与发布

## Windows

便携版需完整解压，安装版可选择本地独立文件夹，默认安装到当前用户的 LocalAppData/Programs/PvPlayer，创建桌面和开始菜单快捷方式。两者都未进行商业代码签名。发布时一并提供 ZIP 和安装 EXE 的 SHA-256。安装器的 `--verify` 参数只检查内嵌文件，不安装。升级前从右键菜单或托盘完全退出播放器，在原路径升级会保留设置。便携目录迁移时，可单独复制 pvplayer-settings.ini。建议保留旧版本到完成回归。

在 F5 → 文件关联 选择要注册的扩展名。支持快速选择视频、音频、全部或清除。每项使用独立 ProgID、打开命令和格式 ICO。操作只针对当前用户，清除仅移除匹配当前安装路径的注册项。应用后需在 [Windows 默认应用](https://learn.microsoft.com/en-us/windows/apps/develop/launch/launch-default-apps-settings) 确认使用 PvPlayer。资源管理器的媒体缩略图会覆盖文件图标，如开启缩略图，请在详细信息视图验证格式角标。移动程序后重新应用一次。在 Windows 设置的“应用和功能”或“已安装的应用”中选 PvPlayer，或运行安装目录中的 Uninstall.exe。卸载按安装清单删除程序文件，保留其它文件。可选择保留设置、进度和工作区。缓存与另存的审片批注独立管理。系统策略可能限制运行未签名脚本，请遵循本机管理要求。

## 发布流程

[GitHub CLI](https://cli.github.com/) 和 Git 使用各自的本机登录。播放器的启动检查默认关闭，开启后通过 GitHub 公开接口读取最新发行版本，使用者无需登录或安装 GitHub CLI。原有的开启状态沿用“仅提醒”。可选择“自动下载”，也可点“检查并下载”手动获取并打开目录。只接受仓库正式发布的更高版本安装器，按精确文件名、地址、文件长度和发布资产 SHA-256 检查，不运行下载的程序。文件位于 %LOCALAPPDATA%\PvPlayer\Updates。缺少摘要、预览版、同版和降级都不会触发下载。若本地同名文件校验失败，请先核对后移走该文件。GitHub Releases 按钮可直接访问发行页。

在 PowerShell 7、Rust 工具链及 [构建依赖](../README.md) 准备好后，从干净的 main 发布。先创建压力测试素材，准备一条本地 4K60 ProRes 样片。在私有仓库下无需把样片提交给 GitHub。GitHub Actions 负责格式、Clippy、测试和编译。机器相关的实片、硬件解码及色彩回读在本地完成。

~~~powershell
./scripts/publish.ps1 -ReferenceClip 'D:/素材/4K60-ProRes-HQ.mov' -Artifacts ./dist -PrepareOnly
./scripts/publish.ps1 -Artifacts ./dist
~~~

离线核验允许在干净的开发分支上执行，真正发布仍限定 main。依赖发生变化后，请先用 scripts/inventory.ps1 -Write 重新生成清单并复核。第一行在空的版本目录中构建、测试并离线核验。第二行仅使用已核验的产物。单独运行第一行并省略 `-PrepareOnly` 可以连续完成。脚本会核对版本、SHA-256、包内源码、当前登录账号、远程地址和可见性，只允许现有的 [公开仓库](https://github.com/Mengj1ng/PvPlayer)，原子推送 main 和版本标签，用 [gh release create](https://cli.github.com/manual/gh_release_create) 上传两个包及校验文件。不会强推、重写已有标签或更改仓库可见性。

发布目录禁止包含个人设置、源素材或本机日志。测试色卡、合成透明 MOV、许可与对应源码随包分发。Git 只跟踪构建材料、源码、文档与项目测试记录。
