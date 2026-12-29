//! Owned preferences window. Changes are staged until Apply or OK.
use super::*;
use crate::{argus::theme, draw::*};
use std::io::{self, Write};

mod equalizer;
pub(super) const AUDIO_BUFFERS: [&str; 4] = ["0.2", "0.05", "0.1", "0.4"];
pub const ABOUT: usize = 13;
const RATE_SCHEMA: &str = "img_rate_schema=2";
const WIDTH: i32 = 820;
const HEIGHT: i32 = 610;
const MIN_WIDTH: i32 = 676;
const MIN_HEIGHT: i32 = 416;
const SIDEBAR: i32 = 190;
const TOP: i32 = 86;
const FOOT: i32 = 63;

fn transfer_bar(c: &Canvas, r: R, progress: integration::Progress) {
    c.pill(r, c.p.track);
    let fill = (r.2 as f32 * progress.fraction()).round() as i32;
    if fill > 0 {
        c.pill(R(r.0, r.1, fill.max(r.3).min(r.2), r.3), c.p.accent);
    }
}

const PAGES: [(&str, &str); 13] = [
    ("基本", "界面与窗口"),
    ("鼠标与键盘", "常用操作"),
    ("播放", "播放行为"),
    ("时间线", "定位与预览"),
    ("字幕", "显示与排版"),
    ("滤镜", "解码与图像处理"),
    ("视频", "色彩与透明通道"),
    ("声音", "声音与监听"),
    ("快捷键", "播放器快捷键"),
    ("控制面板", "画面调节"),
    ("审片", "审片与性能"),
    ("文件关联", "文件关联与图标"),
    ("图像序列", "图像序列与色彩解释"),
];
struct Field {
    page: usize,
    key: &'static str,
    title: &'static str,
    desc: &'static str,
    options: &'static [&'static str],
    default: usize,
}
macro_rules! settings{
    ($($name:ident,$pg:literal,$title:literal,$desc:literal,$options:expr,$default:expr;)*)=>{
        #[allow(non_camel_case_types)]
        #[derive(Debug,Copy,Clone,PartialEq,Eq)]
        #[repr(usize)]
        pub enum Key{$($name,)*}
        pub use Key::*;
        const FIELDS:&[Field]=&[$(Field{page:$pg,key:stringify!($name),title:$title,desc:$desc,options:$options,default:$default},)*];
    };
}
settings! {
    workload,2,"创作性能模式","自动调度、加速浏览、仅看原帧或节省资源",&["自动","极速响应","原画优先","低资源"],0;
    adaptive,10,"智能预览调度","掉帧或缓存紧张时复用缩略图",&[],1;
    strip,10,"镜头色带","播放时自动采样，暂停后加速",&[],0;
    density,10,"色带采样上限","短片最多采到每个原始帧",&["384","768","1536"],1;
    remember,10,"自动保存批注","仅保存在本机，关闭后可按 Ctrl+S 保存",&[],1;
    appearance,0,"外观","默认跟随 Windows 应用颜色",&["系统","浅色","深色"],0;
    language,0,"界面语言","Language",&["简体中文","English","日本語","한국어"],0;
    frameless,0,"无边框模式","Ctrl+B 切换无边框窗口",&[],0;
    motion,0,"界面动画","遵循 Windows 减少动态效果设置",&[],1;
    pin,0,"窗口置顶","在其他窗口上方播放",&[],0;
    tips,0,"显示按钮提示","悬停时显示操作和快捷键",&[],1;
    hide,3,"全屏自动隐藏控制栏","停止操作后以动画收起控制栏",&[],1;
    click,1,"单击画面播放或暂停","关闭后仍可使用空格键",&[],1;
    double,1,"双击画面切换全屏","间隔上限 280 ms，也可用 Enter",&[],1;
    wheel,1,"鼠标滚轮","时间线上逐帧定位，画面上按 Ctrl 滚动缩放",&["音量","跳转","关闭"],0;
    jump,1,"方向键跳转","左右键或小键盘 4 / 6，短按跳转，长按 3× 快退或快进",&["1 秒","5 秒","10 秒","30 秒"],0;
    next,2,"自动连续播放","当前文件结束后播放列表下一项",&[],1;
    pause,2,"打开文件后暂停","停在第一帧，方便核对素材",&[],0;
    repeat,2,"单个文件循环","优先于自动连续播放",&[],0;
    speed,2,"播放速度","切换文件时保留当前速度",&["0.25×","0.5×","0.75×","1×","1.25×","1.5×","2×","3×","4×"],3;
    preview,3,"显示时间线缩略图","仅悬停时显示，拖动时隐藏",&[],0;
    live,3,"拖动时更新主画面","关闭可减少高码率文件的解码负载",&[],1;
    tc,3,"时间显示","源时码采用摄影机起始标记",&["进度","源时码","片内帧"],0;
    sub,4,"显示字幕","隐藏时保留已选择的字幕轨",&[],1;
    auto_sub,4,"自动加载同名外挂字幕","下次打开文件时生效",&[],1;
    sub_size,4,"字幕缩放","调整文字字幕相对大小",&["80%","100%","125%","150%"],1;
    sub_pos,4,"字幕位置","调整字幕距画面底部的距离",&["底部","稍高","居中"],0;
    hw,5,"硬件解码","下次打开文件时生效，Ctrl+Y 重开",&["自动","软件"],0;
    deband,5,"去色带","减少渐变断层，增加 GPU 负载",&[],0;
    sharp,5,"画面锐化","原样模式不额外锐化",&["原样","轻微","增强"],0;
    color,6,"输出目标","HDR10 仅用于已开启 HDR 的兼容屏幕",&["自动","709","ICC","HDR10"],0;
    alpha,6,"透明背景","用于检查带 Alpha 通道的 MOV",&["棋盘","黑","白","绿"],0;
    ratio,6,"画面比例","覆盖素材的显示宽高比",&["原始","16:9","4:3","2.39"],0;
    rotate,6,"旋转画面","叠加到源文件的旋转标记",&["0°","90°","180°","270°"],0;
    volume,7,"启动音量","应用后也会更新当前音量",&["25%","50%","75%","100%"],2;
    increment,7,"调节步长","上下方向键与音量滚轮",&["1%","2%","5%","10%"],2;
    delay,7,"声音延迟","正值会延后声音，单位为毫秒",&["−100","−50","0","+50","+100"],2;
    brightness,9,"亮度","调整黑电平",&["−10","−5","0","+5","+10"],2;
    contrast,9,"对比度","调整明暗对比",&["−10","−5","0","+5","+10"],2;
    saturation,9,"饱和度","调整色彩浓度",&["−10","−5","0","+5","+10"],2;
    gamma,9,"伽马","调整中间调",&["−10","−5","0","+5","+10"],2;
    idle_delay,3,"全屏隐藏延时","鼠标静止后自动收起播放器控件",&["2 秒","3 秒","5 秒","8 秒"],1;
    precision,3,"拖动精度","按住 Shift 可逐帧微调",&["每像素 1 帧","2 像素","4 像素"],0;
    thumb,3,"缩略图精度","悬停立即精确或停稳后精确",&["自适应","精确帧"],0;
    ui_size,0,"文字大小","按显示器 DPI 调整",&["标准","中号","大号"],0;
    compact,0,"设置密度","适应小尺寸屏幕",&["紧凑","宽松"],0;
    workspace,0,"工作区","打开面板与辅助工具的组合",&["日常播放","专业审片","色彩监看","音频检查"],0;
    instances,0,"新文件打开方式","从资源管理器启动时",&["多窗口","复用窗口","添加到队列"],0;
    updates,0,"启动时检查更新","仅下载，安装需手动确认",&["关闭","仅提醒","自动下载"],0;
    fetch_update,0,"获取安装包","从 GitHub 下载并校验 SHA-256",&["检查并下载"],0;
    checknow,0,"检查新版本","打开项目的最新版本页面",&["GitHub Releases"],0;
    offset_ms,7,"精细同步","输入 −5000 至 5000 毫秒，叠加至声音延迟",&["0 ms"],0;
    bitstream,7,"数字直通","直通时旁路混音和均衡器，需兼容设备",&["PCM","AC3 / DTS","HDMI 高清"],0;
    mix,7,"监听模式","单声道和声道交换使用双声道输出",&["原样","单声道","左右交换","只听左","只听右"],0;
    balance,7,"左右平衡","按比例衰减另一侧",&["左 100%","左 50%","居中","右 50%","右 100%"],2;
    center_mix,7,"中置增益","适用含中置声道的素材",&["−12 dB","−6 dB","0 dB","+3 dB","+6 dB"],2;
    surround_mix,7,"环绕增益","适用 5.1 / 7.1",&["−12 dB","−6 dB","0 dB","+3 dB","+6 dB"],2;
    bass_mix,7,"LFE 增益","适用带低频声道的素材",&["−12 dB","−6 dB","0 dB","+3 dB","+6 dB"],2;
    compress,7,"动态范围压缩","控制强弱段落的音量差",&["关闭","轻度","夜间"],0;
    loudnorm,7,"动态响度归一化","使用 EBU R128 滤镜，增加音频延时",&["关闭","−23 LUFS","−16 LUFS","−14 LUFS"],0;
    limit,7,"峰值限制器","防止均衡、混音后过载",&[],0;
    eq,7,"图示均衡器","十段增益、前级与试听",&["调整…"],0;
    band0,7,"31 Hz","增益 · dB",&["−12","−9","−6","−3","0","+3","+6","+9","+12"],4;
    band1,7,"63 Hz","增益 · dB",&["−12","−9","−6","−3","0","+3","+6","+9","+12"],4;
    band2,7,"125 Hz","增益 · dB",&["−12","−9","−6","−3","0","+3","+6","+9","+12"],4;
    band3,7,"250 Hz","增益 · dB",&["−12","−9","−6","−3","0","+3","+6","+9","+12"],4;
    band4,7,"500 Hz","增益 · dB",&["−12","−9","−6","−3","0","+3","+6","+9","+12"],4;
    band5,7,"1000 Hz","增益 · dB",&["−12","−9","−6","−3","0","+3","+6","+9","+12"],4;
    band6,7,"2000 Hz","增益 · dB",&["−12","−9","−6","−3","0","+3","+6","+9","+12"],4;
    band7,7,"4000 Hz","增益 · dB",&["−12","−9","−6","−3","0","+3","+6","+9","+12"],4;
    band8,7,"8000 Hz","增益 · dB",&["−12","−9","−6","−3","0","+3","+6","+9","+12"],4;
    band9,7,"16000 Hz","增益 · dB",&["−12","−9","−6","−3","0","+3","+6","+9","+12"],4;
    control,8,"操作预设","自定义优先于预设",&["PotPlayer","剪辑 JKL"],0;
    audio_meter,7,"响度与频谱","右侧显示源音轨分析 · Shift+M",&[],0;
    loud_target,7,"目标响度","仅用于对照，不改变播放增益",&["−23 LUFS","−24 LUFS","−16 LUFS","−14 LUFS"],0;
    waveform,3,"音频波形","沿进度条显示峰值 · Shift+W",&[],0;
    scenes,3,"自动检测切镜","橙色标记，单击可定位",&[],0;
    sensitivity,3,"切镜阈值","越低越灵敏",&["低","标准","高"],1;
    proxy,3,"逐帧代理","仅预览使用，源文件不会被修改",&["关闭","360p","540p"],0;
    quota,3,"代理缓存上限","自动清除最早生成的缓存",&["1 GB","4 GB","12 GB","32 GB"],1;
    storage,3,"代理位置","仅清理 PvPlayer 生成的缓存",&["本机缓存","程序目录"],0;
    scope_bins,10,"基础直方图","按回读精度选择统计档位",&["自动","256","1024"],0;
    scope_kind,10,"基础直方图通道","独立亮度或 RGB 监看",&["RGB 叠加","分离","亮度"],1;
    scope_log,10,"直方图纵轴","对数适合观察暗部细节",&["对数","线性"],0;
    persist,10,"基础视图余辉","仅平滑显示轨迹，暂停后恢复",&["关闭","短","长"],0;
    guides,10,"画面辅助线","叠加在监看区，保留源信号",&["关闭","安全框","三分线","组合"],0;
    photo_double,12,"双击单张图片","按 Enter 始终可切换全屏",&["原始像素 / 适应窗口","切换全屏"],0;
    render_watch,12,"渲染目录更新","文件稳定后刷新序列，保留当前帧或跳到最新帧",&["关闭","保留当前帧","跟随最新帧"],0;
    img_detect,12,"自动识别序列","按目录、前后缀和编号位数归组",&[],1;
    img_rate,12,"序列帧率","按渲染或合成项目的帧率解释",crate::sequence::RATE_LABELS,crate::sequence::DEFAULT_RATE;
    img_prim,12,"图像输入原色","自动读取 EXR 标记，缺失时按 Rec.709 预览",crate::exr_color::OPTIONS,crate::exr_color::AUTO;
    img_ev,12,"序列曝光补偿","仅影响线性素材的合成预览 · EV",&["−10","−8","−6","−5","−4","−3","−2","−1","−0.5","0","+0.5","+1","+2","+3","+4","+5","+6","+8","+10"],9;
    img_space,12,"输入传递函数","优先读取 EXR 标记，缺失时按线性解释",&["自动","线性","sRGB"],0;
    img_alpha,12,"Alpha 解释","EXR 默认黑底预乘，PNG 默认直通",&["自动","直通","预乘"],0;
    img_blend,12,"Alpha 合成空间","自动随输入，线性合成在显示转换前完成",&["自动","线性","显示"],0;
    img_display,12,"显示变换","sRGB 输出使用 Rec.709 原色",&["sRGB","跟随色彩管理"],0;
    img_gap,12,"帧号不连续","保持上一帧可保留原始时间长度",&["保持","跳过","报错"],0;
    img_cache,12,"前向缓存","仅对图像序列生效，另有一半用于回看",&["96 MB","256 MB","512 MB","1 GB"],1;
    format_manage,11,"文件关联","选择视频及音频格式，管理文件图标",&["管理关联"],0;
    format_default,11,"系统默认应用","由 Windows 确认默认应用",&["打开系统设置"],0;
    disk_mode,2,"机械盘优化","下次打开素材时生效，识别不到可手动开启",&["自动识别","开启","关闭"],0;
    mov_buffer,2,"高码率 MOV","读盘慢时降速，缓冲充足后恢复。下次打开生效",&["自动变速","优先连播","固定倍速"],0;
    prefetch,3,"预读时长","自动按硬盘类型调整，受缓存上限约束",&["自动","3 秒","6 秒","10 秒"],0;
    deinterlace,5,"反交错","按素材场序处理隔行画面",&["关","自动","开"],0;
    sync_mode,5,"音画同步","一般使用音频时钟，校片可选显示同步",&["音频","重采样","调速","丢帧"],0;
    interpolation,5,"时间插值","仅在显示同步下有效，逐帧审片建议关闭",&[],0;
    upsample,5,"放大算法","高阶滤镜需要更多 GPU 资源",&["Lanczos","双线性","双三次","样条","EWA"],0;
    downsample,5,"缩小算法","缩小高分辨率素材时使用",&["Hermite","双线性","双三次","Lanczos"],0;
    chroma,5,"色度重建","控制 4:2:0 和 4:2:2 的色度放大",&["默认","双线性","双三次","EWA"],0;
    cache,5,"前向缓存","自动通常为 160 MB，高码率 MOV 按可用内存调整",&["自动","320 MB","640 MB"],0;
    reverse_cache,5,"后向缓存","用于回看与定位",&["80 MB","160 MB","320 MB"],0;
    tone,6,"HDR 色调映射","输出动态范围低于素材时生效",&["自动","BT.2390","BT.2446","Reinhard","Hable","Spline"],0;
    gamut,6,"色域映射","处理目标色域外的颜色",&["感知","相对","饱和度","裁切"],0;
    peak_detect,6,"HDR 动态峰值检测","开启可能增加 GPU 开销",&["自动","开","关"],0;
    bits,6,"抖动目标位深","按显示链路选择输出位深",&["自动","8 bit","10 bit","关闭"],0;
    hdr_white,6,"HDR10 峰值亮度","仅适用于 HDR10 输出，单位 nit",&["1000","400","600","1500","2000","4000"],0;
    video_zoom,6,"画面缩放","只改变显示比例，可能裁切画面",&["100%","125%","150%","200%","400%","800%"],0;
    pan_fit,6,"填满画面","保持比例，按需裁掉画面边缘",&[],0;
    video_range,6,"显示输出范围","桌面通常使用全范围 RGB",&["自动","全范围","有限"],0;
    endpoint,7,"输出设备","按设备 ID 记忆，支持热插拔",&["系统默认"],0;
    refresh_ao,7,"设备与格式","更新设备列表和实际输出参数",&["刷新设备"],0;
    channels,7,"输出声道","保留布局或强制混音，重开音轨生效",&["自动","立体声","5.1","7.1"],0;
    sample_rate,7,"输出采样率","单位 kHz，实际取决于音频设备",&["自动","44.1","48","96","192","88.2","176.4"],0;
    audio_format,7,"音频采样格式","重启播放器后按设备能力协商",&["自动","16 bit","32 bit","浮点"],0;
    exclusive,7,"WASAPI 独占输出","可能阻止其他程序发声，重开设备后生效",&[],0;
    normalize_mix,7,"混音防削波","降低多声道合并为立体声时的溢出风险",&[],1;
    replay_gain,7,"回放增益","基于文件内的 ReplayGain 标签",&["关闭","按曲目","按专辑"],0;
    audio_buffer,7,"音频缓冲","单位毫秒，低缓冲适合定位",&["200","50","100","400"],0;
    gapless,7,"无缝音频衔接","仅对兼容音频参数的连续播放有效",&["弱","开启","关闭"],0;
    sub_delay,4,"字幕同步","单位毫秒，负值提前显示",&["−500","−250","0","+250","+500"],2;
    sub_align,4,"字幕水平对齐","适用于文本字幕",&["居中","居左","居右"],0;
    sub_outline,4,"字幕描边","ASS 内嵌样式可能优先生效",&["原样","无","细","粗"],0;
    sub_blur,4,"字幕柔化","轻微柔化文字边缘",&["关","轻微","中等"],0;
    scope_rate,10,"示波器刷新上限","根据播放负载自适应降频",&["15 Hz","24 Hz","30 Hz"],2;
    scope_quality,10,"示波器回读","高精度优先使用 16 位，暂停始终优先 16 位",&["自适应","16 位","8 位"],0;
    scope_aa,10,"示波器平滑","播放时抗锯齿质量，暂停使用高质量",&["性能","均衡","精细"],1;
    scope_light,10,"示波器文字大小","按屏幕 DPI 原生绘制",&["标准","较大"],0;
    pitch,7,"变速保持音调","改变播放速度时修正音调",&[],1;
    grouping,2,"同目录视频","单独打开时自动识别相近片名和版本",&["仅当前","智能归组","全部视频","原有规则"],1;
    fast_quality,3,"拖动清晰度","按帧数调节，每路上限 160 / 256 / 384 MiB",&["节省内存","均衡","高清"],1;
    thumb_size,3,"预览尺寸","时间线悬停窗口宽度",&["112","160","224"],1;
    thumb_delay,3,"预览延时","拖动时不等待",&["立即","120 ms","250 ms"],0;
    warm,0,"关闭窗口后","驻留时从托盘可完全退出",&["直接退出","保留 5 分钟","常驻托盘"],1;
    autorun,0,"登录时在后台启动","只在当前用户登录时生效",&[],0;
    remember_layout,0,"记住工作区","恢复上次窗口大小、位置和监看面板",&[],1;
    resume_file,2,"记住播放位置","仅在本机保存最近文件的进度",&[],0;
    follow_file,10,"跟随重新渲染","检测到当前素材更新时恢复到同一位置",&[],0;
    esc_behavior,1,"Esc 键行为","先退出全屏，窗口模式默认关闭播放器",&["智能关闭","关闭窗口","关闭媒体","最小化","仅返回"],0;
    scrub_load,3,"快速拖动负载","自动根据可用内存、掉帧和定位耗时调整",&["自动","低负载","固定清晰度"],0;
    time_ruler,3,"时间标尺","显示自适应刻度，使用 − / + 缩放时间线",&[],1;
    quick_mp4,3,"快速拖动预览","支持 MP4、MOV 及部分 MKV、TS，松手回原片",&[],1;
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Prefs(
    [usize; FIELDS.len()],
    u64,
    [u16; KEYS.len()],
    i32,
    equalizer::Curve,
);
const CTRL: u16 = 256;
const SHIFT: u16 = 512;
const ALT: u16 = 1024;
fn chord(k: usize, ctrl: bool, shift: bool, alt: bool) -> u16 {
    (k as u16 & 255)
        | (CTRL * u16::from(ctrl))
        | (SHIFT * u16::from(shift))
        | (ALT * u16::from(alt))
}
// Append only. The first twelve positions also decode the old settings file.
// Each canonical chord maps to the existing, context-sensitive player action.
const KEYS: &[(&str, u16)] = &[
    ("播放或暂停", 32),
    ("上一帧", 68),
    ("下一帧", 70),
    ("静音", 77),
    ("定位", 71),
    ("审片", 119),
    ("色彩监看", 120),
    ("新建批注", 78),
    ("音轨", 65),
    ("字幕", 76),
    ("播放列表", 117),
    ("选项", 116),
    ("后退 · 长按 3× 快退", 37),
    ("前进 · 长按 3× 快进", 39),
    ("小键盘后退 · 长按 3×", 100),
    ("小键盘前进 · 长按 3×", 102),
    ("增大音量 / 上一张图片", 38),
    ("减小音量 / 下一张图片", 40),
    ("上一个文件", 33),
    ("下一个文件", 34),
    ("打开文件", 114),
    ("打开文件夹", 113),
    ("停止播放", 115),
    ("切换全屏", 13),
    ("播放信息", 9),
    ("播放列表搜索", CTRL | 70),
    ("播放速度降低", 88),
    ("播放速度提高", 67),
    ("恢复 / 切换速度", 90),
    ("循环模式", SHIFT | 82),
    ("循环菜单", 66),
    ("书签", 72),
    ("设置循环起点", 219),
    ("设置循环终点", 221),
    ("区间循环", 220),
    ("跳到开头", 8),
    ("跳到中间", CTRL | 8),
    ("跳到片尾前 30 秒", SHIFT | 8),
    ("后退 30 秒", CTRL | 37),
    ("前进 30 秒", CTRL | 39),
    ("后退 1 分钟", SHIFT | 37),
    ("前进 1 分钟", SHIFT | 39),
    ("后退 5 分钟", CTRL | ALT | 37),
    ("前进 5 分钟", CTRL | ALT | 39),
    ("上一个关键帧", CTRL | SHIFT | 37),
    ("下一个关键帧", CTRL | SHIFT | 39),
    ("切换时间码", SHIFT | 84),
    ("切换无边框", CTRL | 66),
    ("窗口置顶", CTRL | 84),
    ("恢复画面缩放", CTRL | 48),
    ("旋转画面", ALT | 75),
    ("窗口 50%", 49),
    ("窗口 100%", 50),
    ("窗口 150%", 51),
    ("窗口 200%", 52),
    ("最大化 / 还原", 53),
    ("控制面板", 118),
    ("右键菜单", SHIFT | 121),
    ("音频波形", SHIFT | 87),
    ("响度与频谱", SHIFT | 77),
    ("独立色彩监看", SHIFT | 120),
    ("色彩管理", SHIFT | 72),
    ("监看 LUT", SHIFT | 85),
    ("镜头色带", SHIFT | 75),
    ("切换透明背景", SHIFT | 71),
    ("仅显示 Alpha", SHIFT | 65),
    ("上一 EXR 图层", SHIFT | 33),
    ("下一 EXR 图层", SHIFT | 34),
    ("批注面板", CTRL | 78),
    ("标记区间", SHIFT | 78),
    ("保存批注", CTRL | 83),
    ("撤销批注", CTRL | 90),
    ("恢复批注", CTRL | SHIFT | 90),
    ("上条批注 / 质检结果", CTRL | 38),
    ("下条批注 / 质检结果", CTRL | 40),
    ("素材质检", SHIFT | 119),
    ("打开对比视频", SHIFT | 66),
    ("瞬切 A / B", SHIFT | 86),
    ("上一个版本 B", CTRL | 33),
    ("下一个版本 B", CTRL | 34),
    ("截图菜单", 75),
    ("保存截图", CTRL | 69),
    ("复制画面", CTRL | SHIFT | 67),
    ("字幕设置", 83),
    ("显示或隐藏字幕", ALT | 72),
    ("上一句字幕", 36),
    ("下一句字幕", 35),
    ("字幕延后", 188),
    ("字幕提前", 190),
    ("恢复字幕同步", 191),
    ("切换音轨", ALT | 65),
    ("切换视频轨", ALT | 86),
    ("切换字幕轨", ALT | 76),
    ("视频菜单", 86),
    ("切换反交错", CTRL | 73),
    ("重置画面调节", 81),
    ("降低亮度", 87),
    ("提高亮度", 69),
    ("降低对比度", 82),
    ("提高对比度", 84),
    ("降低饱和度", 89),
    ("提高饱和度", 85),
    ("减小色相", 73),
    ("增大色相", 79),
    ("导出显示画面", CTRL | ALT | 69),
    ("复制当前文件", CTRL | 67),
    ("复制完整路径", CTRL | ALT | 67),
    ("重新打开 / 恢复批注", CTRL | 89),
    ("打开文件 · 备用", CTRL | 79),
    ("全屏 · 备用", ALT | 13),
    ("透明背景 · 棋盘", ALT | 49),
    ("透明背景 · 黑", ALT | 50),
    ("透明背景 · 白", ALT | 51),
    ("透明背景 · 绿", ALT | 52),
];
// Group by workflow without reordering the on-disk binding IDs in KEYS.
const KEY_GROUPS: &[(&str, &[usize])] = &[
    ("常用播放", &[0, 12, 13, 1, 2, 3, 16, 17, 23, 22]),
    (
        "文件与播放列表",
        &[20, 21, 18, 19, 10, 25, 24, 105, 106, 107, 108],
    ),
    (
        "跳转与时间码",
        &[4, 46, 14, 15, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45],
    ),
    ("倍速与循环", &[26, 27, 28, 29, 30, 31, 32, 33, 34]),
    (
        "窗口与界面",
        &[11, 56, 57, 47, 48, 49, 50, 51, 52, 53, 54, 55, 109],
    ),
    (
        "声音与字幕",
        &[8, 90, 58, 59, 9, 83, 84, 85, 86, 87, 88, 89, 92],
    ),
    ("审片与批注", &[5, 7, 68, 69, 70, 71, 72, 73, 74, 75]),
    ("版本对比与截图", &[76, 77, 78, 79, 80, 81, 82, 104]),
    (
        "色彩与透明通道",
        &[6, 60, 61, 62, 63, 64, 65, 66, 67, 110, 111, 112, 113],
    ),
    (
        "视频与画面调节",
        &[91, 93, 94, 95, 96, 97, 98, 99, 100, 101, 102, 103],
    ),
];
fn search_key(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '·' | '/'))
        .flat_map(char::to_lowercase)
        .collect()
}
fn key_alias(i: usize) -> &'static str {
    match i {
        12 | 14 => "左键 左方向键 后退 倒退 跳转 left",
        13 | 15 => "右键 右方向键 前进 跳转 right",
        16 => "上键 上方向键 音量增加 up",
        17 => "下键 下方向键 音量减少 down",
        26 => "减速 慢放 倍速",
        27 => "加速 快放 倍速",
        28 => "原速 正常速度",
        6 | 60 => "示波器 矢量图 直方图",
        58 => "音频波形图 声波",
        59 => "频谱 音量表",
        7 | 68 | 69 | 70 | 71 | 72 => "注释 标注 标记",
        76..=79 => "AB对比 比较",
        11 => "设置 偏好设置",
        80 | 81 | 82 | 104 => "截屏 抓帧 导出",
        _ => "",
    }
}
fn bindable(k: u16) -> bool {
    k < 2048
        && ![ALT | 115, ALT | 9, ALT | 32, CTRL | 27].contains(&k)
        && matches!(k&255,8|9|13|32..=40|45|48..=57|65..=90|96..=107|109..=123|186..=192|219..=222)
}
fn keyname(k: u16) -> String {
    if k == 0 {
        return "未设置".into();
    }
    let mut name = String::new();
    for (mask, prefix) in [(CTRL, "Ctrl+"), (SHIFT, "Shift+"), (ALT, "Alt+")] {
        if k & mask != 0 {
            name.push_str(prefix);
        }
    }
    let vk = (k & 255) as u8;
    let label = match vk {
        8 => "Backspace",
        9 => "Tab",
        13 => "Enter",
        32 => "Space",
        33 => "PgUp",
        34 => "PgDn",
        35 => "End",
        36 => "Home",
        37 => "←",
        38 => "↑",
        39 => "→",
        40 => "↓",
        45 => "Insert",
        96..=105 => return format!("{name}Num {}", vk - 96),
        106 => "Num *",
        107 => "Num +",
        109 => "Num -",
        110 => "Num .",
        111 => "Num /",
        112..=123 => return format!("{name}F{}", vk - 111),
        186 => ";",
        187 => "=",
        188 => ",",
        189 => "-",
        190 => ".",
        191 => "/",
        192 => "\x60",
        219 => "[",
        220 => "\\",
        221 => "]",
        222 => "'",
        _ => return format!("{name}{}", char::from(vk)),
    };
    name.push_str(label);
    name
}
thread_local! {static OUTPUTS:RefCell<Vec<(String,String)>>=const{RefCell::new(Vec::new())};static ACTUAL:RefCell<String>=const{RefCell::new(String::new())};}
fn device_id(name: &str) -> u64 {
    if name == "auto" {
        return 0;
    }
    name.bytes().fold(14695981039346656037u64, |h, b| {
        (h ^ b as u64).wrapping_mul(1099511628211)
    })
}
fn devices() -> Vec<(String, String)> {
    let mut d = vec![("auto".into(), "系统默认设备".into())];
    OUTPUTS.with(|v| d.extend_from_slice(&v.borrow()));
    d
}
pub fn enumerate_outputs(list: &Value) {
    let v = list
        .list()
        .iter()
        .filter_map(|v| {
            let name = v.get("name")?.string()?;
            (name != "auto" && name != "null" && !name.contains("pcm/")).then(|| {
                (
                    name.to_string(),
                    v.get("description")
                        .and_then(Value::string)
                        .unwrap_or(name)
                        .to_string(),
                )
            })
        })
        .collect();
    OUTPUTS.with(|x| *x.borrow_mut() = v);
    audio_changed(true);
}
pub fn actual(s: &str) {
    ACTUAL.with(|x| *x.borrow_mut() = s.to_string());
    audio_changed(false);
}
fn audio_changed(list: bool) {
    EDITOR.with(|cell| {
        if let Ok(mut editor) = cell.try_borrow_mut()
            && let Some(e) = editor.as_mut()
        {
            e.audio_dirty = true;
            if list && e.message == "正在刷新设备" {
                e.message.clear();
            }
            if list && e.expanded == Some(endpoint as usize) {
                // A hot-plug can reuse the same row number for another device.
                // Discard stale hits before a pending button-up is dispatched.
                e.expanded = None;
                e.pressed = None;
                e.hits
                    .retain(|(_, a)| !matches!(a, Hit::Select(i, _) if *i == endpoint as usize));
            }
        }
    });
}

impl Default for Prefs {
    fn default() -> Self {
        Self(
            std::array::from_fn(|i| FIELDS[i].default),
            0,
            std::array::from_fn(|i| KEYS[i].1),
            0,
            Default::default(),
        )
    }
}
impl std::ops::Index<Key> for Prefs {
    type Output = usize;
    fn index(&self, k: Key) -> &usize {
        &self.0[k as usize]
    }
}
impl std::ops::IndexMut<Key> for Prefs {
    fn index_mut(&mut self, k: Key) -> &mut usize {
        &mut self.0[k as usize]
    }
}
impl Prefs {
    pub(super) fn resolve(
        &self,
        key: usize,
        ctrl: bool,
        shift: bool,
        alt: bool,
    ) -> (usize, bool, bool, bool) {
        let input = chord(key, ctrl, shift, alt);
        let code = if input != 0
            && let Some(i) = self.2.iter().position(|&v| v == input)
        {
            KEYS[i].1
        } else if KEYS.iter().any(|&(_, v)| v == input) {
            0
        } else {
            input
        };
        (
            (code & 255) as usize,
            code & CTRL != 0,
            code & SHIFT != 0,
            code & ALT != 0,
        )
    }
    pub(super) fn custom_alt(&self, k: usize, ctrl: bool, shift: bool) -> bool {
        self.2.contains(&chord(k, ctrl, shift, true))
    }
    pub(super) fn changed_keys(&self) -> Vec<(String, String)> {
        KEYS.iter()
            .zip(self.2)
            .filter(|((_, old), new)| old != new)
            .map(|((_, old), new)| {
                (
                    keyname(*old),
                    if new == 0 {
                        String::new()
                    } else {
                        keyname(new)
                    },
                )
            })
            .collect()
    }
    pub fn sync(self) -> f64 {
        [-0.1, -0.05, 0., 0.05, 0.1][self[delay]] + self.3 as f64 / 1000.
    }
    pub fn choose(self) -> String {
        devices()
            .into_iter()
            .find(|d| device_id(&d.0) == self.1)
            .map_or_else(|| "auto".into(), |d| d.0)
    }
    pub fn playback_filters(self, layout: &str, rate: f64, auto_rate: bool) -> String {
        let mut chain = self.filters(layout);
        // libmpv's automatic scaletempo2 silences audio below 0.25x.
        // One explicit tempo filter handles speed changes without stacking
        // a second stretch on top of the automatic one.
        // Keep the same chain when the reader catches up. Changing the
        // graph at 0.75x would flush buffered audio in the middle of a shot.
        if self[bitstream] == 0 && self.flag(pitch) && (auto_rate || (0.04..0.75).contains(&rate)) {
            if !chain.is_empty() {
                chain.push(',');
            }
            chain.push_str("scaletempo2=min-speed=0.03:window-size=12:search-interval=18");
        }
        chain
    }
    pub fn filters(self, layout: &str) -> String {
        if self[bitstream] != 0 {
            return String::new();
        }
        let mut af = Vec::new();
        let db = |k| [-12, -6, 0, 3, 6][self[k]];
        if (layout.contains("5.1") || layout.contains("7.1"))
            && (self[center_mix] != 2 || self[surround_mix] != 2 || self[bass_mix] != 2)
        {
            let factor = |k| 10_f64.powf(db(k) as f64 / 20.);
            let n = if layout.contains("7.1") { 8 } else { 6 };
            let mut pan = format!("pan={n}c|c0=c0|c1=c1");
            for i in 2..n {
                let k = match i {
                    2 => center_mix,
                    3 => bass_mix,
                    _ => surround_mix,
                };
                pan.push_str(&format!("|c{i}={:.5}*c{i}", factor(k)));
            }
            af.push(pan);
        }
        if self[mix] != 0 || self[balance] != 2 {
            af.push("aformat=channel_layouts=stereo".into());
            let (l, r) = [
                ("c0", "c1"),
                ("0.5*c0+0.5*c1", "0.5*c0+0.5*c1"),
                ("c1", "c0"),
                ("c0", "c0"),
                ("c1", "c1"),
            ][self[mix]];
            af.push(format!("pan=stereo|c0={l}|c1={r}"));
            let b = self[balance] as f64 / 2. - 1.;
            af.push(format!(
                "pan=stereo|c0={}*c0|c1={}*c1",
                1. - b.max(0.),
                1. + b.min(0.)
            ));
        }
        if self.flag(eq) {
            let curve = equalizer::values(self);
            if curve[0] != 0 {
                af.push(format!("volume={:.1}dB", curve[0] as f32 / 10.));
            }
            for (&gain, hz) in curve[1..].iter().zip(equalizer::FREQ) {
                if gain != 0 {
                    af.push(format!(
                        "equalizer=f={hz}:t=o:w=1:g={:.1}",
                        gain as f32 / 10.
                    ));
                }
            }
        }
        if self[compress] > 0 {
            af.push(
                if self[compress] == 1 {
                    "acompressor=threshold=0.25:ratio=2:makeup=1.4"
                } else {
                    "acompressor=threshold=0.1:ratio=5:makeup=2"
                }
                .to_string(),
            );
        }
        if self[loudnorm] != 0 {
            af.push(format!(
                "loudnorm=I=-{}:TP=-1.5:LRA=11",
                [0, 23, 16, 14][self[loudnorm]]
            ));
        }
        if self.flag(limit) {
            af.push("alimiter=limit=0.92:level=0".into());
        }
        if af.is_empty() {
            String::new()
        } else {
            format!("lavfi=[{}]", af.join(","))
        }
    }

    #[cfg(test)]
    pub fn exercise(mut self, step: usize) -> Self {
        for (k, f) in FIELDS.iter().enumerate().skip(disk_mode as usize) {
            self.0[k] = step % Self::choices(k, f);
        }
        self
    }
    pub fn flag(self, k: Key) -> bool {
        self[k] != 0
    }
    fn choices(i: usize, field: &Field) -> usize {
        // A single label describes a command, not a two-state option. Only
        // the EQ command also persists an on/off bit in this slot.
        if field.options.is_empty() || i == eq as usize {
            2
        } else {
            field.options.len()
        }
    }
    pub fn step(self) -> f64 {
        [1., 5., 10., 30.][self[jump]]
    }
    pub fn gain(self) -> f64 {
        [1., 2., 5., 10.][self[increment]]
    }
    fn path() -> io::Result<PathBuf> {
        Ok(std::env::current_exe()?.with_file_name("pvplayer-settings.ini"))
    }
    pub fn read() -> Self {
        if cfg!(test) {
            return Self::default();
        }
        Self::path()
            .and_then(|path| Self::read_from(&path))
            .unwrap_or_default()
    }
    fn read_from(path: &std::path::Path) -> io::Result<Self> {
        let data = match std::fs::read_to_string(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                std::fs::read_to_string(path.with_file_name("mplayer-settings.ini"))
                    .or_else(|_| std::fs::read_to_string(path.with_file_name("luma-settings.ini")))
            }
            v => v,
        }?;
        let mut cfg = Self::parse(&data);
        // Older builds wrote 24 fps even when only unrelated settings changed.
        // The marker protects an explicit selection of 24 fps in newer builds.
        let rate = crate::sequence::RATES[cfg[img_rate]] == 24.
            && !data.lines().any(|s| s.starts_with("img_rate_schema="));
        let step = cfg[jump] == 1 && !data.lines().any(|s| s.starts_with("jump_schema="));
        if rate || step {
            let nl = if data.contains("\r\n") { "\r\n" } else { "\n" };
            let mut updated = String::with_capacity(data.len() + 64);
            for line in data.lines() {
                if (rate && line.starts_with("img_rate=")) || (step && line.starts_with("jump=")) {
                    continue;
                }
                updated.push_str(line);
                updated.push_str(nl);
            }
            if rate {
                cfg[img_rate] = crate::sequence::DEFAULT_RATE;
                updated.push_str(&format!("img_rate={}{nl}{RATE_SCHEMA}{nl}", cfg[img_rate]));
            }
            if step {
                cfg[jump] = 0;
                updated.push_str(&format!("jump=0{nl}jump_schema=2{nl}"));
            }
            let _ = notes::atomic_file(path, |f| f.write_all(updated.as_bytes()));
        }
        Ok(cfg)
    }
    fn parse(data: &str) -> Self {
        let mut value = Self::default();
        for line in data.lines() {
            value.4.read(line);
            if let Some(s) = line.strip_prefix("device_id=") {
                value.1 = s.parse().unwrap_or(0);
            }
            if let Some(s) = line.strip_prefix("sync_ms=") {
                value.3 = s.parse::<i32>().unwrap_or(0).clamp(-5000, 5000);
            }
            if let Some(s) = line.strip_prefix("bindings=")
                && let Ok(b) = s
                    .split(',')
                    .map(str::parse::<u16>)
                    .collect::<Result<Vec<_>, _>>()
                && (12..=KEYS.len()).contains(&b.len())
                && b.iter()
                    .enumerate()
                    .all(|(i, &k)| k == 0 || bindable(k) && !b[..i].contains(&k))
            {
                // Give existing custom assignments priority over new defaults.
                for k in &mut value.2[b.len()..] {
                    if b.contains(k) {
                        *k = 0;
                    }
                }
                value.2[..b.len()].copy_from_slice(&b);
            }
            if let Some((key, v)) = line.split_once('=')
                && let Some(i) = FIELDS.iter().position(|f| f.key == key)
                && let Ok(n) = v.parse::<usize>()
                && n < Self::choices(i, &FIELDS[i])
            {
                value.0[i] = n;
            }
        }
        value
    }
    fn encode(self) -> String {
        let mut out: String = FIELDS
            .iter()
            .zip(self.0)
            .map(|(f, v)| format!("{}={v}\n", f.key))
            .collect();
        out.push_str(&format!(
            "{RATE_SCHEMA}\njump_schema=2\ndevice_id={}\nsync_ms={}\nbindings={}\n",
            self.1,
            self.3,
            self.2
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ));
        self.4.write(&mut out);
        out
    }
    pub(crate) fn save(self) -> io::Result<()> {
        self.save_to(&Self::path()?)
    }
    fn save_to(self, path: &std::path::Path) -> io::Result<()> {
        notes::atomic_file(path, |f| f.write_all(self.encode().as_bytes()))
    }
}
impl App {
    pub fn sequence_rate(&mut self, n: usize) {
        if n >= crate::sequence::RATES.len()
            || self.prefs[img_rate] == n
            || self.session.seq.is_none()
            || self.session.loading
        {
            return;
        }
        let mut cfg = self.prefs;
        cfg[img_rate] = n;
        self.apply_prefs(cfg, false);
        // Do not persist unrelated transient toolbar switches.
        if !cfg!(test) {
            let mut saved = Prefs::read();
            saved[img_rate] = n;
            if let Err(err) = saved.save() {
                self.session.notice = Some(format!("保存失败 {err}"));
            }
        }
    }
    pub fn apply_prefs(&mut self, cfg: Prefs, first: bool) {
        let old = self.prefs;
        locale::select(cfg[language]);
        self.v.frameless = cfg.flag(frameless);
        draw::set_font(cfg[ui_size]);
        let height = studio::Studio::height(cfg);
        if !first && height != self.v.deck {
            self.resize_deck(height - self.v.deck);
        }
        self.v.deck = height;
        if cfg[fast_quality] != old[fast_quality]
            || cfg[scrub_load] != old[scrub_load]
            || cfg[workload] != old[workload]
        {
            self.session.quick = Default::default();
            if let Some(b) = &mut self.compare {
                b.b.quick = Default::default();
            }
        }
        if !old.flag(waveform) && cfg.flag(waveform) {
            self.session.studio.reveal();
        }
        self.prefs = cfg;
        let changed = |k| {
            if first {
                cfg[k] != Prefs::default()[k]
            } else {
                cfg[k] != old[k]
            }
        };
        if !first
            && changed(autorun)
            && !cfg!(test)
            && let Err(e) = crate::lifecycle::startup(cfg.flag(autorun))
        {
            self.session.notice = Some(format!("登录启动设置失败 · {e}"));
        }
        if changed(video_zoom) {
            self.reset_pan();
        }
        if changed(workspace) {
            self.show_tool(Tool::Scopes, cfg[workspace] == 2);
        }
        if cfg.flag(audio_meter) != self.displays.audio.open {
            self.show_tool(Tool::Audio, cfg.flag(audio_meter));
        }
        if first || changed(appearance) {
            skin::select(cfg[appearance]);
            skin::frame(self.win, false);
            skin::frame(self.popup_win, true);
        }
        if first || changed(appearance) || changed(language) || changed(ui_size) {
            self.displays.restyle();
        }
        if !first {
            self.session.scopes.invalidate();
        }
        self.v.motion = cfg.flag(motion) && motion_allowed();
        self.v.tips = cfg.flag(tips);
        self.session.adaptive = cfg.flag(adaptive);
        self.session.strip_enabled = cfg.flag(strip);
        self.session.notes.remember = cfg.flag(remember);
        if changed(remember)
            && cfg.flag(remember)
            && !first
            && self.session.ready
            && let Err(e) = self.session.notes.save()
        {
            self.session.notice = Some(format!("打开本地批注失败 · {e}"));
        }
        if changed(tc) || first {
            self.v.tc_mode = cfg[tc];
        }
        if self.v.pinned != cfg.flag(pin) {
            self.action(Pin);
        }
        self.session.continue_playing = cfg.flag(next);
        self.session.pause_on_start = cfg.flag(pause);
        self.session.software = cfg[hw] != 0;
        if !first && changed(hw) {
            self.session.notice = Some("解码方式将在下次打开时生效  ·  Ctrl+Y 重开".into());
        }
        if self.session.repeat != cfg.flag(repeat) {
            self.action(Repeat);
        }
        let s = &mut self.session;
        s.output_id = cfg.1;
        if first || old.1 != cfg.1 {
            s.device(cfg.choose(), !cfg.flag(bitstream));
        }
        let m = &s.m;
        if changed(bitstream) {
            m.set(
                "audio-spdif",
                &Value::Str(["", "ac3,dts", "ac3,eac3,dts,dts-hd,truehd"][cfg[bitstream]].into()),
            );
        }
        if first || changed(delay) || cfg.3 != old.3 {
            m.set("audio-delay", &Value::Double(cfg.sync()));
        }
        s.configure_audio(cfg, changed(speed).then_some(RATES[cfg[speed]]));
        let m = &s.m;
        for (k, key) in [
            (sub, "sub-visibility"),
            (deband, "deband"),
            (pitch, "audio-pitch-correction"),
        ] {
            if changed(k) {
                m.set(key, &Value::Flag(cfg.flag(k)))
            }
        }
        for (k, key, values) in [
            (auto_sub, "sub-auto", &["no", "exact"][..]),
            (
                ratio,
                "video-aspect-override",
                &["no", "16:9", "4:3", "2.39"],
            ),
        ] {
            if changed(k) {
                m.set(key, &Value::Str(values[cfg[k]].into()));
            }
        }
        for (k, key, values) in [
            (sub_size, "sub-scale", &[0.8, 1., 1.25, 1.5][..]),
            (sub_pos, "sub-pos", &[100., 90., 50.]),
            (sharp, "sharpen", &[0., 0.25, 0.55]),
            (volume, "volume", &[25., 50., 75., 100.]),
        ] {
            if changed(k) {
                m.set(key, &Value::Double(values[cfg[k]]));
            }
        }
        for (k, name) in [
            (brightness, "brightness"),
            (contrast, "contrast"),
            (saturation, "saturation"),
            (gamma, "gamma"),
        ] {
            if changed(k) {
                m.set(name, &Value::Str(((cfg[k] as i32 - 2) * 5).to_string()));
            }
        }
        if changed(rotate) {
            m.set("video-rotate", &Value::Str((cfg[rotate] * 90).to_string()));
        }
        if changed(color) {
            s.profile = Profile::ALL[cfg[color]];
            s.profile.apply(m);
        }
        if changed(prefetch) || s.hdd && changed(workload) {
            m.set(
                "demuxer-readahead-secs",
                &Value::Str(crate::session::drive::ahead(&cfg, s.hdd, s.scrubbing).into()),
            );
        }
        // Keep the normal playback path identical until a field is changed.
        for (field, name, values) in [
            (
                cache,
                "demuxer-max-bytes",
                &["160MiB", "320MiB", "640MiB"][..],
            ),
            (
                reverse_cache,
                "demuxer-max-back-bytes",
                &["80MiB", "160MiB", "320MiB"],
            ),
            (deinterlace, "deinterlace", &["no", "auto", "yes"]),
            (
                sync_mode,
                "video-sync",
                &[
                    "audio",
                    "display-resample",
                    "display-tempo",
                    "display-vdrop",
                ],
            ),
            (
                upsample,
                "scale",
                &["lanczos", "bilinear", "bicubic", "spline36", "ewa_lanczos"],
            ),
            (
                downsample,
                "dscale",
                &["hermite", "bilinear", "bicubic", "lanczos"],
            ),
            (
                chroma,
                "cscale",
                &["", "bilinear", "bicubic", "ewa_lanczos"],
            ),
            (
                tone,
                "tone-mapping",
                &["auto", "bt.2390", "bt.2446a", "reinhard", "hable", "spline"],
            ),
            (
                gamut,
                "gamut-mapping-mode",
                &["perceptual", "relative", "saturation", "clip"],
            ),
            (peak_detect, "hdr-compute-peak", &["auto", "yes", "no"]),
            (bits, "dither-depth", &["auto", "8", "10", "no"]),
            (
                video_range,
                "video-output-levels",
                &["auto", "full", "limited"],
            ),
            (
                channels,
                "audio-channels",
                &["auto-safe", "stereo", "5.1", "7.1"],
            ),
            (
                sample_rate,
                "audio-samplerate",
                &["0", "44100", "48000", "96000", "192000", "88200", "176400"],
            ),
            (audio_buffer, "audio-buffer", &AUDIO_BUFFERS),
            (replay_gain, "replaygain", &["no", "track", "album"]),
            (gapless, "gapless-audio", &["weak", "yes", "no"]),
            (sub_align, "sub-align-x", &["center", "left", "right"]),
            (sub_outline, "sub-outline-size", &["1.65", "0", "1", "4"]),
            (sub_blur, "sub-blur", &["0", "0.5", "1"]),
            (
                sub_delay,
                "sub-delay",
                &["-0.5", "-0.25", "0", "0.25", "0.5"],
            ),
            (
                video_zoom,
                "video-zoom",
                &["0", "0.321928", "0.584963", "1", "2", "3"],
            ),
            (pan_fit, "panscan", &["0", "1"]),
        ] {
            if changed(field) {
                m.set(name, &Value::Str(values[cfg[field]].into()));
            }
        }
        if s.profile == Profile::Hdr && (changed(color) || changed(hdr_white)) {
            m.set(
                "target-peak",
                &Value::Str(["1000", "400", "600", "1500", "2000", "4000"][cfg[hdr_white]].into()),
            );
        }
        for (field, name) in [
            (exclusive, "audio-exclusive"),
            (normalize_mix, "audio-normalize-downmix"),
            (interpolation, "interpolation"),
        ] {
            if changed(field) {
                m.set(name, &Value::Flag(cfg.flag(field)));
            }
        }
        // libmpv reports "no" for the native format but rejects that value
        // on a live handle. Leave the fresh handle untouched for automatic.
        if first && cfg[audio_format] != 0 {
            m.set(
                "audio-format",
                &Value::Str(["", "s16", "s32", "float"][cfg[audio_format]].into()),
            );
        } else if !first && changed(audio_format) {
            s.notice = Some("采样格式将在重启 PvPlayer 后生效".into());
        }
        if changed(alpha) {
            s.backdrop(Backdrop::ALL[cfg[alpha]]);
        }
        if !first && (s.seq.is_some() || s.scan.is_some()) {
            let reload = [
                img_rate,
                img_space,
                img_prim,
                img_blend,
                img_display,
                img_detect,
                img_alpha,
                img_gap,
                img_cache,
            ]
            .into_iter()
            .any(changed);
            if reload {
                s.reload_sequence();
            } else if changed(img_ev) {
                if s.ready
                    && self.creator.shader.is_none()
                    && let Some(seq) = s.seq.as_mut()
                    && seq.update_exposure(cfg[img_ev])
                {
                    let q = s.seq.as_ref().unwrap();
                    q.composite(s);
                    s.scopes.invalidate();
                    s.monitor.probe = None;
                } else {
                    s.reload_sequence();
                }
            }
        }
        if !cfg.flag(preview) {
            self.hide_preview();
        }
        self.refresh();
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Page(usize),
    Select(usize, usize),
    Reset,
    Ok,
    Cancel,
    Close,
    Apply,
    Search,
    Clear,
    Expand(usize),
    Bind(usize),
    KeyGroup(usize),
    Scroll,
    Category,
    CloseList,
    Author,
    Release,
}
struct Editor {
    canvas: Option<Canvas>,
    equalize: bool,
    page: usize,
    draft: Prefs,
    applied: Prefs,
    hits: Vec<(R, Hit)>,
    pressed: Option<Hit>,
    grab: i32,
    indicator: Option<(usize, f32, Instant)>,
    mouse: (i32, i32),
    anim: bool,
    focus: Option<usize>,
    binding: Option<Hit>,
    groups: [bool; KEY_GROUPS.len()],
    message: String,
    update_label: Option<String>,
    audio_dirty: bool,
    scale: f32,
    query: String,
    typing: bool,
    expanded: Option<usize>,
    menu_birth: Option<Instant>,
    menu_first: usize,
    menu_cursor: Option<usize>,
    menu_rows: usize,
    record: Option<usize>,
    number: Option<String>,
    offset: f32,
    target: f32,
    max: i32,
    positions: [f32; 13],
    last: Instant,
    w: i32,
    h: i32,
    move_from: f32,
    move_at: Instant,
}
impl Editor {
    fn new(draft: Prefs, page: usize, scale: f32) -> Self {
        Self {
            canvas: None,
            page,
            equalize: false,
            draft,
            applied: draft,
            hits: vec![],
            pressed: None,
            grab: 0,
            indicator: None,
            mouse: (-1, -1),
            anim: draft.flag(motion) && motion_allowed(),
            focus: None,
            binding: None,
            groups: [false; KEY_GROUPS.len()],
            message: String::new(),
            update_label: None,
            audio_dirty: false,
            scale,
            query: String::new(),
            typing: false,
            expanded: None,
            menu_birth: None,
            menu_first: 0,
            menu_cursor: None,
            menu_rows: 1,
            record: None,
            number: None,
            offset: 0.,
            target: 0.,
            max: 0,
            positions: [0.; 13],
            last: Instant::now(),
            w: WIDTH,
            h: HEIGHT,
            move_from: page as f32,
            move_at: Instant::now(),
        }
    }
    fn row(&self) -> i32 {
        // Pack a whole number of rows before the footer. Even the smallest
        // layout leaves a full title and description plus the divider.
        let space = (self.h - TOP - FOOT - 8).max(1);
        let (target, minimum) = if self.draft[compact] == 0 {
            (46, 43)
        } else {
            (58, 53)
        };
        let count = ((space + target / 2) / target).min(space / minimum).max(1);
        (space / count).max(minimum)
    }
    fn minimum(page: usize) -> (i32, i32) {
        if page == ABOUT {
            (412, 248)
        } else {
            (MIN_WIDTH, MIN_HEIGHT)
        }
    }
    fn visible_keys(&self) -> Vec<Hit> {
        let search = !self.query.is_empty();
        if self.page != 8 && !search {
            return vec![];
        }
        let q = search_key(&self.query);
        let matches = |name: &str| {
            !q.is_empty()
                && (search_key(name).contains(&q) || search_key(&locale::tr(name)).contains(&q))
        };
        let mut rows = Vec::new();
        // Prefer action names. A partial category match like "播放" or
        // "批注" should not bring back every unrelated action in that group.
        let has_name = search && KEYS.iter().any(|(name, _)| matches(name));
        for (group, &(name, items)) in KEY_GROUPS.iter().enumerate() {
            let start = rows.len();
            rows.push(Hit::KeyGroup(group));
            if !search && !self.groups[group] {
                continue;
            }
            let whole = !search || !has_name && (matches(name) || matches(PAGES[8].0));
            for &i in items {
                if whole
                    || matches(KEYS[i].0)
                    || matches(key_alias(i))
                    || if q.is_empty() {
                        keyname(self.draft.2[i]) == self.query
                    } else {
                        matches(&keyname(self.draft.2[i]))
                    }
                {
                    rows.push(Hit::Bind(i));
                }
            }
            if start + 1 == rows.len() && search {
                rows.pop();
            }
        }
        rows
    }
    fn visible(&self) -> Vec<usize> {
        let q = self.query.to_lowercase();
        if self.page == 8 && !q.is_empty() {
            return Vec::new();
        }
        let mut list = FIELDS
            .iter()
            .enumerate()
            .filter(|(i, f)| {
                if (band0 as usize..=band9 as usize).contains(i) {
                    return false;
                }
                if q.is_empty() {
                    f.page == self.page
                } else {
                    [f.title, f.desc, f.key, PAGES[f.page].0].iter().any(|s| {
                        s.to_lowercase().contains(&q) || locale::tr(s).to_lowercase().contains(&q)
                    })
                }
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        list.sort_by_key(|&i| match i {
            i if i == endpoint as usize => 0,
            i if i == refresh_ao as usize => 1,
            i if i == exclusive as usize => 2,
            i if i == channels as usize => 3,
            i if i == sample_rate as usize => 4,
            i if i == audio_format as usize => 5,
            i if i == bitstream as usize => 6,
            i if i == offset_ms as usize => 7,
            i if i == balance as usize || i >= mix as usize && i <= band9 as usize => 1000 + i,
            _ => 20 + i,
        });
        list
    }
    fn scroll(&mut self, n: f32) {
        self.target = (self.target + n).clamp(0., self.max as f32);
        if !self.anim {
            self.offset = self.target;
        }
    }
    fn scrollbar(&self) -> R {
        let full = self.h - TOP - FOOT;
        let grip = ((i64::from(full) * i64::from(full)) / i64::from((full + self.max).max(1)))
            .clamp(23, full.max(23) as i64) as i32;
        let travel = (full - grip).max(0);
        let y = TOP + (self.offset * travel as f32 / self.max.max(1) as f32).round() as i32;
        R(self.w - 14, y, 4, grip)
    }
    fn drag_scroll(&mut self, start: bool) {
        let R(_, y, _, h) = self.scrollbar();
        let travel = (self.h - TOP - FOOT - h).max(1);
        if start {
            // Keep the exact point grabbed on the thumb under the pointer.
            if (y..y + h).contains(&self.mouse.1) {
                self.grab = self.mouse.1 - y;
                self.target = self.offset;
                return;
            }
            self.grab = h / 2;
        }
        let distance = (self.mouse.1 - self.grab - TOP).clamp(0, travel);
        self.target = self.max as f32 * distance as f32 / travel as f32;
        self.offset = self.target;
    }
    fn finish_number(&mut self) {
        if let Some(n) = self.number.take()
            && let Ok(x) = n.parse::<i32>()
        {
            self.draft.3 = x.clamp(-5000, 5000);
        }
    }
    fn open_group(&mut self, group: usize, open: bool) {
        self.groups[group] = open;
        // Make room for the first actions even for a group at the bottom.
        if open
            && let Some(row) = self
                .visible_keys()
                .iter()
                .position(|h| *h == Hit::KeyGroup(group))
        {
            let y = self.visible().len() as i32 * self.row() + row as i32 * 40;
            let room = self.h - TOP - FOOT - 8;
            self.target = self.target.min(y as f32).max((y + 4 * 40 - room) as f32);
        }
    }
    fn select(&mut self, cmd: Hit) -> bool {
        self.message.clear();
        self.finish_number();
        self.typing = cmd == Hit::Search;
        self.record = None;
        self.binding = None;
        if !matches!(cmd, Hit::Expand(_) | Hit::Scroll) {
            self.expanded = None;
        }
        match cmd {
            Hit::Search => {
                if self.query.is_empty() {
                    self.positions[self.page] = self.target;
                }
                self.focus = None;
            }
            Hit::Scroll => {}
            Hit::CloseList => {}
            Hit::KeyGroup(group) => {
                self.open_group(group, !self.groups[group]);
                self.binding = Some(cmd);
                self.focus = None;
            }
            Hit::Bind(i) => {
                self.record = Some(i);
                self.message = "Delete 清除 · Esc 取消".into();
                self.binding = Some(cmd);
                self.focus = None;
            }
            Hit::Clear => {
                self.query.clear();
                self.target = self.positions[self.page];
                self.offset = self.target;
                self.focus = None;
            }
            Hit::Page(i) => {
                if self.query.is_empty() {
                    self.positions[self.page] = self.target;
                }
                self.move_from = self.nav_pos();
                self.move_at = Instant::now();
                self.page = i;
                self.query.clear();
                self.target = self.positions[i];
                self.offset = self.target;
                self.expanded = None;
                self.focus = None;
            }
            Hit::Expand(i) => {
                self.focus = Some(i);
                self.expanded = if self.expanded == Some(i) {
                    None
                } else {
                    Some(i)
                };
                // Stop any inertial scroll at the current pixel. The popup never
                // participates in sizing the page or scrolling the trigger.
                self.target = self.offset;
                self.menu_first = 0;
                self.menu_cursor = Some(self.selected(i));
            }
            Hit::Select(i, n) => {
                self.focus = Some(i);
                if i == workspace as usize {
                    self.draft[workspace] = n;
                    self.draft[guides] = if n == 1 { 3 } else { 0 };
                    self.draft[audio_meter] = (n == 3) as usize;
                    self.draft[waveform] = matches!(n, 1 | 3) as usize;
                    self.draft[strip] = (n == 1) as usize;
                } else if i == endpoint as usize {
                    if let Some((id, _)) = devices().get(n) {
                        self.draft.1 = device_id(id);
                    }
                } else if i == eq as usize {
                    self.equalize = true;
                } else if i == refresh_ao as usize {
                    APP.with(|a| {
                        if let Some(app) = a.borrow().as_ref() {
                            app.session.m.get(
                                43,
                                "audio-device-list",
                                pvplayer::mpv::sys::MPV_FORMAT_NODE,
                            );
                            app.session.m.get(
                                45,
                                "audio-out-params",
                                pvplayer::mpv::sys::MPV_FORMAT_NODE,
                            );
                        }
                    });
                    self.message = "正在刷新设备".into();
                } else if i == offset_ms as usize {
                    self.number = Some(String::new());
                } else if i == fetch_update as usize {
                    APP.with(|a| {
                        if let Some(app) = a.borrow().as_ref() {
                            app.background(|| crate::integration::updates(true, true));
                        }
                    });
                    self.message.clear();
                } else if [format_manage, format_default, checknow]
                    .iter()
                    .any(|v| *v as usize == i)
                {
                    self.message = crate::integration::launch(if i == checknow as usize {
                        "updates"
                    } else if i == format_manage as usize {
                        "manage"
                    } else {
                        "defaults"
                    });
                } else {
                    self.draft.0[i] = n;
                }
            }
            Hit::Category => {
                let original = self.draft;
                for (i, f) in FIELDS.iter().enumerate() {
                    if f.page == self.page {
                        self.draft.0[i] = f.default;
                    }
                }
                if self.page == 7 {
                    self.draft.1 = 0;
                    self.draft.3 = 0;
                    self.draft.4 = Default::default();
                }
                if self.page == 8 {
                    self.draft.2 = Prefs::default().2;
                }
                if self.draft != original {
                    self.message = "当前分类已重置，应用后保存".into();
                }
            }
            Hit::Reset => {
                self.draft = Prefs::default();
                self.message = "全部重置，应用后保存".into();
            }
            Hit::Release => {
                if integration::snapshot().latest.is_some() {
                    integration::launch("updates");
                } else {
                    integration::check_about();
                }
            }
            Hit::Author => unsafe {
                ShellExecuteW(
                    null_mut(),
                    wide("open").as_ptr(),
                    wide(integration::PROJECT).as_ptr(),
                    null(),
                    null(),
                    SW_SHOWNORMAL,
                );
            },
            Hit::Close | Hit::Cancel => return true,
            Hit::Ok | Hit::Apply => {
                if let Err(err) = self.draft.save() {
                    self.message = format!("保存失败 {err}");
                    return false;
                }
                self.applied = self.draft;
                APP.with(|a| {
                    if let Some(app) = a.borrow_mut().as_mut() {
                        app.apply_prefs(self.draft, false);
                        equalizer::end_preview(app);
                    }
                });
                self.message = "已应用".into();
                return cmd == Hit::Ok;
            }
        }
        self.anim = self.draft.flag(motion) && motion_allowed();
        false
    }
    fn character(&mut self, ch: char) {
        if let Some(n) = &mut self.number {
            if ch == '\u{8}' {
                n.pop();
            } else if (ch.is_ascii_digit() || ch == '-' && n.is_empty()) && n.len() < 5 {
                n.push(ch);
            }
        } else if self.typing {
            let previous = self.query.is_empty();
            if ch == '\u{8}' {
                self.query.pop();
            } else if !ch.is_control() && self.query.chars().count() < 32 {
                self.query.push(ch);
            } else {
                return;
            }
            if previous && !self.query.is_empty() {
                self.positions[self.page] = self.target;
            }
            self.focus = None;
            self.expanded = None;
            self.target = if self.query.is_empty() {
                self.positions[self.page]
            } else {
                0.
            };
            self.offset = self.target;
        }
    }
    fn settle(&mut self) {
        self.indicator = None;
        self.menu_birth = None;
        self.move_from = self.page as f32;
        self.offset = self.target;
    }
    fn key(&mut self, k: usize) -> bool {
        let close = self.handle_key(k);
        self.settle();
        close
    }
    fn shortcut(&mut self, k: usize, ctrl: bool, shift: bool) -> bool {
        if self.record.is_some() {
            return self.key(chord(k, ctrl, shift, false) as usize);
        }
        if self.page != ABOUT && self.record.is_none() {
            if ctrl && k == 70 {
                self.select(Hit::Search);
                self.settle();
                return false;
            }
            if shift && k == 9 && self.expanded.is_none() {
                self.finish_number();
                self.typing = false;
                self.navigate(-1, true);
                self.settle();
                return false;
            }
        }
        self.key(k)
    }
    fn navigate(&mut self, direction: i32, tab: bool) {
        let rows = self.visible();
        let bindings = self.visible_keys();
        let count = rows.len() + bindings.len();
        let at = self
            .binding
            .and_then(|i| {
                bindings
                    .iter()
                    .position(|&b| b == i)
                    .map(|j| rows.len() + j)
            })
            .or_else(|| self.focus.and_then(|f| rows.iter().position(|&i| i == f)));
        if at.is_none() && !tab && self.query.is_empty() {
            let page = (self.page as i32 + direction).rem_euclid(PAGES.len() as i32);
            self.select(Hit::Page(page as usize));
            return;
        }
        let mut index = at.map_or_else(
            || if direction > 0 { 0 } else { count as i32 - 1 },
            |i| i as i32 + direction,
        );
        // During search, group titles are context, not extra Tab stops.
        if !self.query.is_empty() {
            while index >= rows.len() as i32
                && matches!(
                    bindings.get(index as usize - rows.len()),
                    Some(Hit::KeyGroup(_))
                )
            {
                index += direction;
            }
        }
        self.focus = None;
        self.binding = None;
        if !(0..count as i32).contains(&index) {
            self.typing = !self.query.is_empty();
            return;
        }
        let (y, h) = if let Some(&i) = rows.get(index as usize) {
            self.focus = Some(i);
            (index * self.row(), self.row())
        } else {
            let i = index as usize - rows.len();
            self.binding = Some(bindings[i]);
            (rows.len() as i32 * self.row() + i as i32 * 40, 40)
        };
        self.target = self
            .target
            .min(y as f32)
            .max((y + h + 8 - (self.h - TOP - FOOT)) as f32);
    }
    fn handle_key(&mut self, k: usize) -> bool {
        if self.page == ABOUT {
            match k {
                9 | 37 | 39 => {
                    self.focus = Some(usize::from(
                        self.focus == Some(0) && integration::snapshot().progress.is_none(),
                    ))
                }
                13 | 32 => {
                    if let Some(i) = self.focus {
                        if i == 1 && integration::snapshot().progress.is_some() {
                            return false;
                        }
                        return self.select(if i == 0 { Hit::Author } else { Hit::Release });
                    } else {
                        return k == 13;
                    }
                }
                27 => return true,
                _ => {}
            }
            return false;
        }
        if let Some(i) = self.record {
            if matches!(k & 255, 16..=18 | 160..=165) {
                return false;
            }
            self.message.clear();
            self.record = None;
            if k == 46 {
                self.draft.2[i] = 0;
            } else if bindable(k as u16) {
                if let Some(j) = self.draft.2.iter().position(|v| *v as usize == k) {
                    self.draft.2.swap(i, j);
                    if i != j {
                        self.message =
                            format!("{} · {}", locale::tr("已交换快捷键"), locale::tr(KEYS[j].0));
                    }
                } else {
                    self.draft.2[i] = k as u16;
                }
            } else if k != 27 {
                self.message = "该按键不可用".into();
            }
            return false;
        }
        if self.number.is_some() {
            if k == 27 {
                self.number = None;
            } else if k == 13 || k == 9 {
                self.finish_number();
                if k == 9 {
                    self.navigate(1, true);
                }
            }
            return false;
        }
        if self.typing {
            if k == 27 {
                self.select(Hit::Clear);
            } else if matches!(k, 9 | 13 | 38 | 40) {
                self.typing = false;
                self.navigate(if k == 38 { -1 } else { 1 }, true);
            }
            return false;
        }
        if let Some(i) = self.expanded {
            let len = Self::options(i).len().max(1);
            let old = self
                .menu_cursor
                .unwrap_or_else(|| self.selected(i))
                .min(len - 1);
            let position = match k {
                27 | 9 => return self.select(Hit::CloseList),
                13 | 32 => return self.select(Hit::Select(i, old)),
                38 => (old + len - 1) % len,
                40 => (old + 1) % len,
                36 => 0,
                35 => len - 1,
                33 => old.saturating_sub(self.menu_rows),
                34 => (old + self.menu_rows).min(len - 1),
                _ => return false,
            };
            self.menu_cursor = Some(position);
            return false;
        }
        match k {
            13 | 32 if self.binding.is_some() => {
                return self.select(self.binding.unwrap());
            }
            37 | 39 if matches!(self.binding, Some(Hit::KeyGroup(_))) => {
                if let Some(Hit::KeyGroup(group)) = self.binding {
                    self.open_group(group, k == 39);
                }
            }
            13 | 32
                if self
                    .focus
                    .is_some_and(|i| i != endpoint as usize && FIELDS[i].options.len() == 1) =>
            {
                let i = self.focus.unwrap();
                if i == fetch_update as usize && integration::snapshot().progress.is_some() {
                    return false;
                }
                return self.select(Hit::Select(i, 0));
            }
            13 | 32 | 115
                if self
                    .focus
                    .is_some_and(|i| self.hits.iter().any(|v| v.1 == Hit::Expand(i))) =>
            {
                return self.select(Hit::Expand(self.focus.unwrap()));
            }
            27 if !self.query.is_empty() => return self.select(Hit::Clear),
            27 => return true,
            13 => return self.select(Hit::Ok),
            33 | 34 => self.scroll((self.h - 186) as f32 * if k == 33 { -1. } else { 1. }),
            9 | 38 | 40 => self.navigate(if k == 38 { -1 } else { 1 }, k == 9),
            37 | 39 | 32 => {
                if let Some(i) = self.focus {
                    let count = if i == endpoint as usize {
                        devices().len()
                    } else if FIELDS[i].options.len() == 1 {
                        // Left/right must never invoke commands such as
                        // downloading a release or opening a system setting.
                        return false;
                    } else {
                        Prefs::choices(i, &FIELDS[i])
                    };
                    let old = self.selected(i);
                    return self.select(Hit::Select(
                        i,
                        (old + if k == 37 { count - 1 } else { 1 }) % count,
                    ));
                }
            }
            _ => {}
        }
        false
    }
    fn hit(&self) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.hit(self.mouse))
            .map(|e| e.1)
    }
    fn hover(&self) -> (Option<Hit>, Option<i32>) {
        let pane = R(
            SIDEBAR + 18,
            TOP,
            self.w - SIDEBAR - 42,
            self.h - TOP - FOOT,
        );
        let row = (self.expanded.is_none() && self.page != ABOUT && pane.hit(self.mouse))
            .then(|| (self.mouse.1 + self.offset.round() as i32 - TOP - 4).div_euclid(self.row()));
        (self.hit(), row)
    }
    fn indicator_pos(&self, i: usize, index: usize) -> f32 {
        let target = index as f32;
        if let Some((field, origin, at)) = self.indicator
            && self.anim
            && i == field
        {
            return origin
                + (target - origin) * theme::ease_out((at.elapsed().as_secs_f32() / 0.16).min(1.));
        }
        target
    }
    fn nav_pos(&self) -> f32 {
        let t = if self.anim {
            theme::ease_move((self.move_at.elapsed().as_secs_f32() / 0.19).min(1.))
        } else {
            1.
        };
        self.move_from + (self.page as f32 - self.move_from) * t
    }
    fn action_btn(&mut self, c: &Canvas, r: R, st: &str, a: Hit) {
        if a == Hit::Apply && self.draft == self.applied && self.number.is_none() {
            c.round(r, 6, c.p.chip);
            c.text(r, st, -13, c.p.faint, true);
            return;
        }
        self.hits.push((r, a));
        let primary = a == Hit::Ok;
        let hot = self.expanded.is_none() && r.hit(self.mouse);
        let binding = self.binding == Some(a);
        if binding {
            c.outline(r, c.p.accent);
        }
        c.round(
            r,
            8,
            if self.pressed == Some(a) && hot {
                view::blend(if primary { c.p.accent } else { c.p.active }, c.p.ink, 0.16)
            } else if primary {
                view::blend(c.p.accent, c.p.ink, if hot { 0.09 } else { 0. })
            } else if hot || binding {
                c.p.active
            } else {
                c.p.chip
            },
        );
        c.text(
            r,
            st,
            -13,
            if primary {
                c.p.on
            } else if hot || binding {
                c.p.accent
            } else {
                c.p.ink
            },
            true,
        );
    }
    fn text_button(&mut self, c: &Canvas, r: R, title: &str, hit: Hit) {
        let hot = self.expanded.is_none() && r.hit(self.mouse);
        if hot {
            c.round(
                r,
                4,
                if self.pressed == Some(hit) {
                    c.p.active
                } else {
                    c.p.hot
                },
            );
        }
        c.text(r, title, 13, if hot { c.p.accent } else { c.p.dim }, true);
        self.hits.push((r, hit));
    }
    fn close_button(&mut self, c: &Canvas) {
        let r = R(self.w - 42, 6, 36, 32);
        let hot = self.expanded.is_none() && r.hit(self.mouse);
        c.close_button(r, hot, self.pressed == Some(Hit::Close));
        self.hits.push((r, Hit::Close));
    }
    fn selected(&self, i: usize) -> usize {
        if i == endpoint as usize {
            devices()
                .iter()
                .position(|d| device_id(&d.0) == self.draft.1)
                .unwrap_or(0)
        } else {
            self.draft.0[i]
        }
    }
    fn options(i: usize) -> Vec<String> {
        if i == endpoint as usize {
            devices().into_iter().map(|d| d.1).collect()
        } else {
            FIELDS[i].options.iter().map(|s| s.to_string()).collect()
        }
    }
    fn menu_scroll(&mut self, i: usize, delta: isize) {
        self.menu_first = self
            .menu_first
            .saturating_add_signed(delta)
            .min(Self::options(i).len().saturating_sub(self.menu_rows));
        self.menu_cursor = None;
    }
    fn paint_choices(&mut self, c: &Canvas, i: usize) {
        use view::kit::{LG, MD, MONO, SM, TEXT, XS, XXL, XXS};
        let Some(&(R(x, y, w, h), _)) = self.hits.iter().find(|v| v.1 == Hit::Expand(i)) else {
            self.expanded = None;
            return;
        };
        let names = Self::options(i);
        let below = self.h - y - h - SM - XS;
        let above = y - SM - XS;
        let flip = below < names.len().min(8) as i32 * XXL + SM && above > below;
        let space = if flip { above } else { below };
        let count = names.len().min(8).min(((space - SM) / XXL).max(1) as usize);
        self.menu_rows = count;
        if let Some(k) = self.menu_cursor {
            self.menu_first = self.menu_first.min(k).max((k + 1).saturating_sub(count));
        }
        self.menu_first = self.menu_first.min(names.len().saturating_sub(count));
        let height = count as i32 * XXL + SM;
        let top = if flip { y - XS - height } else { y + h + XS };
        let current = self.selected(i);
        self.hits.push((R(0, 0, self.w, self.h), Hit::CloseList));
        let clip = Self::choice_clip(
            R(x - XXS, top - XXS, w + XS, height + XS),
            flip,
            self.menu_birth.filter(|_| self.anim).map(|t| t.elapsed()),
        );
        // Integer clipping quickly reaches its final pixel. Subsequent paints
        // can skip both GDI+ flush barriers and the saved DC.
        let settled = clip.3 == height + XS;
        if settled {
            self.menu_birth = None;
        }
        let mut paint = || {
            let menu = R(x, top, w, height);
            c.outline(menu, c.p.track);
            c.round(menu, SM, c.p.flyout);
            for (n, name) in names.iter().enumerate().skip(self.menu_first).take(count) {
                let row = R(
                    x + XS,
                    top + XS + (n - self.menu_first) as i32 * XXL,
                    w - SM,
                    XXL,
                );
                let selected = n == current;
                let keyboard = self.menu_cursor == Some(n);
                let hover = row.hit(self.mouse) || keyboard;
                if hover || selected {
                    c.round(row, SM - XXS, if selected { c.p.active } else { c.p.hot });
                }
                if keyboard && !selected {
                    c.pill(R(row.0 + XXS, row.1 + SM, 3, LG), c.p.accent);
                }
                let tint = if selected { c.p.accent } else { c.p.ink };
                let label = R(x + MD, row.1, w - 3 * LG, XXL);
                if i == endpoint as usize && n > 0 {
                    c.raw_text(label, name, MONO, tint, false);
                } else {
                    c.text(label, name, MONO, tint, false);
                }
                if selected {
                    c.glyph(icons::CHECK, x + w - LG - XS, row.1 + LG, TEXT, tint);
                }
                self.hits.push((row, Hit::Select(i, n)));
            }
            if count < names.len() {
                let track = height - SM;
                let knob = (track * count as i32 / names.len() as i32).max(LG);
                let dy = (track - knob) * self.menu_first as i32 / (names.len() - count) as i32;
                c.pill(R(x + w - XS, top + XS + dy, XXS, knob), c.p.faint);
            }
        };
        if settled {
            paint();
        } else {
            c.with_clip(clip, paint);
        }
    }
    fn choice_clip(r: R, flip: bool, age: Option<Duration>) -> R {
        let p = age.map_or(1., |dt| reveal::progress(dt, reveal::POPUP_MS));
        let visible = (r.3 as f32 * (0.95 + 0.05 * p)).round() as i32;
        R(
            r.0,
            if flip { r.1 + r.3 - visible } else { r.1 },
            r.2,
            visible,
        )
    }
    fn paint(&mut self, c: &Canvas) {
        self.hits.clear();
        let (w, h) = (self.w, self.h);
        if self.page == ABOUT {
            c.rect(R(0, 0, w, h), c.p.floor);
            self.close_button(c);
            c.logo(w / 2, 48, 48);
            c.raw_text(
                R(16, 84, w - 32, 28),
                concat!("PvPlayer  ", env!("CARGO_PKG_VERSION")),
                -19,
                c.p.ink,
                true,
            );
            c.raw_text(R(16, 114, w - 32, 24), "Mengjing_moe", 13, c.p.dim, true);
            let link = R(24, 144, w - 48, 32);
            let status = R(24, 188, w - 48, 36);
            let state = integration::snapshot();
            let title = state.about_text();
            let tag = state.latest;
            for (i, (r, a)) in [(link, Hit::Author), (status, Hit::Release)]
                .into_iter()
                .enumerate()
            {
                if i == 1 && state.progress.is_some() {
                    continue;
                }
                let focus = self.focus == Some(i);
                if focus || r.hit(self.mouse) || (i == 1 && tag.is_some()) {
                    c.round(
                        r,
                        6,
                        if focus || (i == 1 && tag.is_some()) {
                            c.p.active
                        } else {
                            c.p.hot
                        },
                    );
                }
                self.hits.push((r, a));
            }
            c.raw_text(link, integration::PROJECT, 14, c.p.accent, true);
            if let Some(p) = state.progress {
                c.raw_text(R(16, 184, w - 32, 26), &title, 13, c.p.ink, true);
                transfer_bar(c, R(42, 218, w - 84, 4), p);
                return;
            }
            c.raw_text(
                status,
                &title,
                13,
                if tag.is_some() { c.p.accent } else { c.p.dim },
                true,
            );
            return;
        }
        let left = SIDEBAR;
        let mut x = left + 18;
        let top = TOP;
        let bottom = h - FOOT;
        let rows = self.visible();
        let keys = self.visible_keys();
        let height = self.row();
        self.max =
            (rows.len() as i32 * height + keys.len() as i32 * 40 - (bottom - top) + 8).max(0);
        self.target = self.target.clamp(0., self.max as f32);
        let dt = self.last.elapsed().as_secs_f32().clamp(0.001, 0.045);
        self.last = Instant::now();
        self.offset += (self.target - self.offset) * (1. - (-28. * dt).exp());
        if !self.anim || (self.offset - self.target).abs() < 0.45 {
            self.offset = self.target;
        }
        self.offset = self.offset.clamp(0., self.max as f32);
        let mut y = top + 4 - self.offset.round() as i32;
        c.rect(R(0, 0, w, h), c.p.floor);
        c.rect(R(0, 0, left, h), c.p.bar);
        let icons = [
            icons::DESKTOP,
            icons::AIM,
            icons::PLAY_CIRCLE,
            icons::FIELD_TIME,
            icons::FONT_SIZE,
            icons::FILTER,
            icons::VIDEO_CAMERA,
            icons::SOUND,
            icons::THUNDERBOLT,
            icons::SLIDERS,
            icons::EYE,
            icons::SETTING,
            icons::PICTURE,
        ];
        let line = ((h - 128) / PAGES.len() as i32).clamp(22, 33);
        if self.query.is_empty() {
            c.round(
                R(
                    10,
                    85 + (line as f32 * self.nav_pos()).round() as i32,
                    170,
                    line - 2,
                ),
                8,
                c.p.active,
            );
        }
        for (i, (label, _)) in PAGES.iter().enumerate() {
            let sy = 85 + i as i32 * line;
            let r = R(10, sy, 170, line - 2);
            self.hits.push((r, Hit::Page(i)));
            let on = i == self.page && self.query.is_empty();
            if !on && r.hit(self.mouse) && self.expanded.is_none() {
                c.round(r, 8, c.p.hot);
            }
            let col = if on { c.p.accent } else { c.p.icon };
            let size = if line < 27 { 13 } else { 14 };
            c.glyph(icons[i], 30, r.mid().1, 15, col);
            c.text(
                R(48, sy, 130, line - 2),
                label,
                if on { -size } else { size },
                col,
                false,
            );
        }
        c.rect(R(0, 0, left, 82), c.p.bar);
        c.logo(27, 23, 26);
        c.text(R(48, 0, 134, 46), "PvPlayer", -15, c.p.ink, false);
        let search = R(11, 46, 168, 31);
        if self.typing || search.hit(self.mouse) {
            c.outline(search, if self.typing { c.p.accent } else { c.p.track });
        }
        c.round(search, 8, c.p.floor);
        self.hits.push((search, Hit::Search));
        let field = R(22, 46, 123, 31);
        if !self.typing && self.query.is_empty() {
            c.text(
                R(22, 46, 94, 31),
                if self.page == 8 {
                    "搜索快捷键"
                } else {
                    "搜索设置"
                },
                13,
                c.p.dim,
                false,
            );
            c.mono(R(116, 46, 58, 31), "Ctrl+F", 11, c.p.dim, true);
        } else if self.typing {
            c.name(field, &format!("{}│", self.query), 13, c.p.ink);
        } else {
            c.raw_text(field, &self.query, 13, c.p.ink, false);
        }
        if !self.query.is_empty() {
            let clear = R(148, 48, 28, 27);
            if clear.hit(self.mouse) {
                c.round(clear, 4, c.p.active);
            }
            c.glyph(icons::CLOSE, clear.mid().0, clear.mid().1, 11, c.p.icon);
            self.hits.push((clear, Hit::Clear));
        }
        c.rect(R(0, h - 41, left, 41), c.p.bar);
        let reset = R(13, h - 37, 163, 30);
        self.text_button(c, reset, "恢复全部默认", Hit::Reset);
        let width = w - x - 24;
        let control_w = (width * 42 / 100).clamp(182, 344);
        let cx = x + width - control_w - 12;
        let pane = R(x, top, width, bottom - top);
        c.round(pane, 12, c.p.layer);
        let page_start = self.hits.len();
        let inside = pane.hit(self.mouse) && self.expanded.is_none();
        let no_matches = !self.query.is_empty() && rows.is_empty() && keys.is_empty();
        for (n, i) in rows.into_iter().enumerate() {
            let field = &FIELDS[i];
            let sz = field.options.len();
            let idx = self.draft.0[i];
            let show =
                y + height > top && y < bottom && (self.offset != 0. || y + height <= bottom);
            let eligible = y + height / 2 >= top && y + height / 2 < bottom;
            let hot = inside && R(x, y, width, height).hit(self.mouse);
            if show {
                if hot || self.focus == Some(i) {
                    c.round(
                        R(x + 4, y, width - 8, height - 1),
                        8,
                        if hot { c.p.hot } else { c.p.floor },
                    );
                } else if n > 0 {
                    c.rect(R(x + 14, y, width - 28, 1), c.p.chip);
                }
                let center = y + height / 2;
                if self.focus == Some(i) {
                    c.pill(R(x + 4, center - 10, 3, 20), c.p.accent);
                }
                if i == fetch_update as usize
                    && let Some(progress) = integration::snapshot().progress
                {
                    c.text(
                        R(x + 15, center - 21, cx - x - 23, 22),
                        "正在下载",
                        -14,
                        c.p.ink,
                        false,
                    );
                    c.raw_text(
                        R(x + 15, center, cx - x - 23, 20),
                        &progress.volume(),
                        12,
                        c.p.dim,
                        false,
                    );
                    c.raw_text(
                        R(cx, center - 19, control_w, 22),
                        &progress.detail(),
                        13,
                        c.p.accent,
                        true,
                    );
                    transfer_bar(c, R(cx + 8, center + 9, control_w - 16, 4), progress);
                    y += height;
                    continue;
                }
                let detail = if i == refresh_ao as usize {
                    ACTUAL.with(|a| {
                        let value = a.borrow();
                        if value.is_empty() {
                            field.desc.to_owned()
                        } else {
                            value.clone()
                        }
                    })
                } else if i == fetch_update as usize {
                    crate::integration::update_status().unwrap_or_else(|| field.desc.into())
                } else {
                    field.desc.to_string()
                };
                let text_w = if sz == 0 { width - 80 } else { cx - x - 23 };
                c.text(
                    R(x + 15, center - 21, text_w, 22),
                    field.title,
                    -14,
                    c.p.ink,
                    false,
                );
                c.text(R(x + 15, center, text_w, 20), &detail, 12, c.p.dim, false);
                if sz == 0 {
                    let state = self.indicator_pos(i, idx).clamp(0., 1.);
                    let right = x + width - 17;
                    let track = view::blend(c.p.track, c.p.dim, if c.p.dark { 0.12 } else { 0.35 });
                    let knob = if c.p.dark { c.p.icon } else { c.p.bar };
                    c.pill(
                        R(right - 36, center - 10, 36, 20),
                        view::blend(track, c.p.accent, state),
                    );
                    c.circle(
                        right - 26 + (state * 16.).round() as i32,
                        center,
                        8,
                        view::blend(knob, c.p.on, state),
                    );
                    if eligible {
                        self.hits
                            .push((R(x, y, width, height), Hit::Select(i, 1 - idx)));
                    }
                } else if i != language as usize
                    && (2..=4).contains(&sz)
                    && field.options.iter().all(|s| {
                        c.text_width(&locale::tr(s), 13, false) + 11 <= control_w / sz as i32
                    })
                {
                    c.round(R(cx, center - 15, control_w, 30), 8, c.p.chip);
                    let dx = (self.indicator_pos(i, idx) * control_w as f32 / sz as f32) as i32;
                    c.round(
                        R(cx + dx + 2, center - 13, control_w / sz as i32 - 3, 26),
                        5,
                        c.p.selected,
                    );
                    for (j, title) in field.options.iter().enumerate() {
                        let x0 = cx + j as i32 * control_w / sz as i32;
                        let r = R(x0 + 2, center - 13, control_w / sz as i32 - 3, 26);
                        if j != idx && inside && r.hit(self.mouse) {
                            c.round(
                                r,
                                5,
                                if self.pressed == Some(Hit::Select(i, j)) {
                                    c.p.active
                                } else {
                                    c.p.hot
                                },
                            );
                        }
                        c.text(
                            r,
                            title,
                            13,
                            if j == idx { c.p.accent } else { c.p.icon },
                            true,
                        );
                        if eligible {
                            self.hits.push((r, Hit::Select(i, j)));
                        }
                    }
                } else {
                    let r = R(cx, center - 15, control_w, 30);
                    let drop = i == endpoint as usize || sz > 1;
                    let text = if i == eq as usize {
                        if self.draft.flag(eq) {
                            "已开启 · 调整…".into()
                        } else {
                            "已旁通 · 调整…".into()
                        }
                    } else if i == endpoint as usize {
                        devices()
                            .into_iter()
                            .find(|d| device_id(&d.0) == self.draft.1)
                            .map_or("设备离线 · 系统默认".into(), |d| d.1)
                    } else if i == offset_ms as usize {
                        self.number
                            .as_ref()
                            .map_or_else(|| format!("{} ms", self.draft.3), |n| format!("{n}│"))
                    } else {
                        field
                            .options
                            .get(idx)
                            .unwrap_or(&field.options[0])
                            .to_string()
                    };
                    let editing = self.expanded == Some(i)
                        || (i == offset_ms as usize && self.number.is_some());
                    if editing {
                        c.outline(r, c.p.accent);
                    }
                    c.round(
                        r,
                        7,
                        if editing || r.hit(self.mouse) && self.pressed == Some(Hit::Select(i, 0)) {
                            c.p.active
                        } else if inside && r.hit(self.mouse) {
                            c.p.hot
                        } else {
                            c.p.chip
                        },
                    );
                    let label = R(cx + 12, r.1, control_w - if drop { 36 } else { 24 }, 30);
                    if i == endpoint as usize && self.selected(i) > 0 {
                        c.raw_text(label, &text, 13, c.p.ink, false);
                    } else {
                        c.text(
                            label,
                            &text,
                            13,
                            if drop { c.p.ink } else { c.p.accent },
                            false,
                        );
                    }
                    if drop {
                        c.glyph(icons::DOWN, cx + control_w - 16, center, 11, c.p.icon);
                    }
                    if eligible {
                        self.hits.push((
                            r,
                            if drop {
                                Hit::Expand(i)
                            } else {
                                Hit::Select(i, 0)
                            },
                        ));
                    }
                }
            }
            y += height;
        }
        for (line, &hit) in keys.iter().enumerate() {
            if y + 20 >= top && y + 20 < bottom {
                let r = R(x + 5, y + 2, width - 10, 36);
                let active = self.binding == Some(hit);
                let hot = inside && r.hit(self.mouse);
                match hit {
                    Hit::KeyGroup(group) => {
                        let (name, members) = KEY_GROUPS[group];
                        let searching = !self.query.is_empty();
                        let open = searching || self.groups[group];
                        let count = if searching {
                            keys[line + 1..]
                                .iter()
                                .take_while(|h| matches!(h, Hit::Bind(_)))
                                .count()
                        } else {
                            members.len()
                        };
                        c.round(
                            r,
                            6,
                            if !searching && (active || hot) {
                                c.p.active
                            } else {
                                c.p.chip
                            },
                        );
                        if !searching {
                            self.hits.push((r, hit));
                            c.glyph(
                                if open { icons::DOWN } else { icons::RIGHT },
                                x + 23,
                                y + 20,
                                11,
                                if open { c.p.accent } else { c.p.dim },
                            );
                        }
                        let inset = if searching { 16 } else { 41 };
                        c.text(
                            R(x + inset, y, width - inset - 62, 40),
                            name,
                            -14,
                            if open { c.p.accent } else { c.p.ink },
                            false,
                        );
                        c.mono(
                            R(x + width - 57, y, 46, 40),
                            &count.to_string(),
                            12,
                            c.p.dim,
                            true,
                        );
                    }
                    Hit::Bind(i) => {
                        if hot || active {
                            c.round(r, 5, c.p.active);
                        }
                        // The whole row, including its label, starts recording.
                        self.hits.push((r, hit));
                        c.text(R(x + 26, y, width - 210, 40), KEYS[i].0, 14, c.p.ink, false);
                        self.action_btn(
                            c,
                            R(x + width - 180, y + 5, 164, 30),
                            &if self.record == Some(i) {
                                "按下新键…".into()
                            } else {
                                keyname(self.draft.2[i])
                            },
                            hit,
                        );
                    }
                    _ => unreachable!(),
                }
            }
            y += 40;
        }
        // The header and footer cover partially scrolled rows. Their blank
        // space must never trigger a switch or a binding beneath them.
        for (r, _) in &mut self.hits[page_start..] {
            *r = r.intersect(pane).unwrap_or_default();
        }
        if no_matches {
            c.text(pane, "没有匹配的选项", 14, c.p.dim, true);
        }
        c.rect(R(left, 0, w - left, top), c.p.floor);
        c.rect(R(left, bottom, w - left, h - bottom), c.p.floor);
        c.rect(R(left, 0, 1, h), c.p.track);
        c.text(
            R(x + 3, 9, 230, 28),
            "PvPlayer    /    偏好设置",
            12,
            c.p.dim,
            false,
        );
        c.text(
            R(x + 2, 37, width - 124, 38),
            if self.query.is_empty() {
                PAGES[self.page].1
            } else {
                "搜索结果"
            },
            -21,
            c.p.ink,
            false,
        );
        self.close_button(c);
        if self.query.is_empty() {
            let r = R(w - 134, 46, 107, 31);
            self.text_button(c, r, "重置此分类", Hit::Category);
        }
        if self.max > 0 {
            let full = bottom - top;
            let track = R(w - 23, top, 18, full);
            c.pill(
                self.scrollbar(),
                if self.pressed == Some(Hit::Scroll) || track.hit(self.mouse) {
                    c.p.accent
                } else {
                    c.p.faint
                },
            );
            self.hits.push((track, Hit::Scroll));
        }
        x += 3;
        let btn_width = ((w - x) / 7).clamp(72, 86);
        let action_x = w - 25 - 3 * btn_width - 16;
        c.text(
            R(x, h - 50, (action_x - x - 8).max(36), 34),
            &self.message,
            12,
            if self.message.starts_with("保存失败") {
                c.p.danger
            } else {
                c.p.accent
            },
            false,
        );
        for (i, (label, act)) in [
            ("取消", Hit::Cancel),
            ("应用", Hit::Apply),
            ("确定", Hit::Ok),
        ]
        .into_iter()
        .enumerate()
        {
            self.action_btn(
                c,
                R(action_x + i as i32 * (btn_width + 8), h - 50, btn_width, 34),
                label,
                act,
            );
        }
        if let Some(i) = self.expanded {
            self.paint_choices(c, i)
        }
    }
}
thread_local! {static EDITOR:RefCell<Option<Editor>>=const{RefCell::new(None)};}
pub fn open(owner: HWND, draft: Prefs, page: usize) {
    if page > ABOUT || EDITOR.with(|e| e.borrow().is_some()) {
        return;
    }
    unsafe {
        let name = wide("PvPlayer.Options");
        let module = GetModuleHandleW(null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(dialog),
            lpszClassName: name.as_ptr(),
            hInstance: module,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        RegisterClassW(&class);
        let work = monitor(owner).rcWork;
        let minimum = Editor::minimum(page);
        let desired = if page == ABOUT {
            minimum
        } else {
            (WIDTH, HEIGHT)
        };
        let mut r = work;
        GetWindowRect(owner, &mut r);
        let d = skin::DialogLayout::fit(work, r, GetDpiForWindow(owner), desired, minimum);
        let mut editor = Editor::new(draft, page, d.scale);
        editor.w = (d.w as f32 / d.scale).round() as i32;
        editor.h = (d.h as f32 / d.scale).round() as i32;
        EDITOR.with(|e| e.replace(Some(editor)));
        let win = CreateWindowExW(
            0,
            name.as_ptr(),
            wide(if page == ABOUT {
                "PvPlayer".to_owned()
            } else {
                format!("{} · PvPlayer", locale::tr("选项"))
            })
            .as_ptr(),
            WS_POPUP,
            d.x,
            d.y,
            d.w,
            d.h,
            owner,
            null_mut(),
            module,
            null(),
        );
        if win.is_null() {
            EDITOR.with(|e| e.take());
            return;
        }
        skin::frame(win, false);
        EnableWindow(owner, 0);
        if !cfg!(test) {
            ShowWindow(win, SW_SHOW);
            SetFocus(win);
        }
        if page == ABOUT {
            integration::check_about();
        } else {
            SetTimer(win, 1, 16, None);
        }
        SetTimer(win, 2, 250, None);
    }
}
fn preview_theme(theme: usize, owner: HWND, dialog: HWND) {
    skin::select(theme);
    skin::frame(dialog, false);
    skin::frame(owner, false);
    unsafe {
        InvalidateRect(owner, null(), 0);
        InvalidateRect(dialog, null(), 0);
    }
}
unsafe extern "system" fn dialog(win: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        if let Some(result) = crate::frame_message(win, msg, w) {
            return result;
        }
        if msg == WM_CLOSE {
            let owner = GetWindow(win, GW_OWNER);
            EDITOR.with(|cell| {
                if let Some(e) = cell.borrow().as_ref() {
                    locale::select(e.applied[language]);
                    draw::set_font(e.applied[ui_size]);
                    preview_theme(e.applied[appearance], owner, win);
                }
            });
            equalizer::restore();
            EnableWindow(owner, 1);
            DestroyWindow(win);
            if !cfg!(test) {
                SetActiveWindow(owner);
            }
            EDITOR.with(|e| e.take());
            return 0;
        }
        let state = EDITOR.with(|cell| {
            let mut editor = cell.try_borrow_mut().ok()?;
            let e = editor.as_mut()?;
            let old_size = e.draft[ui_size];
            let old_theme = e.draft[appearance];
            let old_language = e.draft[language];
            let mut close = false;
            match msg {
                WM_DPICHANGED => {
                    let d = skin::DialogLayout::moved(
                        *(l as *const RECT),
                        w as u16 as u32,
                        (e.w, e.h),
                        Editor::minimum(e.page),
                    );
                    e.scale = d.scale;
                    SetWindowPos(
                        win,
                        null_mut(),
                        d.x,
                        d.y,
                        d.w,
                        d.h,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                WM_SIZE => {}
                WM_GETMINMAXINFO => {
                    if e.page == ABOUT {
                        return Some(0);
                    }
                    let m = &mut *(l as *mut MINMAXINFO);
                    m.ptMinTrackSize = POINT {
                        x: (MIN_WIDTH as f32 * e.scale).round() as i32,
                        y: (MIN_HEIGHT as f32 * e.scale).round() as i32,
                    };
                    return Some(0);
                }
                WM_ERASEBKGND => return Some(1),
                WM_NCHITTEST => {
                    let (x, y) = xy(l);
                    let mut p = POINT { x, y };
                    ScreenToClient(win, &mut p);
                    let (x, y) = ((p.x as f32 / e.scale) as i32, (p.y as f32 / e.scale) as i32);
                    let edge = match (x < 5, x > e.w - 6, y < 5, y > e.h - 6) {
                        (true, _, true, _) => HTTOPLEFT,
                        (_, true, true, _) => HTTOPRIGHT,
                        (true, _, _, true) => HTBOTTOMLEFT,
                        (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, _, _, _) => HTLEFT,
                        (_, true, _, _) => HTRIGHT,
                        (_, _, true, _) => HTTOP,
                        (_, _, _, true) => HTBOTTOM,
                        _ => 0,
                    };
                    if edge != 0 && e.page != ABOUT {
                        return Some(edge as isize);
                    }
                    return Some(if e.expanded.is_none()
                        && (p.y as f32) < 46. * e.scale
                        && (p.x as f32) < (e.w - 46) as f32 * e.scale
                    {
                        HTCAPTION
                    } else {
                        HTCLIENT
                    } as isize);
                }
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(win, &mut ps);
                    let mut r = RECT::default();
                    GetClientRect(win, &mut r);
                    e.w = (r.right as f32 / e.scale).round() as i32;
                    e.h = (r.bottom as f32 / e.scale).round() as i32;
                    let canvas = Canvas::reuse(e.canvas.take(), dc, (r.right, r.bottom), e.scale);
                    e.paint(&canvas);
                    canvas.present_region(dc, ps.rcPaint);
                    e.canvas = Some(canvas);
                    EndPaint(win, &ps);
                    return Some(0);
                }
                WM_THEMECHANGED | WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
                    e.anim = e.draft.flag(motion) && motion_allowed();
                    if !e.anim {
                        e.settle();
                    }
                    skin::select(e.draft[appearance]);
                    skin::frame(win, false);
                }
                WM_TIMER if w == 2 => {
                    let audio = std::mem::take(&mut e.audio_dirty);
                    if !audio && e.page != ABOUT && e.page != 0 && e.query.is_empty() {
                        return Some(0);
                    }
                    let status = integration::update_status();
                    if !audio && e.update_label == status {
                        return Some(0);
                    }
                    e.update_label = status;
                }
                WM_TIMER => {
                    if e.indicator
                        .is_some_and(|(_, _, t)| !e.anim || t.elapsed().as_millis() >= 160)
                    {
                        e.indicator = None;
                    }
                    if e.expanded.is_none()
                        || !e.anim
                        || e.menu_birth
                            .is_some_and(|t| t.elapsed() >= Duration::from_millis(reveal::POPUP_MS))
                    {
                        e.menu_birth = None;
                    }
                    if e.indicator.is_none()
                        && e.menu_birth.is_none()
                        && (!e.anim
                            || e.move_from == e.page as f32
                            || e.move_at.elapsed().as_millis() >= 190)
                        && (e.target - e.offset).abs() < 0.1
                    {
                        KillTimer(win, 1);
                    }
                }
                WM_CHAR => {
                    if let Some(ch) = char::from_u32(w as u32) {
                        e.character(ch);
                    }
                }
                WM_MOUSEWHEEL => {
                    let delta = (w >> 16) as i16 as f32 / 120.;
                    let (x, y) = xy(l);
                    let mut p = POINT { x, y };
                    ScreenToClient(win, &mut p);
                    e.mouse = (
                        (p.x as f32 / e.scale).floor() as i32,
                        (p.y as f32 / e.scale).floor() as i32,
                    );
                    if let Some(i) = e.expanded {
                        e.menu_scroll(i, (-delta * 3.).round() as isize);
                    } else if e.page != ABOUT && e.mouse.0 >= SIDEBAR {
                        e.scroll(-delta * (2 * e.row()) as f32);
                    } else {
                        return Some(0);
                    }
                    SetTimer(win, 1, 16, None);
                }
                MOUSE_LEAVE => e.mouse = (-1, -1),
                WM_CAPTURECHANGED => {
                    e.pressed = None;
                    e.mouse = (-1, -1);
                }
                WM_KILLFOCUS | WM_CANCELMODE | WM_RBUTTONDOWN => {
                    e.expanded = None;
                    e.pressed = None;
                    if GetCapture() == win {
                        ReleaseCapture();
                    }
                }
                WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => {
                    let (x, y) = xy(l);
                    let point = (
                        (x as f32 / e.scale).floor() as i32,
                        (y as f32 / e.scale).floor() as i32,
                    );
                    if msg == WM_MOUSEMOVE {
                        TrackMouseEvent(&mut TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: win,
                            dwHoverTime: 0,
                        });
                        if point == e.mouse {
                            return Some(0);
                        }
                    }
                    let old = e.hover();
                    e.mouse = point;
                    if msg == WM_MOUSEMOVE && e.pressed.is_none() && old == e.hover() {
                        return Some(0);
                    }
                    if msg == WM_LBUTTONDOWN {
                        e.target = e.offset;
                        e.pressed = e.hit();
                        SetCapture(win);
                    }
                    if e.pressed == Some(Hit::Scroll) {
                        e.drag_scroll(msg == WM_LBUTTONDOWN);
                    }
                    let touch = msg == WM_LBUTTONUP && crate::touch_message();
                    let pressed = if msg == WM_LBUTTONUP {
                        let was = e.pressed.take();
                        ReleaseCapture();
                        was
                    } else {
                        None
                    };
                    if let Some(hit) = pressed
                        && e.hit() == Some(hit)
                    {
                        if let Hit::Select(i, _) = hit
                            && e.anim
                            && i < e.draft.0.len()
                        {
                            e.indicator =
                                Some((i, e.indicator_pos(i, e.draft.0[i]), Instant::now()));
                        }
                        close = e.select(hit);
                        e.menu_birth =
                            (e.anim && e.expanded.is_some() && matches!(hit, Hit::Expand(_)))
                                .then(Instant::now);
                        if hit == Hit::Apply {
                            skin::frame(win, false);
                        }
                        SetTimer(win, 1, 16, None);
                    }
                    if touch {
                        e.mouse = (-1, -1);
                    }
                }
                WM_SYSKEYDOWN | WM_KEYDOWN
                    if e.record.is_some() && !(msg == WM_SYSKEYDOWN && w == 115) =>
                {
                    if l & (1 << 30) != 0 {
                        return Some(0);
                    }
                    close = e.key(chord(
                        w,
                        GetKeyState(17) < 0,
                        GetKeyState(16) < 0,
                        GetKeyState(18) < 0,
                    ) as usize);
                }
                WM_KEYDOWN => {
                    if matches!(w, 13 | 32) && l & (1 << 30) != 0 {
                        return Some(0);
                    }
                    close = e.shortcut(w, GetKeyState(17) < 0, GetKeyState(16) < 0);
                    KillTimer(win, 1);
                }
                _ => return None,
            }
            if std::mem::take(&mut e.equalize) {
                equalizer::open(win, e.draft);
            }
            if old_language != e.draft[language] {
                locale::select(e.draft[language]);
                InvalidateRect(GetWindow(win, GW_OWNER), null(), 0);
            }
            if old_size != e.draft[ui_size] {
                draw::set_font(e.draft[ui_size]);
                InvalidateRect(GetWindow(win, GW_OWNER), null(), 0);
            }
            if old_theme != e.draft[appearance] {
                preview_theme(e.draft[appearance], GetWindow(win, GW_OWNER), win);
            }
            if close {
                PostMessageW(win, WM_CLOSE, 0, 0);
            } else {
                InvalidateRect(win, null(), 0);
            }
            Some(0)
        });
        state.unwrap_or_else(|| DefWindowProcW(win, msg, w, l))
    }
}
#[cfg(test)]
pub(super) fn validate_layout(dc: HDC, folder: Option<&std::ffi::OsStr>) {
    if let Some(path) = folder {
        equalizer::snapshot(dc, PathBuf::from(path));
        let mut about = Editor::new(Prefs::default(), ABOUT, 1.);
        about.w = 412;
        about.h = 248;
        let c = Canvas::new(dc, (412, 248), 1.);
        about.paint(&c);
        crate::prompt::snapshot(dc, PathBuf::from(path));
        c.save_frame(PathBuf::from(path).join("about.bgr"));
        integration::with_sample_progress(|| {
            about.paint(&c);
            c.save_frame(PathBuf::from(path).join("about-download.bgr"));
            let mut e = Editor::new(Prefs::default(), 0, 1.);
            e.anim = false;
            let canvas = Canvas::new(dc, (WIDTH, HEIGHT), 1.);
            e.paint(&canvas);
            e.target = e.max as f32;
            e.paint(&canvas);
            canvas.save_frame(PathBuf::from(path).join("download.bgr"));
        });
        for lang in 1..4 {
            locale::select(lang);
            let mut e = Editor::new(Prefs::default(), 12, 1.);
            e.draft[language] = lang;
            let c = Canvas::new(dc, (WIDTH, HEIGHT), 1.);
            e.anim = false;
            e.paint(&c);
            c.save_frame(PathBuf::from(path).join(format!("seq-{lang}.bgr")));
        }
        locale::select(0);
    }
    let mut editor = Editor::new(Prefs::default(), 0, 1.);
    editor.anim = false;
    for page in 0..PAGES.len() {
        editor.select(Hit::Page(page));
        editor.anim = false;
        let c = Canvas::new(dc, (WIDTH, HEIGHT), 1.);
        editor.paint(&c);
        for (n, i) in editor.visible().into_iter().enumerate() {
            editor.target = (n as i32 * editor.row()).min(editor.max) as f32;
            editor.paint(&c);
            assert!(
                editor
                    .hits
                    .iter()
                    .any(|(_, h)| matches!(h,Hit::Select(k,_)|Hit::Expand(k) if *k==i)),
                "{}",
                FIELDS[i].key
            );
            if let Some(&(anchor, _)) = editor.hits.iter().find(|(_, h)| *h == Hit::Expand(i)) {
                let before = (editor.offset, editor.max);
                let saved = editor.draft;
                editor.select(Hit::Expand(i));
                editor.paint(&c);
                let choices: Vec<_> = editor
                    .hits
                    .iter()
                    .filter(|(_, h)| matches!(h,Hit::Select(k,_)if *k==i))
                    .collect();
                assert!(!choices.is_empty());
                for (r, _) in choices {
                    assert_eq!((r.0, r.2), (anchor.0 + 4, anchor.2 - 8));
                    assert!(r.1 >= anchor.1 + anchor.3 || r.1 + r.3 <= anchor.1);
                    assert!(r.1 >= 0 && r.1 + r.3 <= editor.h);
                }
                assert_eq!(before, (editor.offset, editor.max));
                assert_eq!(editor.target, editor.offset);
                editor.anim = false;
                if i == language as usize
                    && let Some(path) = folder
                {
                    c.save_frame(PathBuf::from(path).join("dropdown.bgr"))
                }
                editor.key(40);
                editor.key(27);
                editor.anim = false;
                assert_eq!(editor.draft, saved);
                assert!(editor.expanded.is_none());
            }
        }
        editor.target = 0.;
        editor.paint(&c);
        if let Some(path) = folder
            && matches!(page, 0 | 6 | 7 | 10 | 12)
        {
            c.save_frame(PathBuf::from(path).join(if page == 0 {
                "appearance.bgr"
            } else if page == 7 {
                "audio.bgr"
            } else if page == 12 {
                "sequence.bgr"
            } else if page == 10 {
                "studio.bgr"
            } else {
                "preferences.bgr"
            }));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequence_defaults_to_60_and_respects_saved_rates() {
        use crate::sequence::{RATE_LABELS, RATES};
        for data in ["", "img_rate=invalid", "img_rate=999", "motion=0"] {
            let rate = Prefs::parse(data)[img_rate];
            assert_eq!(RATES[rate], 60.);
            assert_eq!(RATE_LABELS[rate], "60");
        }
        for i in 0..RATES.len() {
            let mut cfg = Prefs::default();
            cfg[img_rate] = i;
            assert_eq!(Prefs::parse(&cfg.encode())[img_rate], i);
        }
    }
    #[test]
    fn migrate_only_legacy_24_once_and_keep_later_choices() {
        use crate::sequence::RATES;
        use std::fs;
        let dir = std::env::temp_dir().join(format!(
            "pv-migrate-rate-{}-{}",
            std::process::id(),
            std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("pvplayer-settings.ini");
        for (i, fps) in RATES.iter().copied().enumerate() {
            let data = format!("motion=0\r\nimg_rate={i}\r\nfuture_key=keep\r\n");
            fs::write(&path, &data).unwrap();
            let cfg = Prefs::read_from(&path).unwrap();
            assert!(!cfg.flag(motion));
            assert_eq!(RATES[cfg[img_rate]], if fps == 24. { 60. } else { fps });
            let after = fs::read_to_string(&path).unwrap();
            if fps == 24. {
                assert!(after.contains("future_key=keep\r\n"));
                assert!(after.contains(RATE_SCHEMA));
            } else {
                assert_eq!(after, data);
            }
            assert_eq!(Prefs::read_from(&path).unwrap(), cfg);
            assert_eq!(fs::read_to_string(&path).unwrap(), after);
        }
        fs::remove_file(&path).unwrap();
        let legacy = dir.join("mplayer-settings.ini");
        fs::write(&legacy, "img_rate=1\n").unwrap();
        let mut cfg = Prefs::read_from(&path).unwrap();
        assert_eq!(RATES[cfg[img_rate]], 60.);
        assert_eq!(fs::read_to_string(&legacy).unwrap(), "img_rate=1\n");
        cfg[img_rate] = 1;
        cfg.save_to(&path).unwrap();
        assert_eq!(RATES[Prefs::read_from(&path).unwrap()[img_rate]], 24.);
        fs::remove_file(path).unwrap();
        fs::remove_file(legacy).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn output_refresh_invalidates_pressed_device_rows() {
        let mut e = Editor::new(Prefs::default(), 7, 1.);
        let row = Hit::Select(endpoint as usize, 1);
        e.select(Hit::Expand(endpoint as usize));
        e.hits.push((R(0, 0, 120, 30), row));
        e.pressed = Some(row);
        e.message = "正在刷新设备".into();
        EDITOR.with(|cell| cell.replace(Some(e)));
        enumerate_outputs(&Value::List(vec![Value::Map(vec![(
            "name".into(),
            Value::Str("replacement".into()),
        )])]));
        let e = EDITOR.with(|cell| cell.take().unwrap());
        assert!(e.audio_dirty && e.message.is_empty());
        assert_eq!(e.expanded, None);
        assert_eq!(e.pressed, None);
        assert!(!e.hits.iter().any(|(_, hit)| *hit == row));
        assert_eq!(e.draft.choose(), "auto");
        OUTPUTS.with(|v| v.borrow_mut().clear());
    }
    #[test]
    fn command_rows_ignore_invalid_settings_but_keep_eq_power() {
        for (i, field) in FIELDS.iter().enumerate() {
            if field.options.len() == 1 {
                let cfg = Prefs::parse(&format!("{}=1", field.key));
                assert_eq!(cfg.0[i], usize::from(i == eq as usize), "{}", field.key);
            }
        }
    }
    #[test]
    fn arrows_never_invoke_single_action_rows() {
        let mut e = Editor::new(Prefs::default(), 7, 1.);
        for key in [offset_ms, eq] {
            e.focus = Some(key as usize);
            for arrow in [37, 39] {
                assert!(!e.key(arrow));
                assert!(!e.equalize && e.number.is_none());
            }
        }
        e.focus = Some(offset_ms as usize);
        assert!(!e.key(13));
        e.character('-');
        e.character('8');
        assert!(!e.key(13));
        assert_eq!(e.draft.3, -8);
        assert_eq!(e.applied.3, 0);
        assert!(!e.key(32));
        e.character('9');
        assert!(!e.key(27));
        assert_eq!(e.draft.3, -8);
    }
    #[test]
    fn keyboard_search_returns_to_saved_category_and_scroll() {
        let mut e = Editor::new(Prefs::default(), 7, 1.);
        e.target = 212.;
        assert!(!e.shortcut(70, true, false));
        for ch in "video_zoom".chars() {
            e.character(ch);
        }
        assert_eq!(e.visible(), vec![video_zoom as usize]);
        assert!(!e.key(40));
        assert_eq!(e.focus, Some(video_zoom as usize));
        assert_eq!(e.query, "video_zoom");
        assert!(!e.key(27));
        assert_eq!((e.page, e.offset), (7, 212.));
        assert!(e.query.is_empty());
        assert!(e.key(27));
    }
    #[test]
    fn jump_settings_migrate_the_old_default_once() {
        assert_eq!(Prefs::default().step(), 1.);
        let file = std::env::temp_dir().join(format!("pv-jump-{}.ini", std::process::id()));
        for (i, sec) in [1., 1., 10., 30.].into_iter().enumerate() {
            std::fs::write(&file, format!("jump={i}\r\nuser_value=untouched\r\n")).unwrap();
            let mut cfg = Prefs::read_from(&file).unwrap();
            assert_eq!(cfg.step(), sec);
            assert!(
                std::fs::read_to_string(&file)
                    .unwrap()
                    .contains("user_value=untouched\r\n")
            );
            cfg[jump] = 1;
            cfg.save_to(&file).unwrap();
            assert_eq!(Prefs::read_from(&file).unwrap().step(), 5.);
        }
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn bindings_are_unique_searchable_and_compatible() {
        let cfg = Prefs::default();
        for (i, &(name, k)) in KEYS.iter().enumerate() {
            assert!(bindable(k) && !cfg.2[..i].contains(&k), "{name} {k}");
            let parts = (
                (k & 255) as usize,
                k & CTRL != 0,
                k & SHIFT != 0,
                k & ALT != 0,
            );
            assert_eq!(cfg.resolve(parts.0, parts.1, parts.2, parts.3), parts);
        }
        let old = Prefs::parse("bindings=88,68,70,77,71,119,120,78,65,76,117,116\n");
        assert_eq!(old.resolve(88, false, false, false).0, 32);
        assert_eq!(old.2.iter().filter(|&&k| k == 0).count(), 1);
        assert_eq!(Prefs::parse(&old.encode()), old);
        let mut e = Editor::new(cfg, 8, 1.);
        e.query = "小键盘前进".into();
        assert_eq!(e.visible_keys(), [Hit::KeyGroup(2), Hit::Bind(15)]);
        e.select(Hit::Bind(15));
        e.shortcut(80, true, true);
        assert_eq!(
            e.draft.resolve(80, true, true, false),
            (102, false, false, false)
        );
        assert_eq!(e.draft.resolve(102, false, false, false).0, 0);
        e.query = "ctrl+shift+p".into();
        assert_eq!(e.visible_keys(), [Hit::KeyGroup(2), Hit::Bind(15)]);
        assert_eq!(Prefs::parse(&e.draft.encode()), e.draft);
        e.select(Hit::Bind(15));
        e.key(46);
        assert_eq!(e.draft.2[15], 0);
        e.select(Hit::Reset);
        assert_eq!(e.draft.2, cfg.2);
    }
    #[test]
    fn shortcut_groups_cover_each_saved_id_once_and_search_ignores_collapse() {
        let mut e = Editor::new(Prefs::default(), 8, 1.);
        let mut ids = KEY_GROUPS
            .iter()
            .flat_map(|(_, ids)| ids.iter().copied())
            .collect::<Vec<_>>();
        ids.sort_unstable();
        assert_eq!(ids, (0..KEYS.len()).collect::<Vec<_>>());
        assert_eq!(e.visible_keys().len(), KEY_GROUPS.len());
        e.select(Hit::KeyGroup(0));
        let initial = e.visible_keys();
        assert!(initial.contains(&Hit::Bind(0)));
        assert!(!initial.contains(&Hit::Bind(66)));
        e.select(Hit::KeyGroup(0));
        assert_eq!(e.visible_keys().len(), KEY_GROUPS.len());
        e.key(39);
        assert_eq!(e.visible_keys(), initial);
        e.query = "批注".into();
        assert!(!e.visible_keys().contains(&Hit::Bind(75)));
        for (q, id) in [
            ("图层", 66),
            ("倒退", 12),
            ("声音与字幕", 59),
            ("快进", 13),
            ("Ctrl + Shift + C", 82),
            ("截图", 81),
        ] {
            e.query = q.into();
            assert!(e.visible_keys().contains(&Hit::Bind(id)), "{q}");
        }
        e.query = "切换时间码".into();
        e.select(Hit::Search);
        e.key(13);
        assert_eq!(e.binding, Some(Hit::Bind(46)));
        e.key(13);
        assert_eq!(e.record, Some(46));
        e.key(27);
        e.key(27);
        assert_eq!(e.visible_keys(), initial);
    }
    #[test]
    fn binding_rows_are_reachable_in_both_directions() {
        let mut e = Editor::new(Prefs::default(), 8, 1.);
        e.groups.fill(true);
        e.h = MIN_HEIGHT;
        e.shortcut(9, false, true);
        assert_eq!(e.binding, Some(Hit::Bind(103)));
        assert!(e.offset > 0.);
        assert!(!e.key(13));
        assert_eq!(e.record.map(Hit::Bind), e.binding);
        e.key(27);
        assert!(e.record.is_none());
        assert_eq!(e.draft, e.applied);
        e.key(9);
        e.key(9);
        assert_eq!(e.focus, Some(control as usize));
        e.key(9);
        assert_eq!(e.binding, Some(Hit::KeyGroup(0)));
        e.key(9);
        assert_eq!(e.binding, Some(Hit::Bind(0)));
        e.key(32);
        e.key(68);
        assert_eq!(e.draft.resolve(68, false, false, false).0, 32);
        assert_eq!(e.draft.resolve(32, false, false, false).0, 68);
        assert_eq!(e.applied, Prefs::default());
    }
    #[test]
    fn scrollbar_preserves_grab_and_reaches_both_limits() {
        let mut e = Editor::new(Prefs::default(), 7, 1.5);
        for h in [MIN_HEIGHT, HEIGHT, 940] {
            e.h = h;
            e.max = 1600;
            for offset in [0., 385., 1600.] {
                e.offset = offset;
                let grip = e.scrollbar();
                for dy in [0, grip.3 / 2, grip.3 - 1] {
                    e.offset = offset;
                    e.mouse = (grip.0, grip.1 + dy);
                    e.drag_scroll(true);
                    assert_eq!(offset, e.offset);
                    e.mouse.1 = h - FOOT;
                    e.drag_scroll(false);
                    assert_eq!(e.offset, e.max as f32);
                    e.mouse.1 = TOP;
                    e.drag_scroll(false);
                    assert_eq!(e.offset, 0.);
                }
            }
        }
    }
    #[test]
    fn compact_preferences_keep_visible_hits_inside_their_regions() {
        // Exercise the actual paint/hit list in memory. No windows are created.
        unsafe {
            let mut token = 0;
            assert_eq!(
                GdiplusStartup(
                    &mut token,
                    &GdiplusStartupInput {
                        GdiplusVersion: 1,
                        ..Default::default()
                    },
                    null_mut()
                ),
                0
            );
            let dc = GetDC(null_mut());
            assert!(!dc.is_null());
            for scale in [1., 1.25, 1.5, 2.] {
                skin::select(if scale == 1.25 || scale == 2. { 2 } else { 1 });
                draw::set_font(if scale > 1. { 2 } else { 0 });
                let mut e = Editor::new(Prefs::default(), 0, scale);
                e.w = MIN_WIDTH;
                e.h = MIN_HEIGHT;
                let size = (
                    (e.w as f32 * scale).round() as i32,
                    (e.h as f32 * scale).round() as i32,
                );
                let canvas = Canvas::new(dc, size, scale);
                for page in [0, 7, 8, 12] {
                    e.select(Hit::Page(page));
                    e.anim = false;
                    e.target = 21.;
                    e.paint(&canvas);
                    assert_eq!(
                        e.hits
                            .iter()
                            .filter(|(_, a)| matches!(a, Hit::Page(_)))
                            .count(),
                        PAGES.len()
                    );
                    for &(r, hit) in &e.hits {
                        assert!(r.2 > 0 && r.3 > 0, "{hit:?}");
                        assert_eq!(r.intersect(R(0, 0, e.w, e.h)), Some(r), "{hit:?}");
                        if matches!(hit, Hit::Select(..) | Hit::Expand(_) | Hit::Bind(_)) {
                            assert!(r.1 >= TOP && r.1 + r.3 <= e.h - FOOT, "{hit:?}");
                        }
                        if matches!(hit, Hit::Page(_)) {
                            assert!(r.1 >= 82 && r.1 + r.3 <= e.h - 41);
                        }
                        e.mouse = r.mid();
                        assert_eq!(e.hit(), Some(hit));
                    }
                    assert!(!e.hits.iter().any(|(_, h)| *h == Hit::Apply));
                    assert!(e.hits.iter().any(|(_, h)| *h == Hit::Close));
                    if let Some(out) = std::env::var_os("MPLAYER_TEST_FRAMES")
                        && matches!(page, 0 | 7 | 8)
                    {
                        e.mouse = (-1, -1);
                        e.target = 0.;
                        e.paint(&canvas);
                        canvas.save_frame(
                            PathBuf::from(out)
                                .join(format!("settings-min-{page}-{}x{}.bgr", size.0, size.1)),
                        );
                    }
                }
            }
            draw::set_font(0);
            if let Some(out) = std::env::var_os("MPLAYER_TEST_FRAMES") {
                skin::select(1);
                let mut e = Editor::new(Prefs::default(), 8, 1.);
                e.anim = false;
                let canvas = Canvas::new(dc, (WIDTH, HEIGHT), 1.);
                for (name, query) in [("groups", ""), ("search", "批注")] {
                    e.query = query.into();
                    e.paint(&canvas);
                    canvas.save_frame(PathBuf::from(&out).join(format!("keys-{name}.bgr")));
                }
            }
            skin::select(1);
            ReleaseDC(null_mut(), dc);
            GdiplusShutdown(token);
        }
    }
    proptest::proptest! {
        #[test]
        fn preference_replay_and_cancel(k in 0usize..10000,ms in -9999i32..9999,option in 0usize..4){
            let p=Prefs::default().exercise(k);
            proptest::prop_assert_eq!(Prefs::parse(&p.encode()),p);
            let parsed=Prefs::parse(&format!("sync_ms={ms}"));
            proptest::prop_assert_eq!(parsed.3,ms.clamp(-5000,5000));
            let mut editor=Editor::new(p,0,1.);
            editor.select(Hit::Select(language as usize,option));
            proptest::prop_assert_eq!(editor.applied,p);
            proptest::prop_assert_eq!(editor.draft[language],option);
        }
        #[test]
        fn keyboard_navigation_settles_immediately(from in 0usize..12, presses in 1..20) {
            let mut editor=Editor::new(Prefs::default(),from,1.);
            editor.anim=true;
            for _ in 0..presses {
                editor.key(40);
                proptest::prop_assert_eq!(editor.nav_pos(),editor.page as f32);
                proptest::prop_assert_eq!(editor.offset,editor.target);
                proptest::prop_assert!(editor.indicator.is_none() && editor.menu_birth.is_none());
            }
        }
        #[test]
        fn switching_categories_restores_the_saved_scroll(from in 0usize..13, delta in 1usize..13, y in 0u16..4000, z in 0u16..4000) {
            let to=(from+delta)%13;
            let mut e=Editor::new(Prefs::default(),from,1.);
            e.target=y as f32/4.;
            e.offset=0.;
            e.select(Hit::Page(to));
            proptest::prop_assert_eq!((e.offset,e.target),(0.,0.));
            e.target=z as f32/4.;
            e.select(Hit::Page(from));
            proptest::prop_assert_eq!((e.offset,e.target),(y as f32/4.,y as f32/4.));
        }
        #[test]
        fn popup_keeps_pixel_anchor_and_does_not_commit_on_escape(offset in 0u16..2000,steps in 0usize..20) {
            let p=Prefs::default();
            let mut editor=Editor::new(p,0,1.);
            editor.offset=offset as f32/3.;
            editor.target=editor.offset+100.;
            editor.select(Hit::Expand(language as usize));
            for _ in 0..steps {editor.key(40);}
            proptest::prop_assert_eq!(editor.menu_cursor,Some(steps%4));
            proptest::prop_assert_eq!(editor.offset,offset as f32/3.);
            proptest::prop_assert_eq!(editor.target,editor.offset);
            proptest::prop_assert!(!editor.key(27));
            proptest::prop_assert_eq!(editor.draft,p);
            proptest::prop_assert!(editor.expanded.is_none());
        }
    }
    #[test]
    fn settings_file_replaces_previous_values() {
        let path = std::env::temp_dir().join(format!(
            "pvplayer-{}-{}.ini",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut p = Prefs::default();
        p.save_to(&path).unwrap();
        p[color] = 2;
        p[alpha] = 1;
        p[delay] = 4;
        p[motion] = 0;
        p[volume] = 0;
        p[speed] = 7;
        p.save_to(&path).unwrap();
        assert_eq!(Prefs::parse(&std::fs::read_to_string(&path).unwrap()), p);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn settings_round_trip_and_invalid_values() {
        let p = Prefs::parse("motion=0\njump=3\nalpha=3\ncolor=300\nvolume=42\nunknown=1");
        assert!(!p.flag(motion));
        assert_eq!(p.step(), 30.);
        assert_eq!(p[alpha], 3);
        assert_eq!(p[color], 0);
        assert_eq!(p[volume], 2);
        assert_eq!(Prefs::parse(&p.encode()), p);
        let mut e = Editor::new(p, 0, 1.);
        e.select(Hit::Select(motion as usize, 1));
        assert!(e.draft.flag(motion));
        assert_eq!(e.applied, p);
        assert!(e.key(27));
        e.select(Hit::Reset);
        assert_eq!(e.draft, Prefs::default());
    }
}

#[test]
fn dropdown_reveal_keeps_its_trigger_edge() {
    let r = R(333, 80, 208, 200);
    for flip in [true, false] {
        let clip = Editor::choice_clip(r, flip, Some(Duration::ZERO));
        assert_eq!(clip.3, 190);
        assert_eq!(clip.1, if flip { 90 } else { 80 });
        assert_eq!(Editor::choice_clip(r, flip, None), r);
        assert_eq!(
            Editor::choice_clip(r, flip, Some(Duration::from_millis(150))),
            r
        );
    }
}

#[test]
fn review_save_default_respects_choice() {
    assert!(Prefs::default().flag(remember));
    assert!(!Prefs::parse("remember=0\n").flag(remember));
    assert!(Prefs::parse("remember=1\n").flag(remember));
}
