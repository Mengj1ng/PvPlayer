# 在 PvPlayer 中检查渲染序列

## 检查 PIZ 深度通道

单通道 32 位浮点 PIZ 的 Y 和多通道中的 Z、Depth.Z 可以直接预览。某些渲染器会把背景深度写为正无穷，播放器在显示时将其映射到远端。连续缺失的深度样本优先用同列上下的有效样本插值，只有一侧有效时沿用该侧。整列无有效值时使用远端。真实零值保留，原片和浮点取样仍保留原始值。显示补偿无法还原渲染时已丢失的数据。

## 浏览单张图片

单张 PNG、JPG、JPEG 和其他支持的静态图片使用图片底栏。按 **↑** 看上一张，按 **↓** 看下一张，也可以点底栏的切图按钮。第一次切图时，播放器在后台按文件名自然排序，只列出当前目录中的图片。比如「图 2」排在「图 10」前面。到达首尾时停在当前图片。底栏显示图片尺寸，建立索引后还显示当前位置与总数。

切图时按单张打开，不会把整个目录加入播放列表。多选文件打开时，保留原列表并追加实际浏览过的新图片。目录内容变动后，按 **Ctrl+Y** 重新打开当前文件。直接打开真正的序列帧时，播放器保留时间线和帧率设置，上下键照常控制音量。若要逐张查看连续编号的照片，可以在 F5 → 图像序列中关闭「自动识别序列」。

## 打开序列帧

打开或拖入一张编号图片，例如 `shot.1001.exr`。默认从同组首帧播放，不要求编号从零开始。导入文件夹或同时选中多帧时，每组只保留一个队列项。分组采用同目录、相同前缀、后缀与编号位数，取扩展名前最后一串数字。不同相机、版本和图层请用独立目录或不同前缀。关闭「自动识别序列」可逐张打开。

![图像序列偏好](sequence.png)

[English](sequence-en.png) · [日本語](sequence-ja.png) · [한국어](sequence-ko.png)

## 多通道与多 Part EXR

2.0.0 保留同一前缀下的颜色和独立 Z、ID 等辅助通道。只有完整的 RGB、RGBA 和单独的 Y 走常规直读，单独 R、A 等会作为灰度数据层。选中浮点层后导出 A/B 并排图时，两侧都按当前帧对应的文件和所选图层取样。并排图用于对照原始帧，单侧为 960 × 540 的预览，不烘焙监看 LUT。

当内存能保留至少两帧、序列又无法全放入内存时，后台写入最多占用一帧的缓存额度。磁盘忙时可跳过新写入，后续按需重新解码。只能放一帧时保留同步写入，全序列能放入内存时跳过临时文件。

1. 从任意一帧打开。播放器优先选择 Image、Combined 或 Beauty，也能识别带前缀的 RGB 和 RGBA。色彩通道按点号前的路径分组。XYZ 显示为 RGB，单值通道复制到 RGB 灰度预览。
2. 在序列信息条右侧点图层名。候选很多时每 12 个一组。切换时保留当前时间，重置取样和通道查看模式。先暂停可以定帧核对。也可从「通道与取样」进入「EXR 图层」。
3. Alpha.V 等独立通道可作为灰度查看。合成透明度使用当前 RGB 组的 A 通道。查看深度等超出显示范围的数据时，屏幕上可能只显示白色。矢量、ID 及 Cryptomatte 在这里只是数值预览，未执行专用合成或归一化。
4. 审片时留意「缓存」帧数。收到的压缩块仍可能包含同一 Part 内所有通道，首遍受磁盘和解压速度影响。重复读取使用内存和最多 4 GiB 的临时文件，保留浮点样本，省略每行两端的空字节。存储空间不足时回退到按需解码。关闭、切换图层或退出后释放对应缓存。自动色带暂停为此类素材做额外的全片扫描。
5. 不支持 Deep EXR、跨帧改变尺寸及通道缺失。仅读取最大分辨率的全采样通道。支持的数据窗口以自身尺寸显示，未按显示窗口补齐裁剪边缘。单帧最多 64 Mi 像素。可在「创作工具 → 图片与序列」开启跟随渲染，或在写入结束后按 Ctrl+Y 重新载入。

## 核对 EXR 曝光和黑条

先在 F5 → 图像序列中确认输入为线性、原色为 Rec.709、曝光为 0 EV、显示变换为 sRGB。关闭监看 LUT，用黑底比较。18% 线性灰显示约为 118，50% 线性灰约为 188（8 位 sRGB）。选择「跟随色彩管理」会使用当前显示配置，这两个读数只适用于上述设置。

32 位浮点单通道 Y 按全范围复制到 RGB。在线性合成的预览中，遇到 NaN 或无穷值时先尝试上下相邻像素的均值。相邻值也无效时，正无穷按亮端处理，其他无效分量按零处理。合成结果限制到可表示的非负半精度范围，避免异常值通过缩放扩散。F8 的原始 EXR 取样仍然读取原文件，不能从预览判断原数据是否有效。

在 Windows SDR 桌面上可用以下命令复测。需使用项目配套的 FFmpeg 和一个新的样片目录。测试会短暂显示播放器窗口，需保持色块无遮挡。默认每种样片只生成一帧，指定 440 帧会为灰度和半精度 RGBA 重复同一张图，以检查连续播放时的曝光。重复色块的解码负载不能代表实际项目的吞吐。

```powershell
python scripts/exr_reference.py .\target\exr-check --frames 440
$env:PV_EXR_REFERENCE = (Resolve-Path .\target\exr-check).Path
try {
    cargo test --locked --bin pvplayer ui_test::hidden_window -- --ignored --nocapture
} finally {
    Remove-Item Env:PV_EXR_REFERENCE
}
```

## 与 AE 匹配

1. 在画面上方点击当前帧率，或打开 F8 → 通道与取样 → 序列帧率。F5 → 图像序列也可预先设置。默认 **60 fps**。首次运行 2.0.1 时，旧配置中的 24 fps 会一次性改为 60 fps，其他帧率保持不变。若项目使用 24 fps，手动切回后重启仍会保留。可选 12、15、23.976、24、25、29.97、30、47.952、48、50、59.94、60、119.88 和 120 fps。小数档按 1001 分母计算。切换帧率后会按当前帧号重新载入，保留暂停状态及可用的 EXR 图层，并将所选帧率用作后续序列的默认值。比如第 12 帧（从 0 计）在 60 fps 下是 0.2 秒，改成 24 fps 是 0.5 秒。原图不变，重新索引会重建序列缓存。缺帧默认沿用上一张，保留时长。可以跳过或报错。跳过会缩短总时长。保持模式累计空缺超过一万张会提示改用跳过。每组最多索引 50 万张实图。
2. 对齐输入传递函数与原色。1.5.1 新配置默认读取 EXR 标记，未标记时按线性 Rec.709 预览，普通 PNG 按 sRGB 预览。旧设置中保存的原色选择会保留。要启用自动识别，请把「图像输入原色」和「输入传递函数」都改为「自动」。自动判断不读取 AE 工程，也不检测渲染器的 OCIO 视图。
3. 对齐透明方式。默认 EXR 为黑底预乘，PNG 为直通。产生黑白边时先核对 AE 项目中「解释素材」的 Alpha 方式，然后核对合成空间。自动设置下，线性素材在显示转换前合成。Shift+G 切换底色，F8 → 通道与取样检查 Alpha 灰度或仅 RGB。预乘文件若已经丢失完全透明处的颜色，无法恢复。
4. 标准对照使用 SDR sRGB 输出，关闭其他监看 LUT 和图像调节。同帧、相同尺寸、相同底色对比黑、白、中灰和半透明边缘。取样时留意「EXR RGBA」和「8 bit 预览」的区别，后者不能用于浮点原值检查。缩略图仅作定位。
5. 若 AE 使用 AgX、Filmic、自定义显示变换、其他广色域原色、特殊 ICC 校正或非黑色预乘底，先在 AE 中输出已套用一致变换的对照序列。当前版本未内置完整 OCIO 项目解析，也不支持深度 EXR 或自动读取 AE 工作空间。HDR 超白的浮点数据在 SDR 显示时可能裁切。不能凭扩展名保证和 AE 逐像素一致。参阅 [Adobe 色彩管理](https://helpx.adobe.com/after-effects/desktop/adjust-colors/color-management/color-management.html)和 [OCIO 与 ACES](https://helpx.adobe.com/after-effects/desktop/adjust-colors/opencolorio-and-aces-color-management/opencolorio-aces-color-management.html)。

## 实现与速度

参考 [tlRender 的播放缓存](https://github.com/grizzlypeak3d/tlRender/blob/main/lib/tlRender/Timeline/Player.cpp)，复用现有 [mpv 多图解复用器](https://github.com/mpv-player/mpv/blob/master/demux/demux_mf.c)与 [FFmpeg EXR 解码器](https://github.com/FFmpeg/FFmpeg/blob/master/libavcodec/exr.c)。普通序列后台扫描目录，写文件清单和线性合成着色器。多通道序列通过 Rust exr 读取所选图层，用进程内的可定位浮点流送给 libmpv。正常切换和停止时删除临时文件。每次导入时固定索引，渲染仍在写入时请待落盘后 Ctrl+Y 重新打开。

仅图片序列启用独立的四线程解码和最多 4 帧、192 MiB 的异步视频队列。压缩输入向前预读目标为 3 秒，容量可选 96、256、512、1024 MiB，回看另给一半。上限不包括 GPU 纹理和解码器内部缓冲。长片从本地 SSD 播放，避免从网络盘或未同步的云文件测试吞吐。视频继续使用现有并行策略。

本机实测范围见[验收记录](validation-0.8.md)。多通道验证见 [0.8.2 记录](validation-0.8.2.md)。生成参考图可执行 `./scripts/sequence-fixtures.ps1 -Ffmpeg <ffmpeg.exe>`。另用 `./scripts/sequence-bench.ps1 -Ffmpeg <ffmpeg.exe>` 创建 3 组各 72 帧的动态样本。生成器拒绝覆盖已有素材。运行原生隐藏窗口测试会自动检测这两个目录。

## 线性原色与浮点检查

**F5 → 图像序列 → 图像输入原色** 可选自动、Rec.709、ACEScg、ACES2065-1、P3-D65、Rec.2020 或 Adobe RGB。Tab 的「源信号」会标明解释依据。

| 标识 | 怎样理解 |
| --- | --- |
| ID | 识别到了首帧的 `colorInteropID`，支持以上六种线性原色和带 sRGB 编码的 Rec.709、AP1、P3-D65。 |
| xy | 根据 `chromaticities` 中的三原色和白点识别，假定线性输入。 |
| 标记冲突 | 标记与原色坐标不一致，优先使用已知 ID。建议与渲染器核对。 |
| 推定 / 未识别 | 信息不足或编码不支持。若原色坐标能匹配则采用匹配结果，否则按 Rec.709 预览。请核对传递函数。 |
| 手动 | 采用用户选择的原色。输入传递函数可单独指定。 |
| Data | 单通道 Y、标量或 XYZ 数据层跳过 RGB 原色矩阵。 |

同一序列使用首帧的解释。请将色彩空间不同的导出分开存放。标记规则参考 [OpenEXR 技术说明](https://openexr.com/en/latest/TechnicalIntroduction.html) 和 [ASWF Color Interop](https://github.com/AcademySoftwareFoundation/ColorInterop/blob/main/Recommendations/01_TextureAssetColorSpaces/TextureAssetColorSpaces.md)。

线性合成时先转换到线性 Rec.709 并乘以 2 的 EV 次方，再叠加底色。普通线性预览下调曝光保留当前帧、解码器和图层缓存，点「恢复 0 EV」可复位。Alpha 和原始数值不随曝光改变。该变换不含 ACES 显示渲染。暂停后按住 Ctrl + Shift + X 查看当前图层的 EXR 浮点 RGBA，原始四通道分配超过 256 MiB 或解码不支持时仍显示标明 8 bit 的预览。

内置渲染测试 `cargo test --release --locked --bin pvplayer exr_ocio_output -- --ignored --nocapture` 使用 13 种输入场景核对实际窗口输出和图文报告的黑底样本。上面的桌面测试还会在显示器桌面读取相同位置。基准为 OpenColorIO 2.6 的 `cg-config-v4.0.0_aces-v2.0_ocio-v2.5`，目标为 `srgb_rec709_scene`。在普通 SDR 桌面运行，比较每个输出通道，容差 2 个 8 位码值。

### 导入其他 OCIO 视图

可选辅助工具需要 Python 与 opencolorio 2.6。在另有配置的工作站上运行以下命令，随后在 F8 的监看 LUT 菜单中加载新生成的文件。

~~~powershell
python scripts/ocio-view.py review.cube
python scripts/ocio-view.py custom.cube --config config.ocio --input "sRGB" --display "sRGB" --view "AgX"
~~~

第一行使用内置 ACES 2.0 配置。第二行的名字需要与实际配置匹配。输入必须对应 LUT 之前的编码。默认 33³，可选 17³ 或 65³。不覆盖已有文件。LUT 仅覆盖归一化 0–1 范围，不能还原已经裁切的 HDR 超白。参阅 [OpenColorIO](https://opencolorio.readthedocs.io/en/latest/guides/using_ocio/using_ocio.html)。
