# 在 PvPlayer 中检查渲染序列

打开或拖入一张编号图片，例如 `shot.1001.exr`。默认从同组首帧播放，不要求编号从零开始。导入文件夹或同时选中多帧时，每组只保留一个队列项。分组采用同目录、相同前缀、后缀与编号位数，取扩展名前最后一串数字。不同相机、版本和图层请用独立目录或不同前缀。关闭「自动识别序列」可逐张打开。

![图像序列偏好](sequence.png)

[English](sequence-en.png) · [日本語](sequence-ja.png) · [한국어](sequence-ko.png)

## 与 AE 匹配

1. 在 F5 → 图像序列设置实际帧率。默认 24 fps，支持 23.976、24、25、29.97、30、48、50、59.94、60 和 120。缺帧默认沿用上一张，保留时长。可以跳过或报错。跳过会缩短总时长。保持模式累计空缺超过一万张会提示改用跳过。每组最多索引 50 万张实图。
2. 先对齐输入传递函数与原色。自动模式把 EXR 解释为线性 Rec.709 原色，把 PNG 解释为 sRGB。可为已烘焙显示变换的 EXR 选择 sRGB，或为存储线性数值的 PNG 选择线性。自动判断不读取 AE 工程，也不检测渲染器的 OCIO 视图。
3. 对齐透明方式。默认 EXR 为黑底预乘，PNG 为直通。产生黑白边时先核对 AE 项目中「解释素材」的 Alpha 方式，然后核对合成空间。自动设置下，线性素材在显示转换前合成。Shift+G 切换底色，F8 → 通道与取样检查 Alpha 灰度或仅 RGB。预乘文件若已经丢失完全透明处的颜色，无法恢复。
4. 标准对照使用 SDR sRGB 输出，关闭其他监看 LUT 和图像调节。同帧、相同尺寸、相同底色对比黑、白、中灰和半透明边缘。X 取样是预览读数，不能作 32 位浮点原始像素检查。缩略图仅作定位。
5. 若 AE 使用 ACEScg、AgX、Filmic、自定义显示变换、其他广色域原色、特殊 ICC 校正或非黑色预乘底，先在 AE 中输出已套用一致变换的对照序列。当前版本未内置完整 OCIO 管线，也不支持深度 EXR、逐层 AOV 选择或自动读取 AE 工作空间。HDR 超白的浮点数据在 SDR 显示时可能裁切。不能凭扩展名保证和 AE 逐像素一致。参阅 [Adobe 色彩管理](https://helpx.adobe.com/after-effects/desktop/adjust-colors/color-management/color-management.html)和 [OCIO 与 ACES](https://helpx.adobe.com/after-effects/desktop/adjust-colors/opencolorio-and-aces-color-management/opencolorio-aces-color-management.html)。

## 实现与速度

参考 [tlRender 的播放缓存](https://github.com/grizzlypeak3d/tlRender/blob/main/lib/tlRender/Timeline/Player.cpp)，复用现有 [mpv 多图解复用器](https://github.com/mpv-player/mpv/blob/master/demux/demux_mf.c)与 [FFmpeg EXR 解码器](https://github.com/FFmpeg/FFmpeg/blob/master/libavcodec/exr.c)。后台扫描目录，只写文件清单和线性合成着色器，不生成整段中间视频。正常切换和停止时删除临时文件。每次导入时固定索引，渲染仍在写入时请待落盘后 Ctrl+Y 重新打开。

仅图片序列启用独立的四线程解码和最多 4 帧、192 MiB 的异步视频队列。压缩输入向前预读目标为 3 秒，容量可选 96、256、512、1024 MiB，回看另给一半。上限不包括 GPU 纹理和解码器内部缓冲。长片从本地 SSD 播放，避免从网络盘或未同步的云文件测试吞吐。视频继续使用现有并行策略。

本机实测范围见[验收记录](validation-0.8.md)。普通 RGB(A) 以外的 EXR 通道命名、压缩方式和跨帧尺寸变化需另测。生成参考图可执行 `./scripts/sequence-fixtures.ps1 -Ffmpeg <ffmpeg.exe>`。另用 `./scripts/sequence-bench.ps1 -Ffmpeg <ffmpeg.exe>` 创建 3 组各 72 帧的动态样本。生成器拒绝覆盖已有素材。运行原生隐藏窗口测试会自动检测这两个目录。
