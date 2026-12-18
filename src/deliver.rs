//! User initiated, local-only exports and delivery checks. No shell, no in-place edits.
use super::*;
use std::{
    fs,
    io::{self, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Kind {
    Fast,
    Exact,
    Sheet,
    Png,
    Matte,
    Exr,
    Pair,
}
use Kind::*;
struct Request {
    kind: Kind,
    file: PathBuf,
    start: f64,
    duration: f64,
    pair: Option<(PathBuf, f64)>,
    pass: Option<layers::Pass>,
}
fn checked(c: &mut Command) -> io::Result<()> {
    if c.stdout(Stdio::null()).status()?.success() {
        Ok(())
    } else {
        Err(io::Error::other("编码失败，请检查格式、通道和可用空间"))
    }
}
fn direct() -> io::Result<Command> {
    let mut c = Command::new(studio::ffmpeg().ok_or(io::ErrorKind::NotFound)?);
    c.creation_flags(0x08004000)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-protocol_whitelist",
            "file,pipe",
            "-threads",
            "2",
        ])
        .stderr(Stdio::null())
        .stdout(Stdio::null());
    Ok(c)
}
fn still_options(kind: Kind, c: &mut Command) {
    match kind {
        Matte => {
            c.args(["-vf", "alphaextract,format=gray16be"]);
        }
        Exr => {
            c.args(["-pix_fmt", "gbrapf32le", "-compression", "zip16"]);
        }
        Png => {
            c.args(["-pix_fmt", "rgba64be"]);
        }
        _ => {}
    }
    c.args(["-frames:v", "1", "-an", "-f", "image2", "-update", "1"]);
}
fn publish(path: &Path, write: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
    if path.exists() {
        return Err(io::Error::other("文件已存在，请使用新文件名"));
    }
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let tmp = path.with_file_name(format!("pv-{}-{t}.{ext}", std::process::id()));
    if tmp.exists() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let out = write(&tmp).and_then(|()| {
        if fs::metadata(&tmp)?.len() == 0 {
            return Err(io::Error::other("指定时间未读到画面"));
        }
        // Windows move without replacement also works on exFAT volumes.
        let a = wide(tmp.as_os_str());
        let b = wide(path.as_os_str());
        if unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileW(a.as_ptr(), b.as_ptr()) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    });
    if out.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    out
}
impl Request {
    fn encode(self, out: &Path) -> io::Result<()> {
        if let Some(pass) = &self.pass {
            let frame = layers::FloatFrame::read(&self.file, Some(pass))
                .ok_or_else(|| io::Error::other("无法读取所选 EXR 图层"))?;
            let mut c = direct()?;
            c.args([
                "-f",
                "rawvideo",
                "-video_size",
                &format!("{}x{}", frame.width, frame.height),
                "-pixel_format",
                if frame.data.len() == frame.width * frame.height * 16 {
                    "gbrapf32le"
                } else {
                    "gbrpf32le"
                },
                "-i",
                "pipe:0",
            ]);
            still_options(self.kind, &mut c);
            let mut child = c.arg("-n").arg(out).stdin(Stdio::piped()).spawn()?;
            let r = child.stdin.take().unwrap().write_all(&frame.data);
            if !child.wait()?.success() {
                return Err(io::Error::other("图层转换失败"));
            }
            return r;
        }
        let mut c = studio::decoder(&self.file, "2", self.start)?;
        match self.kind {
            Fast | Exact => {
                c.args([
                    "-t",
                    &format!("{:.9}", self.duration),
                    "-map",
                    "0:v:0",
                    "-map",
                    "0:a?",
                ]);
                if self.kind == Fast {
                    c.args(["-c", "copy", "-avoid_negative_ts", "make_zero"]);
                } else {
                    c.args([
                        "-c:v",
                        "ffv1",
                        "-level",
                        "3",
                        "-threads",
                        "2",
                        "-c:a",
                        "pcm_f32le",
                    ]);
                }
            }
            Pair => {
                let (other, t) = self.pair.ok_or(io::ErrorKind::InvalidInput)?;
                c.args(["-ss",&t.to_string(),"-protocol_whitelist","file,pipe","-i"]).arg(other).args(["-filter_complex","[0:v]scale=960:540:force_original_aspect_ratio=decrease,pad=960:540:(ow-iw)/2:(oh-ih)/2,setsar=1[a];[1:v]scale=960:540:force_original_aspect_ratio=decrease,pad=960:540:(ow-iw)/2:(oh-ih)/2,setsar=1[b];[a][b]hstack=inputs=2","-frames:v","1","-an","-update","1"]);
            }
            Sheet => {
                c.args(["-vf",&format!("fps=fps={:.9}:round=up,scale=384:216:force_original_aspect_ratio=decrease,pad=384:216:(ow-iw)/2:(oh-ih)/2,tile=4x4:padding=4:margin=4:color=0x12151a",16./self.duration.max(0.04)),"-frames:v","1","-an","-update","1"]);
            }
            kind => still_options(kind, &mut c),
        }
        checked(c.arg("-n").arg(out))
    }
}

#[derive(Default)]
struct Counts {
    bad: usize,
    residue: usize,
    semi: usize,
    low: usize,
    high: usize,
}
impl Counts {
    fn pixel(&mut self, c: [f32; 4]) {
        if c.iter().any(|v| !v.is_finite()) {
            self.bad += 1;
            return;
        }
        self.semi += usize::from(c[3] > 0. && c[3] < 1.);
        self.residue += usize::from(c[3] == 0. && c[..3].iter().any(|v| v.abs() > 0.00001));
        self.low += usize::from(c[..3].iter().any(|&v| v < 0.));
        self.high += usize::from(c[..3].iter().any(|&v| v > 1.));
    }
}
fn pixels(path: &Path, pass: Option<&layers::Pass>) -> String {
    let mut counts = Counts::default();
    let mut size = String::new();
    if path
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("exr"))
    {
        if let Some(frame) = layers::FloatFrame::read(path, pass) {
            size = format!("{}×{} EXR", frame.width, frame.height);
            for y in 0..frame.height {
                for x in 0..frame.width {
                    counts.pixel(frame.rgba(x, y))
                }
            }
        }
    } else if let Some(frame) = inspect::source(path, 0.) {
        size = format!("{}×{} 8 bit", frame.w, frame.h);
        for y in 0..frame.h {
            for x in 0..frame.w {
                counts.pixel(frame.at(x, y).map(|i| i as f32 / 255.))
            }
        }
    }
    if size.is_empty() {
        return "未读到像素".into();
    }
    format!(
        "{size} · 非有限值 {} · 负值 {} · 超过 1 {} · 半透明 {} · 透明区 RGB 残留 {}",
        counts.bad, counts.low, counts.high, counts.semi, counts.residue
    )
}
fn metadata(path: &Path) -> io::Result<String> {
    let output=Command::new(studio::ffmpeg().ok_or(io::ErrorKind::NotFound)?.with_file_name("ffprobe.exe"))
        .creation_flags(0x08004000).args(["-v","error","-protocol_whitelist","file,pipe","-show_entries","stream=codec_name,width,height,pix_fmt,color_space,color_transfer,color_primaries,avg_frame_rate,bit_rate,sample_rate,channels:format=duration,bit_rate","-of","compact=p=0","-i"]).arg(path).output()?;
    if !output.status.success() {
        return Err(io::Error::other("无法读取素材参数"));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().into())
}
fn field<'a>(s: &'a str, k: &str) -> Option<&'a str> {
    s.split('|').find_map(|e| {
        let (key, value) = e.split_once('=')?;
        (key == k && !matches!(value, "unknown" | "N/A" | "0/0")).then_some(value)
    })
}
fn differences(reference: &str, actual: &str) -> String {
    let video = |s: &str| {
        s.lines()
            .find(|l| l.contains("width="))
            .unwrap_or("")
            .to_owned()
    };
    let (a, b) = (video(reference), video(actual));
    if a.is_empty() || b.is_empty() {
        return "无有效视频规格可比较".into();
    }
    let mut flags = vec![];
    for k in [
        "width",
        "height",
        "codec_name",
        "pix_fmt",
        "color_space",
        "color_transfer",
        "color_primaries",
        "avg_frame_rate",
    ] {
        if let Some(expected) = field(&a, k) {
            let value = field(&b, k).unwrap_or("未标记");
            if expected != value {
                flags.push(format!("{k} {value}（参考 {expected}）"))
            }
        }
    }
    if flags.is_empty() {
        "已知画面规格一致".into()
    } else {
        flags.join(" · ")
    }
}
fn audio(path: &Path) -> String {
    let Ok(mut c) = studio::command(path) else {
        return "不可用".into();
    };
    let Ok(o) = c
        .args([
            "-loglevel",
            "info",
            "-nostats",
            "-map",
            "0:a:0",
            "-af",
            "ebur128=peak=true:framelog=verbose",
            "-f",
            "null",
            "-",
        ])
        .stderr(Stdio::piped())
        .output()
    else {
        return "无法分析".into();
    };
    if !o.status.success() {
        return "没有可分析的第一音轨".into();
    }
    String::from_utf8_lossy(&o.stderr)
        .lines()
        .map(str::trim)
        .filter(|l| ["I:", "LRA:", "Peak:"].iter().any(|k| l.starts_with(k)))
        .collect::<Vec<_>>()
        .join(" · ")
}
impl App {
    pub fn deliver(&mut self, kind: Kind) {
        let s = &self.session;
        let Some(file) = creator::current(s) else {
            return;
        };
        let time = s.st.snap(s.st.time());
        let (start, duration) = match kind {
            Fast | Exact => match s.st.a.zip(s.st.b).filter(|(a, b)| b > a) {
                Some((a, b)) => (a, b - a),
                None => return,
            },
            Sheet => (0., s.st.dur),
            _ => (if s.seq.is_some() { 0. } else { time }, 0.),
        };
        let pair = self
            .compare
            .as_ref()
            .and_then(|b| Some((creator::current(&b.b)?, b.b.st.snap(b.b.st.time()))));
        if kind == Pair
            && self
                .compare
                .as_ref()
                .is_none_or(|c| !c.synced || !c.overlap)
        {
            self.session.notice = Some("请等待两版同步后再导出".into());
            return;
        }
        let pass = s
            .seq
            .as_ref()
            .and_then(|q| q.layers.as_ref())
            .map(|l| l.list[l.selected].clone());
        let job = Request {
            kind,
            file,
            start,
            duration,
            pair,
            pass,
        };
        let ext = match kind {
            Fast | Exact => "mkv",
            Exr => "exr",
            _ => "png",
        };
        let Some(out) = input::file_dialog(
            self.win,
            true,
            &format!("{} \0*.{ext}\0", ext.to_uppercase()),
            ext,
        ) else {
            return;
        };
        if !out.extension().is_some_and(|v| v.eq_ignore_ascii_case(ext)) {
            self.session.notice = Some(format!("请使用 .{ext} 扩展名"));
            return;
        }
        self.session.notice = Some("正在后台导出…".into());
        self.background(move || {
            Some(match publish(&out, |tmp| job.encode(tmp)) {
                Ok(()) => format!("导出完成 · {}", out.display()),
                Err(e) => e.to_string(),
            })
        })
    }
    pub fn inspect_assets(&mut self) {
        use std::sync::{Arc, atomic::Ordering};
        if Arc::strong_count(&self.creator.checking) > 1 {
            self.creator.checking.store(true, Ordering::Release);
            self.session.notice = Some("处理完当前文件后停止".into());
            return;
        }
        let s = &self.session;
        let Some(path) = input::file_dialog(self.win, true, "交付报告\0*.txt\0", "txt") else {
            return;
        };
        let paths = s.queue.items().to_vec();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
        {
            self.session.notice = Some("请选择 .txt 文件名".into());
            return;
        }
        let Some(reference) = s.queue.current().map(Path::to_owned) else {
            return;
        };
        let tx = self.jobs.0.clone();
        let stop = self.creator.checking.clone();
        stop.store(false, Ordering::Release);
        let single = s.seq.as_ref().map(|q| {
            (
                q.files.clone(),
                q.gaps,
                q.fps,
                q.layers.as_ref().map(|l| l.list[l.selected].clone()),
            )
        });
        self.session.notice = Some("正在后台检查素材…".into());
        self.background(move||{
            let mut stamp=Instant::now();
            let mut progress=|i:usize,n:usize|->io::Result<()>{
                if stop.load(Ordering::Acquire){return Err(io::Error::other("交付检查已取消"))}
                if stamp.elapsed().as_secs()>=2{
                    stamp=Instant::now();
                    let _=tx.send(format!("交付检查  {} / {n}",i+1));
                }
                Ok(())
            };
            let result=publish(&path,|out|{
                let mut f=io::BufWriter::new(fs::File::create_new(out)?);
                writeln!(f,"\u{feff}PvPlayer · 交付检查\n超过 1 的线性值和透明区非零 RGB 仅供检查。音频分析第一音轨。\n")?;
                if let Some((files,gaps,fps,pass))=single{
                    writeln!(f,"序列 {} 帧 · {fps:.3} fps · 缺帧 {gaps}",files.len())?;
                    for (i,file) in files.iter().enumerate(){
                        progress(i,files.len())?;
                        if i>0 && file==&files[i-1]{continue}
                        writeln!(f,"{}    {}",file.display(),pixels(file,pass.as_ref()))?;
                    }
                }else{
                    let baseline=metadata(&reference)?;
                    writeln!(f,"参考素材 · {}\n{baseline}\n",reference.display())?;
                    for (i,file) in paths.iter().enumerate(){
                        progress(i,paths.len())?;
                        let spec=metadata(file).unwrap_or_else(|e|e.to_string());
                        writeln!(f,"{}\n{}\n{spec}\n{}\n",file.display(),differences(&baseline,&spec),audio(file))?;
                    }
                }
                if stop.load(Ordering::Acquire){return Err(io::Error::other("交付检查已取消"))}
                f.flush()
            });
            Some(match result{Ok(())=>format!("交付报告 · {}",path.display()),Err(e)=>e.to_string()})
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_tags_are_not_assumed() {
        let a = "width=1920|height=1080|pix_fmt=yuv420p|color_primaries=bt709\nbit_rate=123";
        let b = "width=1920|height=1080|pix_fmt=yuv420p|color_primaries=unknown";
        assert!(differences(a, b).contains("未标记"));
        assert!(differences(a, &a.replace("1080", "720")).contains("720"));
        assert!(differences(a, a).contains("一致"));
    }
    #[test]
    #[ignore = "requires bundled FFmpeg, FFprobe, and media samples"]
    fn creator_export_matrix() {
        let dir = std::env::temp_dir().join(format!(
            "pv-creator-{}-{}",
            std::process::id(),
            std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples");
        let video = sample.join("h264-aac.mp4");
        let alpha = sample.join("alpha-4444.mov");
        for (kind, ext) in [
            (Fast, "mkv"),
            (Exact, "mkv"),
            (Png, "png"),
            (Matte, "png"),
            (Exr, "exr"),
            (Pair, "png"),
            (Sheet, "png"),
        ] {
            let out = dir.join(format!("{kind:?}.{ext}"));
            let request = Request {
                kind,
                file: if matches!(kind, Matte | Png | Exr) {
                    alpha.clone()
                } else {
                    video.clone()
                },
                pair: Some((video.clone(), 0.1)),
                start: if kind == Sheet { 0. } else { 0.1 },
                duration: 0.5,
                pass: None,
            };
            publish(&out, |p| request.encode(p)).unwrap_or_else(|e| panic!("{kind:?} {e}"));
            let info = metadata(&out).unwrap();
            eprintln!("{kind:?} {info}");
            let check = match kind {
                Fast => "codec_name=h264",
                Exact => "codec_name=ffv1",
                Png => "rgba64",
                Matte => "gray16",
                Exr => "gbrapf32",
                Pair => "width=1920",
                Sheet => "width=1556",
            };
            assert!(info.contains(check), "{kind:?} {info}");
            if kind == Exact {
                let duration = info
                    .split("duration=")
                    .nth(1)
                    .unwrap()
                    .split('|')
                    .next()
                    .unwrap()
                    .parse::<f64>()
                    .unwrap();
                assert!((duration - 0.5).abs() <= 0.06)
            }
            fs::remove_file(out).unwrap()
        }
        let levels = audio(&video);
        eprintln!("{levels}");
        assert!(levels.contains("LUFS") && levels.contains("Peak:"));
        fs::remove_dir(dir).unwrap()
    }
    #[test]
    fn counts_are_per_pixel() {
        let mut c = Counts::default();
        for v in [[f32::NAN, 1., 0., 1.], [1., 1., 0., 0.], [2., 3., -1., 0.5]] {
            c.pixel(v)
        }
        assert_eq!((c.bad, c.residue, c.semi, c.low, c.high), (1, 1, 1, 1, 1))
    }
    #[test]
    fn no_overwrite_even_in_race() {
        let p = std::env::temp_dir().join(format!("pv-export-test-{}.txt", std::process::id()));
        assert!(
            publish(&p, |t| {
                fs::write(t, "test")?;
                fs::write(&p, "existing")
            })
            .is_err()
        );
        assert_eq!(fs::read_to_string(&p).unwrap(), "existing");
        fs::remove_file(p).unwrap()
    }
}
