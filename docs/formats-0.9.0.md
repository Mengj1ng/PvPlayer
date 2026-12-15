# PvPlayer 0.9.0 格式检查

打开对话框、播放列表和格式图标由 [同一张清单](../src/app/media_ext.rs) 生成。64 个媒体扩展名和 9 个图像序列扩展名可选。扩展名只表示允许打开，能否解码还取决于容器、轨道、数据完整性和加密状态。

|用途|扩展名|验证范围|
|---|---|---|
|常用交付和中间片|mp4 mov mkv avi webm wmv flv m4v mxf qt f4v 3gp 3g2 asf divx dv rm rmvb ogv ogm|覆盖 H.264、HEVC、ProRes、带 Alpha 的 ProRes 4444、DNxHR、CineForm、FFV1、MJPEG、WMV2 等样片。老容器和特殊私有编码需逐片验证。|
|广播和光盘|ts m2ts mts m2t trp tod vob vro mod mpg mpeg m2p|实测 H.264 TS、H.264/AAC TS、HEVC/AC-3 M2TS、MPEG-2/MP2 TS、多节目 TS、MPEG-2 MPG。|
|裸码流与分片|m1v m2v mpv mpv2 h264 h265 hevc av1 ivf m4s|新增入口。裸流可能没有可靠时长或索引。缺少初始化段的 M4S 无法保证独立播放。|
|音频|mp3 flac wav ogg aac m4a opus mka wma aiff alac ac3 eac3 dts ape aif m4b oga caf wv amr mp2|以本机输出设备及音轨能力为准。直通、独占和多声道需要匹配设备。|
|图像序列|png exr tif tiff dpx tga jpg jpeg bmp|PNG 8/16 位、EXR Half/Float 和多通道样片有专项回归。无 Deep EXR。序列图片不自动关联。|

## TS 能打开但黑屏或无声

打开视频菜单的「选择图像」查看节目。多节目样片同时包含两个音视频节目，切换后检查视频格式和 48 kHz 音频解码参数。发生解码错误时只自动尝试一次软件兼容路径。遇到黑画面、无声但内核没报错，可手动选「TS 兼容模式 · 重新扫描」，再检查音轨、静音和输出设备。不会把静音或正常纯黑镜头当作播放失败。

复测样本由 [transport.ps1](../scripts/transport.ps1) 生成，断言在 [playback.rs](../tests/playback.rs)。测试使用空音频输出，只证明解出了音轨。尚未取得用户原始故障片。

## 尚未覆盖

- 没有面向 R3D、BRAW、ARRIRAW、Cinema RAW Light 等相机 RAW 的专用 SDK 工作流。
- 未实现受 DRM 保护的流媒体、加密蓝光导航、HLS/DASH 清单管理、AAF/EDL 工程或 DCP 资产包导入。
- 未对 64 个扩展名遍历所有音视频编码组合。缺包、损坏索引和不连续时间戳仍需要实际文件复现。
