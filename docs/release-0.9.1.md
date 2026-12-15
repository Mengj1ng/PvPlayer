# PvPlayer v0.9.1 · 看清暗部和色偏，安装路径可粘贴

- **放大看清暗部细节**　亮度波形和 RGB 分量图跟着窗口大小重新绘制，放大后细线更清楚。
- **分开看红、绿、蓝**　三行直方图用连续曲线显示，鼠标移上去还能查到每个亮度值对应的像素数。
- **更容易看出偏色**　矢量图和色度图默认去掉点云白边，颜色集中在哪个方向更好辨认。
- **安装时能直接粘贴路径**　用 Windows 自带的文件夹窗口选目录，选中已有的 PvPlayer 文件夹也不会多套一层。

**Windows x64**　[下载安装包](https://github.com/Mengj1ng/PvPlayer/releases/download/v0.9.1/PvPlayer-v0.9.1-win-x64-Setup.exe)　·　[下载便携版](https://github.com/Mengj1ng/PvPlayer/releases/download/v0.9.1/PvPlayer-v0.9.1-win-x64.zip)　·　[校验文件](https://github.com/Mengj1ng/PvPlayer/releases/download/v0.9.1/PvPlayer-v0.9.1-win-x64-SHA256.txt)

本版已包含 FFmpeg 和 ffprobe。Windows 10 和 11 的默认播放器需在系统设置里确认。升级前请先从托盘退出播放器。安装包和便携版均未签名，下载后可核对 SHA-256。

<details>
<summary><strong>查看操作方法、实测数据和已知限制</strong></summary>

### 看清暗部、色偏和通道峰值

基础视图保留灰蓝刻度。四分屏与单图共享同一帧的统计。亮度波形和 RGB 分量图按窗口物理像素绘制，矢量图标出 75% 色条目标。直方图按红、绿、蓝三行连续填色。单个尖峰在曲线上会略宽，悬停可查原始计数。

<p><img width="48%" alt="基础四分屏" src="https://raw.githubusercontent.com/Mengj1ng/PvPlayer/v0.9.1/docs/basic-0.9.1.png"> <img width="48%" alt="分通道直方图" src="https://raw.githubusercontent.com/Mengj1ng/PvPlayer/v0.9.1/docs/histogram-0.9.1.png"></p>

HDRScopes 的矢量图和 CIE 色度图使用 1024 × 1024 的累积网格，默认关闭白色包络和探针圈。标准 SDR 输出下，RGB 波形直接按回读码值统计，8 位使用 256 档，高位深使用 1024 档。亮度波形保留混合通道的细分结果。修正了 BT.1886 下 75% 红色的 8 位读数从 191 变成 188 的问题。HDR 亮度仍用尼特显示。

### 测量结果

用 640 × 360 固定色块输入 D3D11 渲染器，输出 1200 × 800 四分屏，缩放 100%。下表是最终渲染图与理论位置的距离，单位为屏幕像素。横纵轴位置按绘图区边界换算。二维图测量目标附近主色最强的像素到计算坐标的欧氏距离。

|检查项|输入|最大偏差|
|---|---|---:|
|中性波形|8 位灰阶 0、16、64、127、180、235、255|1.00 px|
|RGB 波形|16 位容器中的 75% 红、绿、蓝|0.50 px|
|三行直方图峰位|逐通道测半高附近的峰中心|0.50 px|
|矢量图|按 BT.709 矩阵计算 Cb、Cr|0.90 px|
|CIE 1931 xy|Rec.709 三原色色度坐标|1.61 px|

Rust 基础视图另测了 0–1023 所有中性码值。模拟 16 位回读后，Rec.709 与 Rec.2020 两种矩阵均落回各自的原码档。上述渲染测试和播放器回归合计 105 项通过。测试函数为 `neutral_ramp_preserves_every_code_and_achromatic_center` 与 `display_code_axis_matches_sdr_patches`，后者要求 Windows D3D11、PvScopes.dll、配套着色器和启用忽略的测试。

参考 [DaVinci Resolve 的示波器说明](https://www.blackmagicdesign.com/products/davinciresolve/color) 安排曲线与通道。这里测的是播放器输出的图表定位精度。实际素材会经过缩放、色彩变换及回读。播放中可能抽样，核对细节建议暂停或选择精细模式。尚未完成同一帧、同一色彩管理设置下与 Resolve 的逐点比对，也没有测量显示器发光色准。

### 安装、卸载与操作反馈

安装位置使用 Windows 原生文件夹窗口，支持地址栏粘贴。取消后保留原路径，选中已有的 PvPlayer 目录时不会再套一层。左侧图形连续过渡，右侧标题、选项、路径和按钮都有反馈。菜单、设置和播放器按钮支持中途改变悬停方向。关闭系统动画可减少动态效果。

![安装向导](https://raw.githubusercontent.com/Mengj1ng/PvPlayer/v0.9.1/docs/setup-0.9.1.png)

在同一台机器上用 `scripts/test-flow.ps1` 切换页面并快速返回。跳过前 500 毫秒后，去掉额外限帧使左侧图形的平均重绘次数从每秒 44.52 次升至 85.84 次，间隔 P95 从 26.33 毫秒降到 13.51 毫秒。该指标记录 WPF 绘制回调，不能保证每块屏幕实际呈现 60 帧。

第三方许可审计仍在进行，许可条款保持不变。

</details>
