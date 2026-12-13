# Mplayer 0.3 提案与 0.4 交付记录

下文保留 0.3 的原始建议和验收目标。0.4 已加入全部五项的软件功能。入口见[审片工作流](studio.md)，实测数据见[验证记录](validation-0.4.md)。实机光度测量仍待完成。双片实际逐帧操作使用同帧率样片验证，其他帧率的偏移换算有单元测试。

## 1　播放诊断与预览降载　P0

按 I 展开近 10 秒的缓冲余量、解码路径、输出丢帧增量和跳转耗时。当前已有计数，下一步要能看出卡顿发生在哪一秒。主画面出现持续掉帧或缓存不足时，暂停后台精确取帧，复用已缓存预览，稳定后再恢复。桌面面板限频更新，参考 [Autodesk RV 的审片面板与性能说明](https://help.autodesk.com/cloudhelp/ENU/SG-Supervisor-Artist/files/sa-review-approval/SG_Supervisor_Artist_sa_review_approval_sa_screening_room_rv_html.html)。

验收使用同一高码率原片，分别测试静置、频繁悬停及快速拖动，记录首帧、输出丢帧、释放后定位误差、CPU 和显存峰值。不得通过隐藏计数、关闭丢帧机制或改变正常播放速度达标。

## 2　Alpha 质检和像素取样　P0

延续 G 的四种底色，新增仅看 Alpha、RGB 与合成结果三种视图。暂停时按住取样键，显示源坐标、RGBA 和直通或预乘解释。参考 [xSTUDIO 的通道显示](https://github.com/AcademySoftwareFoundation/xstudio/releases)和 [Screen 的像素检查](https://videovillage.com/screen/)。

验收使用带发丝、运动模糊的 ProRes 4444、QTRLE 和 PNG MOV，覆盖 Alpha 为零、半透明和完全不透明。以解码后的原始像素为对照，区分合成之前和显示变换之后的值。未能识别预乘方式时允许手动指定。

## 3　两版镜头同步对比　P1

将第二个文件拖到画面边缘，选择左右对比、拖动分割线或按键瞬切。参考 [RV 的 Stack 与 Wipes](https://help.autodesk.com/cloudhelp/ENU/SG-Tutorials/files/SG_Tutorials_tu_collaborative_review_html.html)。优先按源时间码对齐，允许输入帧偏移。超出重合区显示明确提示。

验收覆盖 23.976、25、29.97 DF 与 59.94 DF。两路同帧率恒定时码片逐帧精确匹配，帧率不同则展示各自源时码，避免误报同步。双路负载过高时提供暂停比帧。

## 4　时间线和审片标记　P1

参考 [Screen 的画面色带时间线](https://videovillage.com/screen/)与 [xSTUDIO 的批注工具](https://github.com/AcademySoftwareFoundation/xstudio/releases)。可选显示镜头色带和独立的标记轨道，用快捷键添加帧批注，导出 UTF-8 CSV。后台索引仅在空闲时执行。

验收覆盖中文批注、跨分钟 DF 边界、项目重开和路径变更。支持关闭持久化与一键删除缓存。导出包含文件名、源时码、帧号和帧率。

## 5　色彩流程验证　P1

增加可绕过的监看 LUT，分别列出源标签、显示变换和实际输出目标。参考 [Screen 的 LUT 与色彩管理](https://videovillage.com/screen/)。先做 SDR 灰阶、肤色和范围校验，再用探头测量 PQ、HLG 和 SDR 映射，记录显示器、系统 HDR 状态、峰值亮度和测量误差。验证完成前不宣称参考级色准。
