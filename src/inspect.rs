use super::*;
use pvplayer::mpv::{Mpv, sys};
use std::{path::Path, sync::mpsc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Channel {
    #[default]
    Composite,
    AlphaOnly,
    Rgb,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Interpretation {
    #[default]
    Auto,
    Straight,
    Premul,
}
impl Interpretation {
    pub fn label(self, detected: &str) -> &'static str {
        match (self, detected) {
            (Self::Straight, _) => "直通",
            (Self::Premul, _) => "预乘",
            (_, "straight") => "自动 · 直通",
            (_, "premul" | "premultiplied") => "自动 · 预乘",
            _ => "未标记",
        }
    }
}
#[derive(Default)]
pub struct Monitor {
    pub lut: Option<PathBuf>,
    pub enabled: bool,
    pub channel: Channel,
    pub interpretation: Interpretation,
    pub probing: bool,
    pub probe: Option<Probe>,
}
impl Monitor {
    pub fn name(&self) -> String {
        match &self.lut {
            None => "关闭".into(),
            Some(path) => format!(
                "{} · {}",
                if self.enabled { "开启" } else { "旁路" },
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
        }
    }
    pub fn apply(&self, m: &Mpv) {
        let file = self
            .lut
            .as_deref()
            .filter(|_| self.enabled && self.channel != Channel::AlphaOnly)
            .unwrap_or(Path::new(""));
        m.command(593, &["set", "lut-type", "native"]);
        m.command(594, &["set", "lut", &file.to_string_lossy()]);
    }
    pub fn filter(&self, m: &Mpv) {
        let vf = match (self.channel, self.interpretation) {
            (Channel::AlphaOnly, _) => "lavfi=[alphaextract]",
            (Channel::Rgb, _) => "lavfi=[format=rgb24]",
            (_, Interpretation::Straight) => "format=alpha=straight",
            (_, Interpretation::Premul) => "format=alpha=premul",
            _ => "",
        };
        m.command(592, &["vf", "set", vf]);
        if self.lut.is_some() {
            self.apply(m);
        }
    }
    pub fn reset_source(&mut self, m: &Mpv) {
        let modified =
            self.channel != Channel::Composite || self.interpretation != Interpretation::Auto;
        self.probing = false;
        self.probe = None;
        self.channel = Channel::Composite;
        self.interpretation = Interpretation::Auto;
        if modified {
            self.filter(m);
        }
    }
}
fn validate_cube(data: &str) -> bool {
    let mut size = None;
    let mut count = 0usize;
    for line in data.trim_start_matches('\u{feff}').lines() {
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() || line.starts_with("TITLE ") {
            continue;
        }
        let mut fields = line.split_whitespace();
        let first = fields.next().unwrap();
        if first == "LUT_3D_SIZE" {
            if size.is_some() {
                return false;
            }
            size = fields
                .next()
                .and_then(|x| x.parse::<usize>().ok())
                .filter(|n| (2..=128).contains(n));
            if size.is_none() || fields.next().is_some() {
                return false;
            }
            continue;
        }
        let header = matches!(first, "DOMAIN_MIN" | "DOMAIN_MAX");
        let mut values = (!header).then_some(first).into_iter().chain(fields);
        for _ in 0..3 {
            if !values
                .next()
                .and_then(|s| s.parse::<f32>().ok())
                .is_some_and(f32::is_finite)
            {
                return false;
            }
        }
        if values.next().is_some() {
            return false;
        }
        if !header {
            count += 1;
        }
    }
    size.is_some_and(|s| s * s * s == count)
}
impl Session {
    pub fn load_lut(&mut self, path: PathBuf) -> Result<(), String> {
        if !self.st.vo.is_empty() && self.st.vo != "gpu-next" {
            return Err("监看 LUT 需要 gpu-next".into());
        }
        if !path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("cube"))
            || !std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() < 96 * 1024 * 1024)
        {
            return Err("请选择 96 MB 以内的 .cube 文件".into());
        }
        let data = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        if !validate_cube(&data) {
            return Err("无效的 3D CUBE · 支持 2 至 128 阶".into());
        }
        self.monitor.probe = None;
        self.monitor.lut = Some(path);
        self.monitor.enabled = true;
        self.monitor.apply(&self.m);
        Ok(())
    }
    pub fn set_channel(&mut self, channel: Channel, interpretation: Interpretation) {
        if !self.st.has_alpha()
            && self.monitor.channel == Channel::Composite
            && channel != Channel::Composite
        {
            self.notice = Some("当前素材没有 Alpha 通道".into());
            return;
        }
        self.monitor.channel = channel;
        self.monitor.interpretation = interpretation;
        self.monitor.probe = None;
        if let Some(seq) = &self.seq {
            self.m
                .command(592, &["vf", "set", &seq.filter(channel, interpretation)]);
            seq.composite(self);
            self.monitor.apply(&self.m);
        } else {
            self.monitor.filter(&self.m);
        }
        self.notice = Some(match channel {
            Channel::AlphaOnly => "Alpha 灰度 · 白色为不透明".into(),
            Channel::Rgb => "RGB · 忽略透明度".into(),
            Channel::Composite => format!("合成 · {}", interpretation.label(&self.st.alpha)),
        });
    }
}
pub struct Pixels {
    pub w: usize,
    pub h: usize,
    stride: usize,
    bytes: Vec<u8>,
}
impl Pixels {
    pub fn read(mut shot: Value) -> Option<Self> {
        let n = |k| usize::try_from(shot.get(k)?.int()?).ok();
        let (w, h, stride) = (n("w")?, n("h")?, n("stride")?);
        if w == 0
            || h == 0
            || w > 16384
            || h > 16384
            || stride < w * 4
            || shot.get("format")?.string()? != "rgba"
        {
            return None;
        }
        let Value::Map(ref mut pairs) = shot else {
            return None;
        };
        let Value::Bytes(bytes) = &mut pairs.iter_mut().find(|(k, _)| k == "data")?.1 else {
            return None;
        };
        if stride.checked_mul(h)? > bytes.len() {
            return None;
        }
        Some(Self {
            w,
            h,
            stride,
            bytes: std::mem::take(bytes),
        })
    }
    pub fn at(&self, x: usize, y: usize) -> [u8; 4] {
        let offset = self.stride * y.min(self.h - 1) + x.min(self.w - 1) * 4;
        self.bytes[offset..offset + 4].try_into().unwrap()
    }
}
// Independent unfiltered software frame. Never sample the checkerboard as source alpha.
pub fn source(path: &Path, time: f64) -> Option<Pixels> {
    let mut m = Mpv::new(
        sys::api().ok()?,
        &[
            ("config", "no"),
            ("load-scripts", "no"),
            ("ytdl", "no"),
            ("vo", "null"),
            ("aid", "no"),
            ("sid", "no"),
            ("sub-auto", "no"),
            ("pause", "yes"),
            ("keep-open", "yes"),
            ("hwdec", "no"),
            ("vd-lavc-threads", "4"),
            ("video-rotate", "no"),
        ],
    )
    .ok()?;
    if !crate::sequence::preview(&m, path) {
        engine::load(&m, path, 81);
    }
    preview::wait(&mut m, false)?;
    if time > 0. {
        m.command(90, &["seek", &time.to_string(), "absolute+exact"]);
        preview::wait(&mut m, false)?;
    }
    m.command(91, &["screenshot-raw", "video", "rgba"]);
    Pixels::read(preview::wait(&mut m, true)?)
}
enum SourceSample {
    Byte(Pixels),
    Exr(crate::layers::FloatFrame),
}
pub struct Probe {
    at: f64,
    rx: mpsc::Receiver<Option<SourceSample>>,
    source: Option<SourceSample>,
    pub output: Option<Pixels>,
    pub id: u64,
}
impl Probe {
    fn start(s: &Session) -> Option<Self> {
        // A full 8K RGBA readback is over 120 MiB. Coalesce repeat key events.
        static BUSY: AtomicBool = AtomicBool::new(false);
        if BUSY.swap(true, Ordering::AcqRel) {
            return None;
        }
        let at = s.st.clamp(s.st.time());
        let (file, source_at) = s.seq.as_ref().map_or_else(
            || (s.queue.current().unwrap().to_owned(), at),
            |q| {
                if q.layers.is_some() {
                    (q.path.clone(), at)
                } else {
                    (q.source(at).to_owned(), 0.)
                }
            },
        );
        let exr = s.seq.as_ref().and_then(|q| {
            let path = q.source(at);
            path.extension()?.eq_ignore_ascii_case("exr").then(|| {
                (
                    path.to_owned(),
                    q.layers.as_ref().map(|l| l.list[l.selected].clone()),
                )
            })
        });
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let frame = exr
                .and_then(|(file, layer)| crate::layers::FloatFrame::read(&file, layer.as_ref()))
                .map(SourceSample::Exr)
                .or_else(|| source(&file, source_at).map(SourceSample::Byte));
            let _ = tx.send(frame);
            BUSY.store(false, Ordering::Release);
        });
        let id = crate::session::request_id(
            crate::session::PROBE_BASE,
            NEXT.fetch_add(1, Ordering::Relaxed),
        );
        s.m.command(id, &["screenshot-raw", "window", "rgba"]);
        Some(Self {
            at,
            rx,
            source: None,
            output: None,
            id,
        })
    }
    fn label(&mut self, area: R, mouse: (i32, i32), st: &session::Status) -> String {
        if self.source.is_none() {
            match self.rx.try_recv() {
                Ok(v) => self.source = v,
                Err(mpsc::TryRecvError::Empty) => return "正在读取源像素…".into(),
                _ => {}
            }
        }
        let Some(raw) = self.source.as_ref() else {
            return "无法读取像素".into();
        };
        if !area.hit(mouse) {
            return "将指针移到画面内取样 · X 退出".into();
        }
        let (u, v) = (
            (mouse.0 - area.0) as f64 / area.2 as f64,
            (mouse.1 - area.1) as f64 / area.3 as f64,
        );
        let (width, height) = match raw {
            SourceSample::Byte(p) => (p.w, p.h),
            SourceSample::Exr(p) => (p.width, p.height),
        };
        let mut ratio = if st.aspect > 0. {
            st.aspect
        } else {
            width as f64 / height as f64
        };
        if matches!(st.rotation, 90 | 270) {
            ratio = 1. / ratio;
        }
        let fit = area.2 as f64 / area.3 as f64 / ratio;
        let (x, y) = ((u - 0.5) * fit.max(1.) + 0.5, (v - 0.5) / fit.min(1.) + 0.5);
        let (x, y) = match st.rotation {
            90 => (y, 1. - x),
            180 => (1. - x, 1. - y),
            270 => (1. - y, x),
            _ => (x, y),
        };
        if !(0.0..=1.).contains(&x) || !(0.0..=1.).contains(&y) {
            return "黑边区域 · 移至有效画面".into();
        }
        let (x, y) = (
            ((x * width as f64) as usize).min(width - 1),
            ((y * height as f64) as usize).min(height - 1),
        );
        let out = self.output.as_ref().map_or(String::new(), |p| {
            let [r, g, b, _] = p.at((u * p.w as f64) as usize, (v * p.h as f64) as usize);
            format!("    输出 RGB  {r}  {g}  {b}")
        });
        let raw = match raw {
            SourceSample::Exr(p) => {
                let [r, g, b, a] = p.rgba(x, y);
                return format!("X {x}   Y {y}    EXR RGBA  {r:.6}  {g:.6}  {b:.6}  {a:.6}{out}");
            }
            SourceSample::Byte(p) => p,
        };
        let [r, g, b, a] = raw.at(x, y);
        format!("X {x}   Y {y}     取样 RGBA  {r}  {g}  {b}  {a}  ·  8 bit{out}")
    }
}
static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
impl App {
    pub fn inspect_tick(&mut self) {
        self.v.sample = None;
        let s = &mut self.session;
        if self.compare.is_some() || !s.ready || !s.st.pause {
            s.monitor.probe = None;
            if !s.st.pause || self.compare.is_some() {
                s.monitor.probing = false;
            }
        }
        if self.compare.is_some() || !s.ready {
            return;
        }
        if s.monitor.channel != Channel::Composite
            || s.monitor.lut.is_some()
            || s.monitor.interpretation != Interpretation::Auto
        {
            let ch = match s.monitor.channel {
                Channel::AlphaOnly => "Alpha 灰度",
                Channel::Rgb => "原色 RGB",
                _ => "合成",
            };
            self.v.banner = Some([
                format!(
                    "{ch}     {}     ·     监看 LUT   {}",
                    s.monitor.interpretation.label(&s.st.alpha),
                    if s.monitor.channel == Channel::AlphaOnly {
                        "自动旁路".into()
                    } else {
                        s.monitor.name()
                    }
                ),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ]);
        }
        if s.monitor.probing && s.st.pause && s.settled() && !s.scrubbing {
            if s.monitor
                .probe
                .as_ref()
                .is_none_or(|p| (p.at - s.st.clamp(s.st.time())).abs() > 0.001)
            {
                s.monitor.probe = Probe::start(s);
            }
            let Some(p) = s.monitor.probe.as_mut() else {
                return;
            };
            self.v.sample = Some(
                p.label(self.v.viewport(), self.v.mouse, &s.st)
                    + "     "
                    + s.monitor.interpretation.label(&s.st.alpha),
            );
        }
    }
}
#[test]
fn cube_shape() {
    let data = format!("LUT_3D_SIZE 2\n{}", "1 0 0\n".repeat(8));
    assert!(validate_cube(&data));
    assert!(!validate_cube(&data.replace("1 0 0", "NaN 0 0")));
    assert!(!validate_cube(&data.replace("SIZE 2", "SIZE 128")));
}

#[test]
#[ignore = "requires generated transparent samples"]
fn inspect_decoded_alpha() {
    for name in [
        "alpha-4444.mov",
        "alpha-qtrle.mov",
        "alpha-png.mov",
        "alpha-xq.mov",
    ] {
        let raw = source(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("samples")
                .join(name),
            0.5,
        )
        .unwrap();
        let a = [raw.w / 8, raw.w / 2, raw.w * 7 / 8].map(|x| raw.at(x, raw.h / 2)[3]);
        eprintln!("SOURCE {name} Alpha={a:?}");
        assert!(a[0] < 4 && a[1].abs_diff(128) < 4 && a[2] > 251);
    }
}
