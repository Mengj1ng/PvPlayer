# PvPlayer v2.0.6

关闭窗口后，即使 PvPlayer 仍在托盘运行，也可以移动或重命名之前播放的 PNG、EXR 序列文件夹。保留原有的后台快速启动设置。

升级时请先完全退出旧版，避免旧进程继续占用目录。

<details>
<summary>复现与回归验证</summary>

Windows 会保留进程工作目录的句柄。旧版从素材目录启动时，停止解码后每一帧均可独占打开，但移动目录仍返回错误 32。现在先解析启动参数中的相对路径，再将工作目录切换到程序目录。序列索引、图片浏览和渲染监测在任务失效时也会停止扫描。

在项目根目录运行 `cargo test --bin pvplayer resident_releases_sequence_directory -- --ignored --nocapture`。该项需要 Windows、libmpv 和本地 sequence 样片。在独立进程里使用临时副本，覆盖播放 PNG 后关窗、从托盘唤醒播放 EXR 后关窗，以及索引期间立即关窗。每次均在进程继续运行时检查各帧能否独占打开、整目录能否移走及移回。

视频回归测试覆盖 H.264 MP4、H.264 MOV、4K HEVC MOV 和带透明通道的 ProRes MOV。播放中关窗、暂停后关窗和切换素材后，均能移走原文件。运行 `cargo test --bin pvplayer resident_releases_video_files -- --ignored --nocapture` 可复测。准备好压力测试样片后，将环境变量 `PV_MOVE_4K` 设为 `1` 即可加入 1080p 和 4K 样片。

</details>
