//! Owned preferences window. Changes are staged until Apply or OK.
use super::*;
use crate::{argus::theme, draw::*, view::blend};
use std::io::{self, Write};

const WIDTH: i32 = 744;
const HEIGHT: i32 = 524;

const PAGES: [(&str, &str); 11] = [
    ("基本", "界面与窗口"),
    ("鼠标与键盘", "常用操作"),
    ("播放", "播放行为"),
    ("时间线", "定位与预览"),
    ("字幕", "显示与排版"),
    ("滤镜", "解码与图像处理"),
    ("视频", "色彩与透明通道"),
    ("声音", "音量与音频同步"),
    ("快捷键", "播放器快捷键"),
    ("控制面板", "画面调节"),
    ("审片", "审片与性能"),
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
    ($($name:ident,$pg:literal,$title:literal,$desc:literal,$options:expr,$default:literal;)*)=>{
        #[allow(non_camel_case_types)]
        #[derive(Debug,Copy,Clone,PartialEq,Eq)]
        #[repr(usize)]
        pub enum Key{$($name,)*}
        pub use Key::*;
        const FIELDS:&[Field]=&[$(Field{page:$pg,key:stringify!($name),title:$title,desc:$desc,options:$options,default:$default},)*];
    };
}
settings! {
    adaptive,10,"智能预览调度","掉帧或缓存紧张时复用缩略图",&[],1;
    strip,10,"镜头色带","播放时自动采样，暂停后加速",&[],0;
    density,10,"色带采样上限","短片最多采到每个原始帧",&["384","768","1536"],1;
    remember,10,"保存帧批注","仅保存到本地，关闭后停止读写",&[],0;
    appearance,0,"外观","默认跟随 Windows 应用颜色",&["系统","浅色","深色"],0;
    motion,0,"界面动画","遵循 Windows 减少动态效果设置",&[],1;
    pin,0,"窗口置顶","在其他窗口上方播放",&[],0;
    tips,0,"显示按钮提示","悬停时显示操作和快捷键",&[],1;
    hide,3,"全屏自动隐藏控制栏","停止操作后以动画收起控制栏",&[],1;
    click,1,"单击画面播放或暂停","关闭后仍可使用空格键",&[],1;
    double,1,"双击画面切换全屏","也可使用 Enter 键",&[],1;
    wheel,1,"鼠标滚轮","时间线上始终逐帧定位",&["音量","跳转","关闭"],0;
    jump,1,"方向键跳转","左、右方向键的跳转距离",&["1 秒","5 秒","10 秒","30 秒"],1;
    next,2,"自动连续播放","当前文件结束后播放列表下一项",&[],1;
    pause,2,"打开文件后暂停","停在第一帧，方便核对素材",&[],0;
    repeat,2,"单个文件循环","优先于自动连续播放",&[],0;
    speed,2,"播放速度","切换文件时保留当前速度",&["0.25×","0.5×","0.75×","1×","1.25×","1.5×","2×","3×","4×"],3;
    preview,3,"显示时间线缩略图","后台生成关键帧与定点预览",&[],1;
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
    prefetch,3,"预读时长","调整文件解复用预读目标",&["1.5 秒","3 秒","6 秒","10 秒"],0;
    deinterlace,5,"反交错","按素材场序处理隔行画面",&["关","自动","开"],0;
    sync_mode,5,"音画同步","一般使用音频时钟，校片可选显示同步",&["音频","重采样","调速","丢帧"],0;
    interpolation,5,"时间插值","仅在显示同步下有效，逐帧审片建议关闭",&[],0;
    upsample,5,"放大算法","高阶滤镜需要更多 GPU 资源",&["Lanczos","双线性","双三次","样条","EWA"],0;
    downsample,5,"缩小算法","缩小高分辨率素材时使用",&["Hermite","双线性","双三次","Lanczos"],0;
    chroma,5,"色度重建","控制 4:2:0 和 4:2:2 的色度放大",&["默认","双线性","双三次","EWA"],0;
    cache,5,"前向缓存","解复用缓存大小上限",&["160 MB","320 MB","640 MB"],0;
    reverse_cache,5,"后向缓存","用于回看与定位",&["80 MB","160 MB","320 MB"],0;
    tone,6,"HDR 色调映射","输出动态范围低于素材时生效",&["自动","BT.2390","BT.2446","Reinhard","Hable","Spline"],0;
    gamut,6,"色域映射","处理目标色域外的颜色",&["感知","相对","饱和度","裁切"],0;
    peak_detect,6,"HDR 动态峰值检测","开启可能增加 GPU 开销",&["自动","开","关"],0;
    bits,6,"抖动目标位深","按显示链路选择输出位深",&["自动","8 bit","10 bit","关闭"],0;
    hdr_white,6,"HDR10 峰值亮度","仅适用于 HDR10 输出，单位 nit",&["1000","400","600","1500","2000","4000"],0;
    video_zoom,6,"画面缩放","只改变显示比例，可能裁切画面",&["100%","125%","150%","200%"],0;
    pan_fit,6,"填满画面","保持比例，按需裁掉画面边缘",&[],0;
    video_range,6,"显示输出范围","桌面通常使用全范围 RGB",&["自动","全范围","有限"],0;
    channels,7,"输出声道","保留布局或强制混音，重开音轨生效",&["自动","立体声","5.1","7.1"],0;
    sample_rate,7,"输出采样率","单位 kHz，实际取决于音频设备",&["自动","44.1","48","96","192"],0;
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
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Prefs([usize; FIELDS.len()]);
impl Default for Prefs {
    fn default() -> Self {
        Self(std::array::from_fn(|i| FIELDS[i].default))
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
    #[cfg(test)]
    pub fn exercise(mut self, step: usize) -> Self {
        for (k, f) in FIELDS.iter().enumerate().skip(prefetch as usize) {
            self.0[k] = step % f.options.len().max(2);
        }
        self
    }
    pub fn flag(self, k: Key) -> bool {
        self[k] != 0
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
            .and_then(|path| match std::fs::read_to_string(&path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => std::fs::read_to_string(
                    path.with_file_name("mplayer-settings.ini"),
                )
                .or_else(|_| std::fs::read_to_string(path.with_file_name("luma-settings.ini"))),
                v => v,
            })
            .map(|data| Self::parse(&data))
            .unwrap_or_default()
    }
    fn parse(data: &str) -> Self {
        let mut value = Self::default();
        for line in data.lines() {
            if let Some((key, v)) = line.split_once('=')
                && let Some(i) = FIELDS.iter().position(|f| f.key == key)
                && let Ok(n) = v.parse::<usize>()
                && n < FIELDS[i].options.len().max(2)
            {
                value.0[i] = n;
            }
        }
        value
    }
    fn encode(self) -> String {
        FIELDS
            .iter()
            .zip(self.0)
            .map(|(f, v)| format!("{}={v}\n", f.key))
            .collect()
    }
    fn save(self) -> io::Result<()> {
        self.save_to(&Self::path()?)
    }
    fn save_to(self, path: &std::path::Path) -> io::Result<()> {
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = std::fs::File::create_new(&tmp)?;
        file.write_all(self.encode().as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(tmp, path)
    }
}
impl App {
    pub fn apply_prefs(&mut self, cfg: Prefs, first: bool) {
        let old = self.prefs;
        self.prefs = cfg;
        let changed = |k| {
            if first {
                cfg[k] != Prefs::default()[k]
            } else {
                cfg[k] != old[k]
            }
        };
        if first || changed(appearance) {
            skin::select(cfg[appearance]);
            skin::frame(self.win, false);
            skin::frame(self.popup_win, true);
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
            && let Some(path) = self.session.queue.current()
            && let Err(e) = self.session.notes.bind(path)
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
            (speed, "speed", &RATES),
            (sharp, "sharpen", &[0., 0.25, 0.55]),
            (delay, "audio-delay", &[-0.1, -0.05, 0., 0.05, 0.1]),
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
        // Keep the normal playback path identical until a field is changed.
        for (field, name, values) in [
            (
                prefetch,
                "demuxer-readahead-secs",
                &["1.5", "3", "6", "10"][..],
            ),
            (cache, "demuxer-max-bytes", &["160MiB", "320MiB", "640MiB"]),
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
                &["0", "44100", "48000", "96000", "192000"],
            ),
            (audio_buffer, "audio-buffer", &["0.2", "0.05", "0.1", "0.4"]),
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
                &["0", "0.321928", "0.584963", "1"],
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
        if !cfg.flag(preview) {
            self.hide_preview();
        }
        self.refresh();
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Page(usize),
    Turn(i32),
    Fold(usize),
    Select(usize, usize),
    Reset,
    Ok,
    Cancel,
    Apply,
}
struct Editor {
    part: usize,
    page: usize,
    draft: Prefs,
    applied: Prefs,
    folded: [bool; 2],
    hits: Vec<(R, Hit)>,
    pressed: Option<Hit>,
    mouse: (i32, i32),
    start: Instant,
    anim: bool,
    focus: Option<usize>,
    change: Option<(usize, usize, Instant)>,
    message: String,
    scale: f32,
}
impl Editor {
    fn new(draft: Prefs, page: usize, scale: f32) -> Self {
        Self {
            draft,
            applied: draft,
            part: 0,
            page,
            folded: [false; 2],
            pressed: None,
            mouse: (-1, -1),
            hits: vec![],
            start: Instant::now(),
            anim: draft.flag(motion) && motion_allowed(),
            focus: None,
            change: None,
            message: String::new(),
            scale,
        }
    }
    fn pages(&self) -> usize {
        FIELDS
            .iter()
            .filter(|f| f.page == self.page)
            .count()
            .div_ceil(4)
            .max(1)
    }
    fn select(&mut self, cmd: Hit) -> bool {
        match cmd {
            Hit::Turn(d) => {
                self.part = (self.part as i32 + d).rem_euclid(self.pages() as i32) as usize;
                self.focus = None;
                self.change = None;
                self.start = Instant::now();
            }
            Hit::Page(i) => {
                self.part = 0;
                self.page = i;
                self.focus = None;
                self.start = Instant::now();
                self.change = None;
                if i < 4 {
                    self.folded[i / 2] = false;
                }
            }
            Hit::Fold(i) => {
                self.folded[i] = !self.folded[i];
                if self.folded[i] && self.page == i * 2 + 1 {
                    self.page = i * 2;
                    self.part = 0;
                    self.focus = None;
                }
            }
            Hit::Select(i, n) => {
                self.focus = Some(i);
                self.change = Some((i, self.draft.0[i], Instant::now()));
                self.draft.0[i] = n;
            }
            Hit::Reset => {
                self.draft = Prefs::default();
                self.message = "点击应用后恢复默认值".into();
                self.change = None;
            }
            Hit::Cancel => return true,
            Hit::Ok | Hit::Apply => {
                if let Err(e) = self.draft.save() {
                    self.message = format!("保存失败 · {e}");
                    return false;
                }
                self.applied = self.draft;
                APP.with(|a| {
                    if let Some(app) = a.borrow_mut().as_mut() {
                        app.apply_prefs(self.draft, false);
                    }
                });
                self.message = "已应用".into();
                return cmd == Hit::Ok;
            }
        }
        self.anim = self.draft.flag(motion) && motion_allowed();
        if !matches!(cmd, Hit::Reset | Hit::Apply) {
            self.message.clear();
        }
        false
    }
    fn key(&mut self, k: usize) -> bool {
        let list = FIELDS
            .iter()
            .enumerate()
            .filter(|(_, f)| f.page == self.page)
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let n = list.len();
        match k {
            27 => return true,
            13 => return self.select(Hit::Ok),
            33 | 34 => return self.select(Hit::Turn(if k == 33 { -1 } else { 1 })),
            9 if n > 0 => {
                self.focus = match self.focus {
                    None => Some(list[0]),
                    Some(i) => list.iter().copied().find(|v| *v > i),
                }
            }
            38 | 40 => {
                let d = if k == 38 { -1 } else { 1 };
                if let Some(i) = self.focus.and_then(|f| list.iter().position(|&id| id == f)) {
                    self.focus = Some(list[(i as i32 + d).rem_euclid(n as i32) as usize]);
                } else {
                    self.select(Hit::Page(
                        (self.page as i32 + d).rem_euclid(PAGES.len() as i32) as usize,
                    ));
                }
            }
            37 | 39 | 32 => {
                if let Some(i) = self.focus {
                    let len = FIELDS[i].options.len().max(2);
                    self.select(Hit::Select(
                        i,
                        (self.draft.0[i] + if k == 37 { len - 1 } else { 1 }) % len,
                    ));
                } else if n > 0 {
                    self.focus = Some(list[0]);
                }
            }
            _ => {}
        }
        if let Some(i) = self.focus.and_then(|k| list.iter().position(|v| *v == k)) {
            self.part = i / 4;
        }
        false
    }
    fn hit(&self) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.hit(self.mouse))
            .map(|(_, a)| *a)
    }
    fn paint(&mut self, c: &Canvas) {
        self.hits.clear();
        c.rect(R(0, 0, WIDTH, HEIGHT), c.p.floor);
        c.rect(R(0, 0, 194, HEIGHT), c.p.bar);
        c.logo(30, 25, 33);
        c.text(R(55, 0, 138, 48), "PvPlayer   选项", -14, c.p.ink, false);
        let close = R(WIDTH - 46, 1, 45, 43);
        self.hits.push((close, Hit::Cancel));
        if close.hit(self.mouse) {
            c.round(close, 5, 0xb83238);
        }
        c.glyph(
            ant::CLOSE,
            WIDTH - 23,
            22,
            13,
            if close.hit(self.mouse) {
                0xffffff
            } else {
                c.p.ink
            },
        );
        let icons = [
            ant::DESKTOP,
            ant::AIM,
            ant::PLAY_CIRCLE,
            ant::FIELD_TIME,
            ant::FONT_SIZE,
            ant::FILTER,
            ant::VIDEO_CAMERA,
            ant::SOUND,
            ant::THUNDERBOLT,
            ant::SLIDERS,
            ant::EYE,
        ];
        let mut y = 66;
        for (i, (name, _)) in PAGES.iter().enumerate() {
            let child = i == 1 || i == 3;
            if child && self.folded[i / 2] {
                continue;
            }
            let r = R(10, y, 174, 35);
            self.hits.push((r, Hit::Page(i)));
            if i == self.page || r.hit(self.mouse) {
                c.round(r, 11, if i == self.page { c.p.active } else { c.p.hot });
            }
            let tint = if i == self.page { c.p.accent } else { c.p.icon };
            let inset = if child { 20 } else { 0 };
            c.glyph(icons[i], 33 + inset, y + 19, 16, tint);
            if i == 0 || i == 2 {
                self.hits.push((R(148, y, 36, 38), Hit::Fold(i / 2)));
                c.glyph(
                    if self.folded[i / 2] {
                        ant::RIGHT
                    } else {
                        ant::DOWN
                    },
                    165,
                    y + 19,
                    11,
                    tint,
                );
            }
            if child {
                c.stroke(&[(32, y + 9), (32, y + 19), (38, y + 19)], 1., c.p.faint);
            }
            c.text(R(53 + inset, y, 94, 38), name, 14, tint, false);
            y += 36;
        }

        let t = if self.anim {
            (self.start.elapsed().as_secs_f32() * 1000. / 146.).min(1.)
        } else {
            1.
        };
        let dy = ((1. - theme::ease_enter(t)) * 10.).round() as i32;
        c.text(
            R(218, 62 + dy, 400, 42),
            PAGES[self.page].1,
            -24,
            c.p.ink,
            false,
        );
        let pages = self.pages();
        if pages > 1 {
            for (x, dir, glyph) in [(590, -1, "‹"), (688, 1, "›")] {
                let r = R(x, 66, 32, 32);
                self.hits.push((r, Hit::Turn(dir)));
                c.round(
                    r,
                    9,
                    if r.hit(self.mouse) {
                        c.p.active
                    } else {
                        c.p.layer
                    },
                );
                c.text(r, glyph, -20, c.p.ink, true);
            }
            c.mono(
                R(622, 66, 66, 32),
                &format!("{} / {}", self.part + 1, pages),
                12,
                c.p.dim,
                true,
            );
        }
        if self.page == 8 {
            for (i, (label, key)) in [
                ("打开文件 / 关闭播放", "F3   /   F4"),
                ("选项 / 播放列表", "F5   /   F6"),
                ("播放或暂停 / 全屏", "Space   /   Enter"),
                ("后退一帧 / 前进一帧", "D   /   F"),
                ("上一项 / 下一项", "PgUp   /   PgDn"),
                ("减速 / 恢复 / 加速", "X  /  Z  /  C"),
                ("定位 / 时间显示 / 透明底", "G  /  Shift+T  /  Shift+G"),
                ("字幕 / 音轨 / 视频轨", "L  /  A  /  V"),
                (
                    "审片 / 监看 / 对比 / 瞬切",
                    "F8  /  F9  /  Shift+B  /  Shift+V",
                ),
                (
                    "取样 / 监看 LUT / 色带",
                    "Ctrl+Shift+X  /  Shift+U  /  Shift+K",
                ),
                ("起止点 / 区段循环 / 截图", "[   ]   /  B  /  K"),
            ]
            .iter()
            .enumerate()
            {
                let y = 108 + dy + 32 * i as i32;
                c.text(R(222, y, 244, 32), label, 14, c.p.dim, false);
                c.text(R(475, y, 244, 32), key, 14, c.p.ink, false);
                c.rect(R(222, y + 31, 485, 1), c.p.track);
            }
        }
        for (row, (i, f)) in FIELDS
            .iter()
            .enumerate()
            .filter(|(_, f)| f.page == self.page)
            .skip(self.part * 4)
            .take(4)
            .enumerate()
        {
            let stagger = (row.min(3) as f32) * 0.065;
            let slide = (1. - theme::ease_enter((t - stagger) / (1. - stagger))) * 13.;
            let y = 114 + row as i32 * 80 + slide.round() as i32;
            let v = self.draft.0[i];
            let area = R(216, y, 506, 74);
            c.round(
                area,
                16,
                if self.focus == Some(i) {
                    blend(c.p.layer, c.p.active, 0.6)
                } else if area.hit(self.mouse) {
                    blend(c.p.layer, c.p.hot, 0.5)
                } else {
                    c.p.layer
                },
            );
            let span = if f.options.is_empty() { 390 } else { 249 };
            c.text(R(232, y + 9, span, 28), f.title, -14, c.p.ink, false);
            c.text(R(232, y + 36, span, 27), f.desc, 12, c.p.dim, false);
            let mut pos = v as f32;
            if self.anim
                && let Some((k, last, at)) = self.change
                && i == k
            {
                let t = (at.elapsed().as_secs_f32() * 1000. / MED).min(1.);
                pos = last as f32 + (pos - last as f32) * theme::ease_move(t);
            }
            if f.options.is_empty() {
                self.hits.push((area, Hit::Select(i, 1 - v)));
                c.text(
                    R(586, y + 18, 62, 38),
                    if v == 1 { "开" } else { "关" },
                    13,
                    c.p.dim,
                    true,
                );
                c.pill(R(658, y + 25, 44, 24), blend(c.p.track, c.p.accent, pos));
                c.circle(670 + (pos * 20.).round() as i32, y + 37, 10, 0xffffff);
            } else {
                if f.options.len() > 5 {
                    let r = R(539, y + 19, 168, 36);
                    c.round(r, 6, c.p.hot);
                    c.text(r, f.options[v], 14, c.p.accent, true);
                    for (x, text, step) in [
                        (539, "−", v.saturating_sub(1)),
                        (669, "+", (v + 1).min(f.options.len() - 1)),
                    ] {
                        let b = R(x, y + 19, 38, 36);
                        self.hits.push((b, Hit::Select(i, step)));
                        if b.hit(self.mouse) {
                            c.round(b, 6, c.p.track);
                        }
                        c.text(
                            b,
                            text,
                            16,
                            if v == step { c.p.faint } else { c.p.ink },
                            true,
                        );
                    }
                    continue;
                }
                let n = f.options.len() as i32;
                let w = if n == 2 { 80 } else { 216 / n };
                let x = 706 - w * n;
                c.round(R(x - 2, y + 19, w * n + 4, 36), 11, c.p.chip);
                c.round(
                    R(x + (pos * w as f32).round() as i32, y + 21, w, 32),
                    10,
                    c.p.selected,
                );
                for (j, label) in f.options.iter().enumerate() {
                    let r = R(x + w * j as i32, y + 21, w, 32);
                    self.hits.push((r, Hit::Select(i, j)));
                    if r.hit(self.mouse) && j != v {
                        c.round(r, 6, c.p.hot);
                    }
                    c.text(
                        r,
                        label,
                        13,
                        if v == j { c.p.accent } else { c.p.ink },
                        true,
                    );
                }
            }
        }

        c.text(
            R(144, 473, 264, 36),
            &self.message,
            12,
            if self.message.starts_with("保存失败") {
                c.p.danger
            } else {
                c.p.dim
            },
            false,
        );
        for (x, w, text, op) in [
            (18, 108, "恢复默认", Hit::Reset),
            (421, 94, "确定", Hit::Ok),
            (525, 94, "取消", Hit::Cancel),
            (629, 94, "应用", Hit::Apply),
        ] {
            let r = R(x, 474, w, 35);
            self.hits.push((r, op));
            let primary = op == Hit::Ok;
            c.round(
                r,
                11,
                if primary {
                    c.p.accent
                } else if r.hit(self.mouse) {
                    c.p.active
                } else {
                    c.p.hot
                },
            );
            c.text(
                r,
                text,
                14,
                if primary {
                    c.p.on
                } else if op == Hit::Apply && self.applied == self.draft {
                    c.p.dim
                } else {
                    c.p.ink
                },
                true,
            );
        }
    }
}
thread_local! {static EDITOR:RefCell<Option<Editor>>=const{RefCell::new(None)};}
pub fn open(owner: HWND, draft: Prefs, page: usize) {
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
        let scale = (GetDpiForWindow(owner) as f32 / 96.)
            .min((work.bottom - work.top - 8) as f32 / HEIGHT as f32)
            .min((work.right - work.left - 8) as f32 / WIDTH as f32);
        let w = (WIDTH as f32 * scale).round() as i32;
        let h = (HEIGHT as f32 * scale).round() as i32;
        let mut r = RECT::default();
        GetWindowRect(owner, &mut r);
        let x = ((r.left + r.right - w) / 2).clamp(work.left, work.right - w);
        let y = ((r.top + r.bottom - h) / 2).clamp(work.top, work.bottom - h);
        EDITOR.with(|e| e.replace(Some(Editor::new(draft, page, scale))));
        let win = CreateWindowExW(
            0,
            name.as_ptr(),
            wide("选项 · PvPlayer").as_ptr(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            owner,
            null_mut(),
            module,
            null(),
        );
        if win.is_null() {
            return;
        }
        skin::frame(win, false);
        EnableWindow(owner, 0);
        if !cfg!(test) {
            ShowWindow(win, SW_SHOW);
            SetFocus(win);
        }
        SetTimer(win, 1, 16, None);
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
        if msg == WM_CLOSE {
            let owner = GetWindow(win, GW_OWNER);
            EDITOR.with(|cell| {
                if let Some(e) = cell.borrow().as_ref() {
                    preview_theme(e.applied[appearance], owner, win);
                }
            });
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
            let old_theme = e.draft[appearance];
            let mut close = false;
            match msg {
                WM_ERASEBKGND => return Some(1),
                WM_NCHITTEST => {
                    let (x, y) = xy(l);
                    let mut p = POINT { x, y };
                    ScreenToClient(win, &mut p);
                    return Some(if (p.y as f32) < 46. * e.scale
                        && (p.x as f32) < (WIDTH - 46) as f32 * e.scale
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
                    let canvas = Canvas::new(dc, (r.right, r.bottom), e.scale);
                    e.paint(&canvas);
                    canvas.present(dc);
                    drop(canvas);
                    EndPaint(win, &ps);
                    return Some(0);
                }
                WM_THEMECHANGED | WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
                    skin::select(e.draft[appearance]);
                    skin::frame(win, false);
                }
                WM_TIMER => {
                    if !e.anim
                        || (e.start.elapsed().as_millis() > 160
                            && e.change
                                .is_none_or(|(_, _, at)| at.elapsed().as_millis() > 180))
                    {
                        KillTimer(win, 1);
                    }
                }
                WM_MOUSEWHEEL => {
                    if e.pages() > 1 {
                        e.select(Hit::Turn(if (w >> 16) as i16 > 0 { -1 } else { 1 }));
                        SetTimer(win, 1, 16, None);
                    }
                }
                WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => {
                    let (x, y) = xy(l);
                    e.mouse = ((x as f32 / e.scale) as i32, (y as f32 / e.scale) as i32);
                    if msg == WM_LBUTTONDOWN {
                        e.pressed = e.hit();
                        SetCapture(win);
                    }
                    if msg == WM_LBUTTONUP {
                        ReleaseCapture();
                    }
                    if msg == WM_LBUTTONUP
                        && let Some(hit) = e.pressed.take()
                        && e.hit() == Some(hit)
                    {
                        close = e.select(hit);
                        if hit == Hit::Apply {
                            skin::frame(win, false);
                        }
                        SetTimer(win, 1, 16, None);
                    }
                }
                WM_KEYDOWN => {
                    close = e.key(w);
                    SetTimer(win, 1, 16, None);
                }
                _ => return None,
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
    let mut editor = Editor::new(Prefs::default(), 0, 1.);
    editor.anim = false;
    for page in 0..PAGES.len() {
        editor.page = page;
        editor.part = 0;
        let c = Canvas::new(dc, (WIDTH, HEIGHT), 1.);
        editor.paint(&c);
        for part in 0..editor.pages() {
            editor.part = part;
            editor.paint(&c);
            for (i, field) in FIELDS
                .iter()
                .enumerate()
                .filter(|(_, f)| f.page == page)
                .skip(4 * part)
                .take(4)
            {
                assert!(
                    editor
                        .hits
                        .iter()
                        .any(|(_, h)| matches!(h,Hit::Select(k,_) if *k==i)),
                    "{}",
                    field.key
                );
            }
        }
        editor.part = 0;
        editor.paint(&c);
        if let Some(path) = folder
            && matches!(page, 0 | 6 | 7 | 10)
        {
            c.save_frame(PathBuf::from(path).join(if page == 0 {
                "appearance.bgr"
            } else if page == 7 {
                "audio.bgr"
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
