use super::*;
use std::os::windows::process::CommandExt;
#[derive(Default)]
pub(super) struct Tags {
    codec: String,
    fmt: String,
    depth: String,
    prim: String,
    gamma: String,
    matrix: String,
    range: String,
}
fn depth(fmt: &str) -> Option<usize> {
    let fmt = fmt.trim_end_matches(
        ["le", "be"]
            .iter()
            .find(|s| fmt.ends_with(**s))
            .copied()
            .unwrap_or(""),
    );
    match fmt {
        "p010" | "p210" | "p410" | "x2rgb10" | "v210" => Some(10),
        "p016" | "p216" | "rgb48" | "rgba64" | "bgr48" | "bgra64" => Some(16),
        "nv12" | "nv21" | "yuyv422" | "uyvy422" | "rgba" | "bgra" | "rgb24" | "bgr24" | "rgb0"
        | "bgr0" | "gray" => Some(8),
        _ if fmt.starts_with("yuv") || fmt.starts_with("gbr") || fmt.starts_with("gray") => {
            if fmt.ends_with('p') {
                Some(8)
            } else {
                [9, 10, 12, 14, 16, 32]
                    .into_iter()
                    .find(|d| fmt.ends_with(&d.to_string()))
            }
        }
        _ => None,
    }
}
impl Tags {
    fn parse(metadata: &str) -> Self {
        let field = |key: &str| {
            metadata
                .lines()
                .filter_map(|s| s.split_once('='))
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.trim())
                .filter(|v| !matches!(*v, "N/A" | "unknown" | "unspecified" | "0"))
                .unwrap_or("")
                .to_owned()
        };
        let fmt = field("pix_fmt");
        let bits = field("bits_per_raw_sample")
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=64).contains(n))
            .or_else(|| depth(&fmt));
        Self {
            codec: field("codec_name"),
            depth: bits.map_or_else(|| "—".into(), |n| format!("{n} bit")),
            fmt,
            prim: field("color_primaries"),
            gamma: field("color_transfer"),
            matrix: field("color_space"),
            range: field("color_range"),
        }
    }
    fn read(path: PathBuf, stream: Option<i64>) -> Option<Self> {
        if !path.is_file() {
            return None;
        }
        let mut process=std::process::Command::new(studio::ffmpeg()?.with_file_name("ffprobe.exe"))
            .creation_flags(0x08000000)
            .args(["-v","error","-protocol_whitelist","file","-select_streams",&stream.map_or_else(||"V:0".into(),|i|i.to_string()),"-show_entries","stream=codec_name,pix_fmt,bits_per_raw_sample,color_primaries,color_transfer,color_space,color_range","-of","default=nw=1","-i"])
            .arg(path).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().ok()?;
        let start = Instant::now();
        loop {
            match process.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if start.elapsed() < Duration::from_secs(5) => {
                    std::thread::sleep(Duration::from_millis(30))
                }
                _ => {
                    let _ = process.kill();
                    let _ = process.wait();
                    return None;
                }
            }
        }
        let out = process.wait_with_output().ok()?;
        let tags = Self::parse(std::str::from_utf8(&out.stdout).ok()?);
        (!tags.codec.is_empty()).then_some(tags)
    }
}
#[derive(Default)]
pub(super) struct Source {
    id: Option<(u64, Option<i64>)>,
    rx: Option<mpsc::Receiver<Option<Tags>>>,
    tags: Option<Tags>,
}
impl Source {
    pub fn update(&mut self, generation: u64, st: &session::Status, path: Option<PathBuf>) -> bool {
        let stream = st
            .tracks
            .iter()
            .find(|t| {
                t.get("type").and_then(Value::string) == Some("video")
                    && t.get("selected").is_some_and(Value::flag)
            })
            .and_then(|t| t.get("ff-index"))
            .and_then(Value::double)
            .filter(|n| *n >= 0.)
            .map(|n| n as i64);
        let id = Some((generation, stream));
        if self.id != id {
            self.id = id;
            self.tags = None;
            self.rx = None;
            if let Some(path) = path {
                let (tx, rx) = mpsc::channel();
                self.rx = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(Tags::read(path, stream));
                });
            }
            return true;
        }
        if let Some(rx) = &self.rx
            && let Ok(result) = rx.try_recv()
        {
            self.rx = None;
            self.tags = result;
            return true;
        }
        false
    }
}
fn named(s: &str) -> &str {
    match s {
        "bt.709" | "bt709" => "BT.709",
        "bt.2020" | "bt2020" => "BT.2020",
        "bt.1886" => "BT.1886",
        "pq" => "PQ",
        "hlg" => "HLG",
        "srgb" => "sRGB",
        "" | "unknown" => "—",
        _ => s,
    }
}
impl View {
    pub(super) fn signal_footer(&mut self, c: &Canvas, s: &Session, area: R, r: R) {
        let state = &s.scopes;
        let st = &s.st;
        let source = &state.source;
        let tags = source.tags.as_ref();
        let src = tags.map_or(if source.rx.is_some() { "…" } else { "—" }, |t| {
            t.depth.as_str()
        });
        let tr = locale::tr;
        let output = if s.ready {
            format!("{}  {}", named(&st.out_prim), named(&st.out_gamma))
        } else {
            "—".into()
        };
        let text = format!(
            "{} {}    ·    {} {}   {}",
            tr("素材"),
            if s.ready { src } else { "—" },
            tr(match state.region {
                1 => "中央 50%",
                2 => "滤镜后",
                _ => "输出",
            }),
            if state.region == 2 {
                format!("{}  {}", named(&st.prim), named(&st.gamma))
            } else {
                output.clone()
            },
            if state.details { "▴" } else { "▾" }
        );
        self.hits.push((r, ScopeDetails));
        if r.hit(self.mouse) || state.details {
            c.round(r, 5, c.p.hot);
        }
        c.text(
            R(r.0 + 5, r.1, r.2 - 10, r.3),
            &text,
            12,
            if state.details { c.p.accent } else { c.p.dim },
            false,
        );
        if !state.details {
            return;
        }
        let unknown = tr("未标记");
        let field = |v: &str| {
            if v.is_empty() {
                unknown.to_string()
            } else {
                named(v).to_string()
            }
        };
        let meta = tags
            .map(|t| format!("{}  /  {}", field(&t.prim), field(&t.gamma)))
            .unwrap_or_else(|| "—".into());
        let levels = tags
            .map(|t| format!("{}  /  {}", field(&t.matrix), field(&t.range)))
            .unwrap_or_else(|| "—".into());
        let codec = tags
            .map(|t| format!("{}   {}   {}", t.codec, t.fmt, t.depth))
            .unwrap_or_else(|| "—".into());
        let sample = state.current.as_ref().map_or_else(
            || "—".into(),
            |d| {
                format!(
                    "RGBA {} bit    {}",
                    if d.sample.depth { 16 } else { 8 },
                    tr(if d.sample.full { "全量" } else { "抽样" })
                )
            },
        );
        let rows = [
            ("素材", codec),
            ("原色 / 传递", meta),
            ("矩阵 / 范围", levels),
            (
                "解码解释",
                format!(
                    "{}   {}   {}   {}",
                    named(&st.prim),
                    named(&st.gamma),
                    named(&st.matrix),
                    named(&st.range)
                ),
            ),
            ("播放器输出", output),
            ("示波器回读", sample),
            (
                "计算参考",
                if state.native()
                    && state
                        .current
                        .as_ref()
                        .is_some_and(|d| !matches!(d.sample.trc, "PQ" | "HLG"))
                {
                    "SDR 100 nit".into()
                } else {
                    "—".into()
                },
            ),
        ];
        let row = ((r.1 - area.1 - 58) / 7).clamp(17, 27);
        let card = R(area.0 + 7, r.1 - row * 7 - 11, area.2 - 14, row * 7 + 8);
        self.hits.push((card, ScopeDetails));
        c.round(card, 7, c.p.layer);
        for (i, (name, value)) in rows.iter().enumerate() {
            let y = card.1 + 4 + row * i as i32;
            c.text(R(card.0 + 10, y, 110, row), name, 12, c.p.dim, false);
            c.text(
                R(card.0 + 126, y, card.2 - 134, row),
                value,
                12,
                c.p.ink,
                false,
            );
        }
    }
}
#[test]
fn no_invented_tags() {
    let a = Tags::parse("pix_fmt=yuv420p\ncolor_space=unknown\ncolor_primaries=unknown\n");
    assert_eq!(a.depth, "8 bit");
    assert_eq!(a.prim, "");
    assert_eq!(a.matrix, "");
    for (fmt, expected) in [
        ("p010le", 10),
        ("yuv422p10le", 10),
        ("rgba64be", 16),
        ("gbrapf32le", 32),
        ("d3d11", 0),
    ] {
        assert_eq!(depth(fmt).unwrap_or_default(), expected);
    }
    let t = Tags::parse("pix_fmt=yuv444p16le\nbits_per_raw_sample=12\ncolor_transfer=smpte2084");
    assert_eq!(
        (t.depth.as_str(), t.gamma.as_str()),
        ("12 bit", "smpte2084")
    );
}
