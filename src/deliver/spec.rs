//! Only explicit targets can reject a delivery. Differences from the reference
//! and missing measurements are reported separately for human review.
use super::{Audit, Command, CommandExt, Path, PathBuf, Stdio, engine, fs, io, studio};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Metric {
    Width,
    Height,
    Fps,
    Codec,
    Format,
    Bitrate,
    Range,
    Matrix,
    Transfer,
    Primaries,
    Alpha,
    Audio,
    AudioCodec,
    SampleRate,
    Channels,
    Loudness,
    Peak,
    Lra,
    Duration,
    TotalRate,
}
use Metric::*;

pub(super) type Facts = BTreeMap<Metric, String>;

impl Metric {
    pub fn label(self) -> &'static str {
        match self {
            Width => "宽度 · px",
            Height => "高度 · px",
            Fps => "帧率 · fps",
            Codec => "视频编码",
            Format => "像素格式",
            Bitrate => "视频码率 · kb/s",
            Range => "信号范围",
            Matrix => "色彩矩阵",
            Transfer => "传递特性",
            Primaries => "原色",
            Alpha => "Alpha 通道",
            Audio => "音轨",
            AudioCodec => "音频编码",
            SampleRate => "采样率 · Hz",
            Channels => "声道数",
            Loudness => "综合响度 · LUFS",
            Peak => "真峰值 · dBTP",
            Lra => "响度范围 · LU",
            Duration => "时长 · s",
            TotalRate => "总码率 · kb/s",
        }
    }
    fn compare(self) -> bool {
        !matches!(self, Bitrate | Loudness | Peak | Lra | Duration | TotalRate)
    }
    // Natural differences between clips are useful context, not limits.
    pub fn delta(self, value: &str, reference: &Facts) -> Option<String> {
        if !matches!(self, Bitrate | Loudness | Peak) {
            return None;
        }
        let actual = value.parse::<f64>().ok()?;
        let base = reference.get(&self)?.parse::<f64>().ok()?;
        if !actual.is_finite() || !base.is_finite() || actual == base {
            return None;
        }
        let diff = actual - base;
        match self {
            Bitrate if base > 0. => Some(format!("{:+.2}%", 100. * diff / base)),
            Loudness => Some(format!("{diff:+.1} LU")),
            Peak => Some(format!("{diff:+.1} dB")),
            _ => None,
        }
    }
    pub fn display(self, value: &str) -> String {
        match self {
            Alpha | Audio => match value {
                "yes" => "有".into(),
                "no" => "无".into(),
                _ => value.to_string(),
            },
            Fps if value.contains('/') => rate(value)
                .map(|n| format!("{n:.3} ({value})"))
                .unwrap_or_else(|| value.into()),
            Fps if value.len() > 10 => rate(value)
                .map(|n| format!("{n:.6}"))
                .unwrap_or_else(|| value.into()),
            _ => value.into(),
        }
    }
    fn same(self, actual: &str, expected: &str) -> bool {
        if self == Fps {
            rate(actual)
                .zip(rate(expected))
                .is_some_and(|(a, b)| (a - b).abs() <= 0.00051)
        } else {
            actual.eq_ignore_ascii_case(expected)
        }
    }
}

pub(super) fn rate(s: &str) -> Option<f64> {
    let (n, d) = s.split_once('/').unwrap_or((s, "1"));
    let d = d.parse::<f64>().ok()?;
    let n = n.parse::<f64>().ok()? / d;
    (d > 0. && n.is_finite() && n > 0.).then_some(n)
}

fn field<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    s.split('|').find_map(|entry| {
        let (k, v) = entry.split_once('=')?;
        (k.eq_ignore_ascii_case(key)
            && !matches!(v, "" | "unknown" | "N/A" | "0/0" | "unspecified"))
        .then_some(v)
    })
}

pub(super) fn metadata(path: &Path) -> io::Result<String> {
    let output = Command::new(studio::ffmpeg().ok_or(io::ErrorKind::NotFound)?.with_file_name("ffprobe.exe"))
        .creation_flags(0x08004000)
        .stdin(Stdio::null())
        .args(["-v","error","-protocol_whitelist","file,pipe","-show_entries",
            "stream=codec_name,codec_type,width,height,pix_fmt,color_range,color_space,color_transfer,color_primaries,avg_frame_rate,r_frame_rate,bit_rate,sample_rate,channels:stream_disposition=attached_pic:stream_tags=alpha_mode:format=duration,bit_rate",
            "-of","compact=p=0","-i"]).arg(path).output()?;
    if !output.status.success() {
        return Err(io::Error::other("无法读取素材参数"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}

pub(super) fn parse_metadata(s: &str, still: bool) -> io::Result<Facts> {
    let video = s.lines().find(|l| {
        field(l, "codec_type") == Some("video") && field(l, "disposition:attached_pic") != Some("1")
    });
    let sound = s.lines().find(|l| field(l, "codec_type") == Some("audio"));
    let mut facts = Facts::new();
    let kbps = |line: &str| {
        field(line, "bit_rate")?
            .parse::<u64>()
            .ok()
            .filter(|v| *v != 0)
            .map(|v| format!("{:.3}", v as f64 / 1000.))
    };
    if let Some(v) = video {
        for (key, metric) in [
            ("width", Width),
            ("height", Height),
            ("codec_name", Codec),
            ("pix_fmt", Format),
            ("color_range", Range),
            ("color_space", Matrix),
            ("color_primaries", Primaries),
            ("color_transfer", Transfer),
        ] {
            if let Some(value) = field(v, key) {
                facts.insert(metric, value.into());
            }
        }
        if let Some(pix) = field(v, "pix_fmt") {
            if engine::alpha_format(pix) || field(v, "tag:alpha_mode") == Some("1") {
                facts.insert(Alpha, "yes".into());
            } else if pix != "pal8" {
                facts.insert(Alpha, "no".into());
            }
        }
        if !still {
            if let Some(fps) = ["avg_frame_rate", "r_frame_rate"]
                .into_iter()
                .filter_map(|key| field(v, key))
                .find(|v| rate(v).is_some())
            {
                facts.insert(Fps, fps.into());
            }
            if let Some(v) = kbps(v) {
                facts.insert(Bitrate, v);
            }
        }
    } else if still || sound.is_none() {
        return Err(io::Error::other("未找到有效画面或音轨"));
    }
    if !still {
        facts.insert(Audio, if sound.is_some() { "yes" } else { "no" }.into());
        if let Some(a) = sound {
            for (key, metric) in [
                ("codec_name", AudioCodec),
                ("sample_rate", SampleRate),
                ("channels", Channels),
            ] {
                if let Some(value) = field(a, key) {
                    facts.insert(metric, value.into());
                }
            }
        }
        if let Some(f) = s.lines().find(|l| l.starts_with("duration=")) {
            if let Some(duration) = field(f, "duration") {
                facts.insert(Duration, duration.into());
            }
            if let Some(total) = kbps(f) {
                facts.insert(TotalRate, total);
            }
        }
    }
    Ok(facts)
}

pub(super) const TEMPLATE: &str = "\u{feff}\
# PvPlayer 交付标准 · UTF-8
# 删除需要启用的行首 #，修改等号右侧，保存后下一次检查自动应用。
# reference=yes 额外比较当前素材。改为 no 只检查自定义值。
# 码率采用视频流平均值，单位 kb/s。缺失时标为待复核。
# 编码和色彩参数沿用报告中的值，EXR 像素格式可填 rgba16f 或 rgba32f。
# 序列按播放器设定帧率检查。音频仅测首条音轨，响度单位 LUFS，真峰值单位 dBTP。
# 数值边界均包含等号。要求音轨或 Alpha 可填 yes 或 no。
# 帧率支持分数和小数。23.976 与 24000/1001 视为一致。
# 要恢复默认，保留 reference=yes 并注释其余设置。
reference=yes
# width=1920
# height=1080
# fps=24000/1001
# video_codec=h264
# pixel_format=yuv420p
# min_video_kbps=8000
# max_video_kbps=20000
# color_range=tv
# color_space=bt709
# color_transfer=bt709
# color_primaries=bt709
# alpha=no
# audio=yes
# audio_codec=aac
# sample_rate=48000
# channels=2
# min_lufs=-24
# max_lufs=-22
# max_dbtp=-1
";

#[derive(Default)]
struct Rule {
    exact: Option<String>,
    min: Option<f64>,
    max: Option<f64>,
}
impl Rule {
    fn matches(&self, metric: Metric, value: &str) -> bool {
        if let Some(expected) = &self.exact {
            return metric.same(value, expected);
        }
        value
            .parse::<f64>()
            .is_ok_and(|v| self.min.is_none_or(|n| v >= n) && self.max.is_none_or(|n| v <= n))
    }
    fn label(&self, metric: Metric) -> String {
        match (&self.exact, self.min, self.max) {
            (Some(value), _, _) => metric.display(value),
            (_, Some(a), Some(b)) => format!("{a} ~ {b}"),
            (_, Some(a), _) => format!("≥ {a}"),
            (_, _, Some(b)) => format!("≤ {b}"),
            _ => unreachable!(),
        }
    }
}

pub(super) struct Standard {
    pub reference: bool,
    rules: BTreeMap<Metric, Rule>,
}

pub(super) fn profile_path() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("PvPlayer")
            .join("delivery.txt"),
    )
}

impl Standard {
    pub fn load() -> io::Result<Self> {
        use std::io::Read;
        let mut text = String::new();
        if let Some(path) = profile_path() {
            match fs::File::open(path) {
                Ok(file) => {
                    file.take(65537)
                        .read_to_string(&mut text)
                        .map_err(|_| io::Error::other("请用 UTF-8 保存交付标准"))?;
                    if text.len() > 65536 {
                        return Err(io::Error::other("交付标准文件超过 64 KiB"));
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => return Err(io::Error::other("无法读取交付标准，请检查文件权限")),
            }
        }
        Self::parse(&text)
    }
    pub fn parse(text: &str) -> io::Result<Self> {
        let mut out = Self {
            reference: true,
            rules: BTreeMap::new(),
        };
        let mut keys = BTreeSet::new();
        for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            let invalid = || {
                io::Error::other(format!(
                    "交付标准第 {} 行有误，请检查名称、数值或重复项",
                    i + 1
                ))
            };
            let (key, value) = line.split_once('=').ok_or_else(invalid)?;
            let key = key.trim();
            let value = value.trim().to_ascii_lowercase();
            if !keys.insert(key) || value.is_empty() || value.len() > 80 {
                return Err(invalid());
            }
            let metric = match key {
                "reference" if matches!(value.as_str(), "yes" | "no") => {
                    out.reference = value == "yes";
                    continue;
                }
                "width" => Width,
                "height" => Height,
                "fps" => Fps,
                "video_codec" => Codec,
                "pixel_format" => Format,
                "min_video_kbps" | "max_video_kbps" => Bitrate,
                "color_range" => Range,
                "color_space" => Matrix,
                "color_transfer" => Transfer,
                "color_primaries" => Primaries,
                "alpha" => Alpha,
                "audio" => Audio,
                "audio_codec" => AudioCodec,
                "sample_rate" => SampleRate,
                "channels" => Channels,
                "min_lufs" | "max_lufs" => Loudness,
                "max_dbtp" => Peak,
                _ => return Err(invalid()),
            };
            let rule = out.rules.entry(metric).or_default();
            if matches!(metric, Bitrate | Loudness | Peak) {
                let v = value
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite() && (metric != Bitrate || *v > 0.))
                    .ok_or_else(invalid)?;
                if key.starts_with("min_") {
                    rule.min = Some(v)
                } else {
                    rule.max = Some(v)
                }
                if rule.min.zip(rule.max).is_some_and(|(a, b)| a > b) {
                    return Err(invalid());
                }
            } else {
                rule.exact = Some(match metric {
                    Width | Height | SampleRate | Channels => value
                        .parse::<u32>()
                        .ok()
                        .filter(|v| *v > 0)
                        .ok_or_else(invalid)?
                        .to_string(),
                    Fps if rate(&value).is_some() => value,
                    Fps => return Err(invalid()),
                    Alpha | Audio if !matches!(value.as_str(), "yes" | "no") => {
                        return Err(invalid());
                    }
                    _ if value.chars().all(|c| {
                        c.is_ascii_alphanumeric()
                            || "-_.".contains(c)
                            || metric == Format && c == '/'
                    }) =>
                    {
                        value
                    }
                    _ => return Err(invalid()),
                });
            }
        }
        if !out.reference && out.rules.is_empty() {
            return Err(io::Error::other("已关闭参考比较，请至少设置一项交付标准"));
        }
        if out.rules.get(&Audio).and_then(|r| r.exact.as_deref()) == Some("no")
            && [AudioCodec, SampleRate, Channels, Loudness, Peak]
                .iter()
                .any(|k| out.rules.contains_key(k))
        {
            return Err(io::Error::other("交付标准同时要求无音轨和音频指标"));
        }
        Ok(out)
    }

    pub fn targets(&self) -> Facts {
        self.rules.iter().map(|(&k, r)| (k, r.label(k))).collect()
    }

    pub fn check(&self, reference: &Facts, audit: &mut Audit) {
        for (&key, rule) in &self.rules {
            let goal = rule.label(key);
            let label = key.label();
            match audit.facts.get(&key) {
                None => audit
                    .review
                    .push(format!("{label} 未标记或无法测量，要求 {goal}")),
                Some(value) if !rule.matches(key, value) => audit
                    .fail
                    .push(format!("{label} 实测 {}，要求 {goal}", key.display(value))),
                _ => {}
            }
        }
        if self.reference {
            for (&key, expected) in reference {
                if !key.compare() {
                    continue;
                }
                let got = audit.facts.get(&key);
                if !got.is_some_and(|v| key.same(v, expected)) {
                    audit.review.push(format!(
                        "{} {}，参考 {}",
                        key.label(),
                        got.map_or_else(|| "未标记".into(), |s| key.display(s)),
                        key.display(expected)
                    ))
                }
            }
        }
    }
}
