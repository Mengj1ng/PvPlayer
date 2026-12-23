//! User-initiated local exports and delivery checks. Never edit source media.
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
    pair: Option<(PathBuf, f64, Option<layers::Pass>)>,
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
pub(crate) fn publish(path: &Path, write: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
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
fn layer_input(path: &Path, pass: &layers::Pass) -> io::Result<(Command, Vec<u8>)> {
    let frame = layers::FloatFrame::read(path, Some(pass))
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
    Ok((c, frame.data))
}

// Materialize at most one set of float planes at a time. Only two small
// scaled RGB panels survive until composition. Do not seek a still by the
// sequence timestamp or fall through to a single-frame EXR export.
fn pair_panel(path: &Path, pos: f64, pass: Option<&layers::Pass>) -> io::Result<Vec<u8>> {
    let (mut decoder, raw) = if let Some(p) = pass {
        let (cmd, bytes) = layer_input(path, p)?;
        (cmd, Some(bytes))
    } else {
        (studio::decoder(path, "2", pos)?, None)
    };
    decoder.args(["-vf", "scale=960:540:force_original_aspect_ratio=decrease,pad=960:540:(ow-iw)/2:(oh-ih)/2,setsar=1",
        "-frames:v", "1", "-an", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1"]).stdout(Stdio::piped());
    let panel = if let Some(data) = raw {
        let mut child = decoder.stdin(Stdio::piped()).spawn()?;
        let result = child.stdin.take().unwrap().write_all(&data);
        let panel = child.wait_with_output()?;
        result?;
        panel
    } else {
        decoder.output()?
    };
    if !panel.status.success() || panel.stdout.len() != 960 * 540 * 3 {
        return Err(io::Error::other("无法读取对比帧"));
    }
    Ok(panel.stdout)
}
impl Request {
    fn encode(mut self, out: &Path) -> io::Result<()> {
        if self.kind == Pair {
            let (other, pos, pass) = self.pair.take().ok_or(io::ErrorKind::InvalidInput)?;
            if self.pass.is_none() && pass.is_none() {
                let mut c = studio::decoder(&self.file, "2", self.start)?;
                if pos > 0. {
                    c.args(["-ss", &pos.to_string()]);
                }
                c.args(["-protocol_whitelist","file,pipe","-i"]).arg(other).args(["-filter_complex","[0:v]scale=960:540:force_original_aspect_ratio=decrease,pad=960:540:(ow-iw)/2:(oh-ih)/2,setsar=1[a];[1:v]scale=960:540:force_original_aspect_ratio=decrease,pad=960:540:(ow-iw)/2:(oh-ih)/2,setsar=1[b];[a][b]hstack=inputs=2","-frames:v","1","-an","-update","1"]);
                return checked(c.arg("-n").arg(out));
            }
            let a = pair_panel(&self.file, self.start, self.pass.as_ref())?;
            let b = pair_panel(&other, pos, pass.as_ref())?;
            let mut child = direct()?
                .args([
                    "-f",
                    "rawvideo",
                    "-video_size",
                    "960x540",
                    "-pixel_format",
                    "rgb24",
                    "-i",
                    "pipe:0",
                    "-vf",
                    "tile=2x1:nb_frames=2",
                    "-frames:v",
                    "1",
                    "-an",
                    "-update",
                    "1",
                    "-n",
                ])
                .arg(out)
                .stdin(Stdio::piped())
                .spawn()?;
            let result = {
                let mut input = child.stdin.take().unwrap();
                input.write_all(&a).and_then(|()| input.write_all(&b))
            };
            if !child.wait()?.success() {
                return Err(io::Error::other("对比帧合成失败"));
            }
            return result;
        }
        if let Some(pass) = &self.pass {
            let (mut c, data) = layer_input(&self.file, pass)?;
            still_options(self.kind, &mut c);
            let mut child = c.arg("-n").arg(out).stdin(Stdio::piped()).spawn()?;
            let r = child.stdin.take().unwrap().write_all(&data);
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
            Sheet => {
                c.args(["-vf",&format!("fps=fps={:.9}:round=up,scale=384:216:force_original_aspect_ratio=decrease,pad=384:216:(ow-iw)/2:(oh-ih)/2,tile=4x4:padding=4:margin=4:color=0x12151a",16./self.duration.max(0.04)),"-frames:v","1","-an","-update","1"]);
            }
            kind => still_options(kind, &mut c),
        }
        checked(c.arg("-n").arg(out))
    }
}

#[cfg(test)]
mod checks;
mod measure;
mod report;
mod spec;

#[derive(Default)]
struct Audit {
    facts: spec::Facts,
    raw: String,
    notes: Vec<String>,
    review: Vec<String>,
    fail: Vec<String>,
}

struct Batch {
    paths: Vec<PathBuf>,
    reference: PathBuf,
    fps: Option<f64>,
    gaps: usize,
    pass: Option<layers::Pass>,
}

// The sequence matcher uses the final run of digits in the stem. Do not
// mistake a repeated hold frame for another source file.
fn frame_number(path: &Path) -> Option<u64> {
    let stem = path.file_stem()?.to_str()?;
    let end = stem.rfind(|c: char| c.is_ascii_digit())? + 1;
    let start = stem[..end]
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .len();
    stem[start..end].parse().ok()
}

impl Batch {
    fn run(
        &mut self,
        out: &Path,
        html: bool,
        standard: &spec::Standard,
        stop: &AtomicBool,
        notify: impl Fn(String),
    ) -> io::Result<report::Totals> {
        if self.fps.is_some() {
            self.paths.dedup()
        }
        let mut stamp = Instant::now();
        let n = self.paths.len();
        let mut tick = |i: usize, time: Option<f64>| -> io::Result<()> {
            if stop.load(Ordering::Acquire) {
                return Err(io::Error::other("交付检查已取消"));
            }
            if stamp.elapsed().as_secs() >= 2 {
                stamp = Instant::now();
                let at = time.map_or_else(String::new, |t| format!(" · {}", engine::clock(t)));
                notify(format!("交付检查  {i} / {n}{at}"));
            }
            Ok(())
        };
        tick(1, None)?;
        // Fail on an unwritable destination before decoding a long reference.
        let writer = io::BufWriter::new(fs::File::create_new(out)?);
        let mut info = Vec::new();
        if let Some(fps) = self.fps {
            info.push(format!(
                "序列 {n} 个源文件 · {fps:.3} fps · 缺帧 {} · 重复占位帧仅检查一次",
                self.gaps
            ));
        }
        let mut baseline = standard.reference.then(|| {
            info.push(format!(
                "参考素材 · {}",
                report::name(&self.reference, html)
            ));
            measure::inspect(&self.reference, self.fps, self.pass.as_ref(), &mut |time| {
                tick(1, time)
            })
        });
        tick(1, None)?;
        let mut reference = baseline
            .as_ref()
            .map(|x| x.facts.clone())
            .unwrap_or_default();
        let missing = standard.reference
            && !reference.contains_key(&spec::Metric::Width)
            && !reference.contains_key(&spec::Metric::Audio);
        if missing {
            reference.clear();
            info.push("参考素材无法读取，已跳过参考比较".into())
        }
        let mut report = report::Report::start(writer, html, &info, standard.targets())?;
        let empty = spec::Facts::new();
        let mut done = usize::from(baseline.is_some());
        for (index, path) in self.paths.iter().enumerate() {
            tick((done + 1).min(n), None)?;
            let mut audit = if path == &self.reference {
                baseline.take()
            } else {
                None
            }
            .unwrap_or_else(|| {
                done += 1;
                measure::inspect(path, self.fps, self.pass.as_ref(), &mut |time| {
                    tick(done, time)
                })
            });
            tick(done, None)?;
            if missing {
                audit.review.push("未能核验参考规格".into())
            }
            standard.check(&reference, &mut audit);
            if self.gaps > 0
                && index > 0
                && let Some((a, b)) = frame_number(&self.paths[index - 1]).zip(frame_number(path))
                && b.saturating_sub(a) > 1
            {
                audit.review.push(format!(
                    "此前缺帧 · #{} 至 #{}，共 {} 帧",
                    a + 1,
                    b - 1,
                    b - a - 1
                ))
            }
            let comparison = if path == &self.reference {
                &empty
            } else {
                &reference
            };
            report.entry(path, index + 1, &audit, comparison)?;
        }
        let totals = report.finish()?;
        tick(done, None)?;
        Ok(totals)
    }
}

fn edit_profile(win: HWND) -> io::Result<()> {
    let path = spec::profile_path().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(path.parent().unwrap())?;
    match fs::File::create_new(&path) {
        Ok(mut f) => f.write_all(spec::TEMPLATE.replace('\n', "\r\n").as_bytes())?,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e),
    }
    if unsafe {
        ShellExecuteW(
            win,
            wide("open").as_ptr(),
            wide(path.as_os_str()).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    } as usize
        <= 32
    {
        return Err(io::Error::other(path.display().to_string()));
    }
    Ok(())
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
        let pair = self.compare.as_ref().and_then(|b| {
            let side = &b.b;
            let time = if side.seq.is_some() {
                0.
            } else {
                side.st.snap(side.st.time())
            };
            let pass = side
                .seq
                .as_ref()
                .and_then(|q| q.layers.as_ref())
                .map(|l| l.list[l.selected].clone());
            Some((creator::current(side)?, time, pass))
        });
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
    pub fn edit_delivery_profile(&mut self) {
        self.session.notice = Some(match edit_profile(self.win) {
            Ok(()) => "保存后下次检查自动应用".into(),
            Err(e) => format!("无法打开交付标准 · {e}"),
        })
    }
    pub fn inspect_assets(&mut self) {
        if Arc::strong_count(&self.creator.checking) > 1 {
            self.creator.checking.store(true, Ordering::Release);
            self.session.notice = Some("正在取消交付检查…".into());
            return;
        }
        let s = &self.session;
        let Some(reference) = creator::current(s) else {
            return;
        };
        let standard = match spec::Standard::load() {
            Ok(profile) => profile,
            Err(e) => {
                self.session.notice = Some(e.to_string());
                return;
            }
        };
        let Some(path) =
            input::file_dialog(self.win, true, "HTML\0*.html\0UTF-8 TXT\0*.txt\0", "html")
        else {
            return;
        };
        let ext = path.extension().unwrap_or_default();
        let html = ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm");
        if !html && !ext.eq_ignore_ascii_case("txt") {
            self.session.notice = Some("请使用 .html 或 .txt 扩展名".into());
            return;
        }
        let seq = s.seq.as_ref();
        let mut batch = Batch {
            paths: seq.map_or_else(|| s.queue.items().to_vec(), |q| q.files.clone()),
            reference,
            fps: seq.filter(|q| q.files.len() > 1).map(|q| q.fps),
            gaps: seq.map_or(0, |q| q.gaps),
            pass: seq
                .and_then(|q| q.layers.as_ref())
                .map(|l| l.list[l.selected].clone()),
        };
        let tx = self.jobs.0.clone();
        let stop = self.creator.checking.clone();
        stop.store(false, Ordering::Release);
        self.session.notice = Some("正在后台检查素材…".into());
        self.background(move || {
            let mut totals = report::Totals::default();
            let result = publish(&path, |out| {
                totals = batch.run(out, html, &standard, &stop, |msg| {
                    let _ = tx.send(msg);
                })?;
                Ok(())
            });
            Some(match result {
                Ok(()) => format!(
                    "交付报告 · {} 不符合 · {} 待复核 · {}",
                    totals.fail,
                    totals.review,
                    path.display()
                ),
                Err(e) => e.to_string(),
            })
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use spec::metadata;
    #[test]
    #[ignore = "requires bundled FFmpeg"]
    fn selected_exr_pair_has_both_panels() {
        use exr::prelude::{MetaData, write_rgb_file};
        let dir = std::env::temp_dir().join(format!(
            "pv-pair-{}-{}",
            std::process::id(),
            std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let left = dir.join("left.exr");
        let right = dir.join("right.exr");
        let out = dir.join("pair.png");
        write_rgb_file(&left, 16, 9, |_, _| (1f32, 0f32, 0f32)).unwrap();
        write_rgb_file(&right, 64, 36, |_, _| (0f32, 1f32, 0f32)).unwrap();
        let pass = |p: &Path| {
            layers::passes(&MetaData::read_from_file(p, false).unwrap().headers).remove(0)
        };
        let request = Request {
            kind: Pair,
            file: left.clone(),
            pass: Some(pass(&left)),
            start: 0.,
            duration: 0.,
            pair: Some((right.clone(), 0., Some(pass(&right)))),
        };
        publish(&out, |p| request.encode(p)).unwrap();
        let data = studio::decoder(&out, "2", 0.)
            .unwrap()
            .args([
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "pipe:1",
            ])
            .output()
            .unwrap()
            .stdout;
        assert_eq!(data.len(), 1920 * 540 * 3);
        let a = (270 * 1920 + 480) * 3;
        let b = a + 960 * 3;
        assert!(data[a] > 245 && data[a + 1] < 10 && data[b] < 10 && data[b + 1] > 245);
        for file in [left, right, out] {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(dir).unwrap();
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
                pair: Some((video.clone(), 0.1, None)),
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
        let result = measure::inspect(&video, None, None, &mut |_| Ok(()));
        assert!(result.facts.contains_key(&spec::Metric::Loudness));
        assert!(result.facts.contains_key(&spec::Metric::Peak));
        fs::remove_dir(dir).unwrap()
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
