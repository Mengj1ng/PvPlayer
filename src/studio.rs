//! Optional local sidecars. No audio playback, network inputs or media copies in the release.
use super::*;
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Seek as _, SeekFrom, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, SyncSender},
};
#[derive(Clone, Copy, Default)]
struct Audio {
    peak: [f32; 2],
    phase: f32,
    spectrum: [f32; 16],
}
#[derive(Default, Clone, Copy)]
struct Level {
    short: f32,
    total: f32,
    peak: f32,
}
enum Msg {
    Sound(Audio, [u8; 10]),
    Level(Level),
    Cut(f64),
    Proxy(Proxy),
    Status(String),
    End,
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
pub fn ffmpeg() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_owned();
    [
        dir.join("ffmpeg.exe"),
        PathBuf::from(r"C:\Program Files\Nickvision Parabolic\Release\ffmpeg.exe"),
        PathBuf::from(r"C:\ffmpeg\bin\ffmpeg.exe"),
    ]
    .into_iter()
    .chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|p| p.is_absolute())
            .map(|p| p.join("ffmpeg.exe")),
    )
    .find(|p| p.is_file())
}
pub fn command(file: &Path) -> io::Result<Command> {
    let mut c = Command::new(ffmpeg().ok_or_else(|| io::Error::other("找不到 ffmpeg.exe"))?);
    c.creation_flags(0x08004000)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-threads",
            "2",
            "-filter_threads",
            "1",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
        ])
        .arg(file);
    Ok(c)
}
fn analyze_samples(samples: &[u8]) -> (Audio, [u8; 10]) {
    let mut a = Audio::default();
    let mut power = [0f32; 2];
    let mut sum = 0.;
    let mut wave = [0; 10];
    let mut block = [0f32; 2048];
    for (i, s) in samples.as_chunks::<8>().0.iter().enumerate() {
        let p = [0, 4].map(|n| f32::from_le_bytes(s[n..n + 4].try_into().unwrap()).clamp(-8., 8.));
        for k in 0..2 {
            a.peak[k] = a.peak[k].max(p[k].abs());
            power[k] += p[k] * p[k];
        }
        sum += p[0] * p[1];
        let b = &mut wave[(i / 480).min(9)];
        *b = (*b).max((p[0].abs().max(p[1].abs()).sqrt() * 255.) as u8);
        if i < block.len() {
            block[i] =
                (p[0] + p[1]) * 0.25 * (1. - (std::f32::consts::TAU * i as f32 / 2048.).cos());
        }
    }
    a.phase = sum / (power[0] * power[1]).sqrt().max(1e-8);
    for (i, v) in a.spectrum.iter_mut().enumerate() {
        let freq = 50. * 2.0f32.powf(i as f32 * 0.55);
        let coeff = 2. * (std::f32::consts::TAU * freq / 48000.).cos();
        let (mut prev, mut last) = (0., 0.);
        for &x in &block {
            let next = x + coeff * prev - last;
            last = prev;
            prev = next;
        }
        *v = ((prev * prev + last * last - coeff * prev * last)
            .max(0.)
            .sqrt()
            / 512.)
            .max(1e-7);
    }
    (a, wave)
}
fn audio(file: &Path, tx: &SyncSender<Msg>, track: i64) -> io::Result<()> {
    let mut p = Process(
        command(file)?
            .args([
                "-map",
                &format!("0:a:{track}"),
                "-vn",
                "-af",
                r"aresample=48000,ebur128=metadata=1:peak=true,ametadata=print:file='pipe\:2'",
                "-c:a",
                "pcm_f32le",
                "-ac",
                "2",
                "-ar",
                "48000",
                "-f",
                "f32le",
                "pipe:1",
            ])
            .stderr(Stdio::piped())
            .spawn()?,
    );
    let err = p.0.stderr.take().unwrap();
    let levels = tx.clone();
    let reader = std::thread::spawn(move || {
        let mut l = Level::default();
        for row in BufReader::new(err).lines().map_while(Result::ok) {
            let Some((key, value)) = row.split_once('=') else {
                continue;
            };
            let Ok(v) = value.parse::<f32>() else {
                continue;
            };
            match key {
                "lavfi.r128.S" => l.short = v,
                "lavfi.r128.I" => l.total = v,
                "lavfi.r128.true_peak" => {
                    l.peak = v;
                    if levels.send(Msg::Level(l)).is_err() {
                        break;
                    }
                }
                _ => {}
            }
        }
    });
    let mut frames = p.0.stdout.take().unwrap();
    let mut raw = vec![0; 4800 * 8];
    loop {
        let mut n = 0;
        while n < raw.len() {
            let got = frames.read(&mut raw[n..])?;
            if got == 0 {
                break;
            }
            n += got;
        }
        if n == 0 {
            break;
        }
        let (a, wave) = analyze_samples(&raw[..n]);
        if tx.send(Msg::Sound(a, wave)).is_err() {
            return Ok(());
        }
        if n < raw.len() {
            break;
        }
    }
    let _ = reader.join();
    if !p.0.wait()?.success() {
        return Err(io::Error::other("此音轨无法分析"));
    }
    Ok(())
}
fn cuts(file: &Path, tx: &SyncSender<Msg>, threshold: usize, stop: &AtomicBool) -> io::Result<()> {
    let filter = format!(
        "scale=192:-2:flags=area,select='gt(scene,{})',metadata=print:file=-",
        [0.18, 0.31, 0.46][threshold]
    );
    let mut p = Process(
        command(file)?
            .args(["-an", "-sn", "-vf", &filter, "-f", "null", "NUL"])
            .spawn()?,
    );
    let output = p.0.stdout.take().unwrap();
    let t = tx.clone();
    let reader = std::thread::spawn(move || {
        for row in BufReader::new(output).lines().map_while(Result::ok) {
            if let Some((_, s)) = row.split_once("pts_time:")
                && let Ok(at) = s.trim().parse::<f64>()
                && t.send(Msg::Cut(at)).is_err()
            {
                break;
            }
        }
    });
    while p.0.try_wait()?.is_none() {
        if stop.load(Ordering::Relaxed) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = reader.join();
    if !p.0.wait()?.success() {
        return Err(io::Error::other("镜头检测失败"));
    }
    Ok(())
}
fn directory(c: prefs::Prefs) -> io::Result<PathBuf> {
    let root = if c[prefs::storage] == 1 {
        std::env::current_exe()?.with_file_name("Cache")
    } else {
        PathBuf::from(
            std::env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("无本机缓存路径"))?,
        )
        .join("PvPlayer")
    };
    Ok(root.join("Proxy-v1"))
}
fn trim(dir: &Path, quota: u64, keep: &Path) -> io::Result<()> {
    let mut entries = Vec::new();
    let mut size = 0;
    for e in fs::read_dir(dir)?.flatten() {
        let p = e.path();
        if p == keep
            || !e.file_type()?.is_file()
            || p.extension().is_none_or(|x| x != "pvjpg")
            || !p.file_stem().is_some_and(|s| {
                let s = s.to_string_lossy();
                s.len() == 16 && s.bytes().all(|v| v.is_ascii_hexdigit())
            })
        {
            continue;
        }
        let meta = e.metadata()?;
        size += meta.len();
        entries.push((meta.modified()?, meta.len(), p));
    }
    entries.sort();
    for (_, n, p) in entries {
        if size <= quota {
            break;
        }
        if fs::remove_file(p).is_ok() {
            size -= n;
        }
    }
    Ok(())
}
pub fn clean(c: prefs::Prefs) {
    if let Ok(dir) = directory(c) {
        let _ = trim(&dir, 0, Path::new(""));
    }
}
fn proxy(file: &Path, tx: &SyncSender<Msg>, c: prefs::Prefs, stop: &AtomicBool) -> io::Result<()> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let meta = file.metadata()?;
    let mut hash = DefaultHasher::new();
    let height = if c[prefs::proxy] == 1 { 360 } else { 540 };
    (file, meta.len(), meta.modified()?, height).hash(&mut hash);
    let dir = directory(c)?;
    fs::create_dir_all(&dir)?;
    let dest = dir.join(format!("{:016x}.pvjpg", hash.finish()));
    let limit = [1, 4, 12, 32][c[prefs::quota]] * 1024u64.pow(3);
    if dest.is_file() && dest.metadata()?.len() <= limit {
        let _ = tx.send(Msg::Proxy(
            Proxy::open(&dest).ok_or_else(|| io::Error::other("代理索引损坏"))?,
        ));
        return Ok(());
    }
    let tmp = dest.with_extension(format!(
        "{}-{:?}.part",
        std::process::id(),
        std::thread::current().id()
    ));
    let mut out = File::create_new(&tmp)?;
    let result = (|| -> io::Result<()> {
        let filter = format!(
            "scale=960:{height}:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=fast_bilinear"
        );
        let mut p = Process(
            command(file)?
                .args([
                    "-an",
                    "-sn",
                    "-vf",
                    &filter,
                    "-fps_mode",
                    "passthrough",
                    "-c:v",
                    "mjpeg",
                    "-q:v",
                    "5",
                    "-threads",
                    "2",
                    "-f",
                    "image2pipe",
                    "pipe:1",
                ])
                .spawn()?,
        );
        let mut input = BufReader::with_capacity(65536, p.0.stdout.take().unwrap());
        let mut frame = Vec::new();
        let mut size = 0;
        while input.read_until(0xd9, &mut frame)? > 0 {
            if stop.load(Ordering::Relaxed) {
                return Err(io::Error::other("已取消代理"));
            }
            if frame.len() > 4_000_000 {
                return Err(io::Error::other("代理帧异常"));
            }
            if !frame.ends_with(&[0xff, 0xd9]) {
                continue;
            }
            size += frame.len() as u64 + 4;
            if size > limit {
                return Err(io::Error::other("超过代理容量，请调高限额"));
            }
            out.write_all(&(frame.len() as u32).to_le_bytes())?;
            out.write_all(&frame)?;
            frame.clear();
        }
        if !p.0.wait()?.success() || !frame.is_empty() || size == 0 {
            return Err(io::Error::other("代理生成失败"));
        }
        out.flush()?;
        drop(out);
        trim(&dir, limit - size, &dest)?;
        fs::rename(&tmp, &dest)?;
        let _ = tx.send(Msg::Proxy(
            Proxy::open(&dest).ok_or_else(|| io::Error::other("代理索引损坏"))?,
        ));
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
struct Proxy {
    f: File,
    index: Vec<(u64, usize)>,
    last: Option<usize>,
    bytes: Vec<u8>,
}
impl Proxy {
    fn open(path: &Path) -> Option<Self> {
        let mut f = File::open(path).ok()?;
        let len = f.metadata().ok()?.len();
        let mut at = 0;
        let mut index = Vec::new();
        let mut read = BufReader::new(&mut f);
        while at < len {
            let mut b = [0; 4];
            read.read_exact(&mut b).ok()?;
            let n = u32::from_le_bytes(b) as usize;
            if !(4..=4_000_000).contains(&n) || index.len() > 3_000_000 {
                return None;
            }
            index.push((at + 4, n));
            at += 4 + n as u64;
            read.seek_relative(n as i64).ok()?;
        }
        (at == len && !index.is_empty()).then(|| Self {
            f,
            index,
            last: None,
            bytes: Vec::new(),
        })
    }
    fn get(&mut self, frame: usize) -> Option<&[u8]> {
        let &(pos, n) = self.index.get(frame)?;
        if self.last != Some(frame) {
            self.f.seek(SeekFrom::Start(pos)).ok()?;
            self.bytes.resize(n, 0);
            self.f.read_exact(&mut self.bytes).ok()?;
            self.last = Some(frame);
        }
        Some(&self.bytes)
    }
}

#[derive(Default)]
pub struct Studio {
    key: Option<(u64, usize, [usize; 7])>,
    stop: Arc<AtomicBool>,
    rx: Option<mpsc::Receiver<Msg>>,
    sound: Vec<Audio>,
    wave: Vec<u8>,
    levels: Vec<Level>,
    cuts: Vec<f64>,
    frames: Option<Proxy>,
}
impl Drop for Studio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
impl Studio {
    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }
    pub fn ready(&self) -> bool {
        self.frames.is_some()
    }
    pub fn jpeg(&mut self, t: f64, fps: f64) -> Option<&[u8]> {
        let p = self.frames.as_mut()?;
        p.get(((t * fps).round() as usize).min(p.index.len() - 1))
    }
    pub fn height(c: prefs::Prefs) -> i32 {
        (c.flag(prefs::waveform) || c.flag(prefs::scenes)) as i32 * 30
            + c.flag(prefs::audio_meter) as i32 * 64
    }
    pub fn paint(&self, v: &mut View, c: &Canvas, s: &Session, bottom: i32) {
        let cfg = s.audio_cfg;
        let x = 18;
        let w = v.w - 36;
        let y = bottom - v.deck;
        let t = if v.drag == Seek { v.seek } else { s.st.time() };
        c.rect(R(0, y, v.w, v.deck), c.p.bar);
        if cfg.flag(prefs::audio_meter) {
            let at = (t * 10.) as usize;
            if let Some(a) = self.sound.get(at) {
                let level = self.levels.get(at);
                let meter = level
                    .map(|l| {
                        format!(
                            "S {:5.1}   I {:5.1} LUFS    {:+.1} dBTP",
                            l.short,
                            l.total,
                            20. * l.peak.max(1e-6).log10()
                        )
                    })
                    .unwrap_or_else(|| "测量中".into());
                c.mono(R(x, y + 6, 340, 24), &meter, 12, c.p.ink, false);
                c.mono(
                    R(x, y + 30, 300, 22),
                    &format!("SOURCE   •   L/R  {:+.2}", a.phase),
                    11,
                    c.p.dim,
                    false,
                );
                let width = (w - 324).max(60) / 2;
                for (i, peak) in a.peak.iter().enumerate() {
                    let b = y + 12 + 22 * i as i32;
                    let db = 20. * peak.max(1e-6).log10();
                    c.mono(R(x + 292, b, 15, 16), ["L", "R"][i], 11, c.p.dim, false);
                    c.pill(R(x + 311, b + 5, width, 6), c.p.track);
                    c.pill(
                        R(
                            x + 311,
                            b + 5,
                            (width as f32 * (1. + db / 60.).clamp(0., 1.)) as i32,
                            6,
                        ),
                        if db > -1. { 0xe57d53 } else { c.p.mint },
                    );
                }
                let mut points = Vec::new();
                for i in 0..=90 {
                    let j = (i / 6).min(14);
                    let f = crate::argus::theme::ease_move((i - j * 6) as f32 / 6.);
                    let db =
                        20. * ((1. - f) * a.spectrum[j].log10() + f * a.spectrum[j + 1].log10());
                    points.push((
                        x + w - width + width * i as i32 / 90,
                        y + 52 - (44. * (1. + db / 80.).clamp(0., 1.)) as i32,
                    ));
                }
                c.stroke(&points, 1.6, c.p.mint);
            } else {
                c.text(
                    R(x, y, w, 58),
                    if self.busy() {
                        "正在分析源音轨…"
                    } else {
                        "暂无音频测量数据"
                    },
                    12,
                    c.p.dim,
                    true,
                );
            }
        }
        if (cfg.flag(prefs::waveform) || cfg.flag(prefs::scenes)) && s.st.dur > 0. && w > 0 {
            let cy = bottom - 14;
            let bars = (100. * s.st.dur) as usize;
            let pos = |t: f64| (w as f64 * t / s.st.dur).round() as i32;
            c.rect(R(x, cy, w, 1), c.p.track);
            if cfg.flag(prefs::waveform) {
                for i in 0..w as usize {
                    let lo = i * bars / w as usize;
                    let hi = ((i + 1) * bars / w as usize)
                        .max(lo + 1)
                        .min(self.wave.len());
                    if let Some(amp) = self.wave.get(lo..hi).and_then(|p| p.iter().max()) {
                        let h = (*amp as i32 * 12 / 255).max(1);
                        c.rect(
                            R(x + i as i32, cy - h, 1, h * 2),
                            if (i as i32) < pos(t) {
                                c.p.mint
                            } else {
                                c.p.dim
                            },
                        );
                    }
                }
            }
            v.hits.push((R(x, cy - 14, w, 28), Seek));
            if let Some(tc) = s.st.timeline() {
                for &at in &self.cuts {
                    let tx = x + pos(at);
                    c.rect(R(tx, cy - 12, 2, 24), 0xe5954e);
                    v.hits
                        .push((R(tx - 3, cy - 14, 8, 28), NoteAt(tc.frame(at))));
                }
            }
            c.rect(R(x + pos(t), cy - 13, 2, 26), c.p.ink);
        }
    }
}
impl Session {
    pub fn studio_tick(&mut self, c: prefs::Prefs, b: bool) -> bool {
        let track = self
            .st
            .tracks
            .iter()
            .filter(|t| t.get("type").and_then(Value::string) == Some("audio"))
            .position(|t| t.get("selected").is_some_and(Value::flag))
            .unwrap_or(usize::MAX);
        let active = self.ready && self.st.dur > 0. && self.st.dur <= 86400.;
        let video = active && self.st.fps > 0.;
        let sound = !b
            && active
            && track != usize::MAX
            && (c.flag(prefs::waveform) || c.flag(prefs::audio_meter));
        let detect = !b && video && c.flag(prefs::scenes);
        let generate = video && c.flag(prefs::proxy);
        let key = (
            self.generation,
            if sound { track } else { 0 },
            [
                sound as usize,
                detect as usize,
                generate as usize,
                c[prefs::proxy],
                c[prefs::sensitivity],
                c[prefs::quota],
                c[prefs::storage],
            ],
        );
        if self.studio.key != Some(key) {
            self.studio = Studio::default();
            self.studio.key = Some(key);
            if (sound || detect || generate)
                && let Some(file) = self
                    .queue
                    .current()
                    .map(Path::to_path_buf)
                    .filter(|p| p.is_file())
            {
                let (tx, rx) = mpsc::sync_channel(512);
                self.studio.rx = Some(rx);
                let stop = self.studio.stop.clone();
                std::thread::spawn(move || {
                    let error = |e: io::Error| {
                        let _ = tx.send(Msg::Status(e.to_string()));
                    };
                    if sound && let Err(e) = audio(&file, &tx, track as i64) {
                        error(e);
                    }
                    if detect
                        && !stop.load(Ordering::Relaxed)
                        && let Err(e) = cuts(&file, &tx, c[prefs::sensitivity], &stop)
                    {
                        error(e);
                    }
                    if generate
                        && !stop.load(Ordering::Relaxed)
                        && let Err(e) = proxy(&file, &tx, c, &stop)
                    {
                        error(e);
                    }
                    let _ = tx.send(Msg::End);
                });
            }
            return true;
        }
        let mut changed = false;
        let d = &mut self.studio;
        for _ in 0..512 {
            let Some(rx) = &d.rx else { break };
            let msg = match rx.try_recv() {
                Ok(msg) => msg,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => Msg::End,
            };
            changed = true;
            match msg {
                Msg::Sound(a, w) => {
                    d.sound.push(a);
                    d.wave.extend(w);
                }
                Msg::Level(l) => d.levels.push(l),
                Msg::Cut(t) => d.cuts.push(t),
                Msg::Proxy(p) => {
                    d.frames = Some(p);
                    self.notice = Some("逐帧代理已就绪".into());
                }
                Msg::Status(msg) => self.notice = Some(msg),
                Msg::End => {
                    d.rx = None;
                    break;
                }
            }
        }
        changed
    }
}

fn still(file: PathBuf, out: PathBuf, t: f64, label: String) -> io::Result<()> {
    if !out
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("png"))
        || file == out
    {
        return Err(io::Error::other("请选择另一个 PNG 文件名"));
    }
    let dir = std::env::temp_dir().join(format!(
        "pv-still-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    fs::create_dir(&dir)?;
    let caption = dir.join("frame.txt");
    let result = (|| {
        fs::write(&caption, label)?;
        let cmd = command(&file)?;
        let filter = r"drawtext=fontfile='C\:/Windows/Fonts/msyh.ttc':textfile=frame.txt:expansion=none:fontsize=h/32:fontcolor=white:box=1:boxcolor=black@0.7:boxborderw=10:x=w/30:y=h-th-h/24";
        let args: Vec<_> = cmd.get_args().map(|a| a.to_os_string()).collect();
        let mut fast = Command::new(cmd.get_program());
        fast.current_dir(&dir)
            .args(["-ss", &t.to_string()])
            .args(args)
            .creation_flags(0x08004000)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::null());
        if !fast
            .args(["-frames:v", "1", "-vf", filter, "-y", "-f", "image2"])
            .arg(&out)
            .status()?
            .success()
            || !out.is_file()
        {
            return Err(io::Error::other(
                "导出失败，请检查 FFmpeg drawtext 和写入权限",
            ));
        }
        Ok(())
    })();
    let _ = fs::remove_file(caption);
    let _ = fs::remove_dir(dir);
    result
}
impl App {
    pub fn background(&self, job: impl FnOnce() -> Option<String> + Send + 'static) {
        let tx = self.jobs.0.clone();
        std::thread::spawn(move || {
            if let Some(msg) = job() {
                let _ = tx.send(msg);
            }
        });
    }
    pub fn export_frame(&self) {
        let s = &self.session;
        let Some(file) = s.queue.current().filter(|_| s.ready && s.st.w > 0) else {
            return;
        };
        let file = file.to_owned();
        let t = s.st.snap(s.st.time());
        let note =
            s.st.timeline()
                .and_then(|tc| s.notes.items.iter().find(|n| n.frame == tc.frame(t)))
                .map_or("", |n| n.text.as_str());
        let label = format!("{}    {}", s.st.tc_label(t), note);
        if let Some(out) = input::file_dialog(self.win, true, "PNG\0*.png\0", "png") {
            self.background(move || {
                Some(match still(file, out, t, label) {
                    Ok(()) => "已导出时码批注 PNG".into(),
                    Err(e) => e.to_string(),
                })
            });
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn meter_handles_silence_and_antiphase() {
        let (silent, w) = analyze_samples(&[0; 1600]);
        assert_eq!(w, [0; 10]);
        assert_eq!(silent.phase, 0.);
        let raw = [0.5f32, -0.5]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>()
            .repeat(4800);
        let (sound, w) = analyze_samples(&raw);
        assert_eq!(sound.phase, -1.);
        assert!(w[9] > 150);
    }
    #[test]
    #[ignore = "local FFmpeg and fixture"]
    fn local_analysis() {
        if ffmpeg().is_none() {
            return;
        }
        let src = std::env::current_dir()
            .unwrap()
            .join("samples/h264-aac.mp4");
        let (tx, rx) = mpsc::sync_channel(10000);
        audio(&src, &tx, 0).unwrap();
        let (mut n, mut peaks) = (0i32, 0i32);
        for msg in rx.try_iter() {
            match msg {
                Msg::Level(l) => {
                    n += 1;
                    assert!(l.total.is_finite());
                }
                Msg::Sound(_, _) => peaks += 1,
                _ => {}
            }
        }
        assert!(n > 0 && n.abs_diff(peaks) <= 1);
        let stop = AtomicBool::new(false);
        cuts(&src, &tx, 1, &stop).unwrap();
        let mut cfg = prefs::Prefs::default();
        cfg[prefs::proxy] = 1;
        cfg[prefs::storage] = 1;
        proxy(&src, &tx, cfg, &stop).unwrap();
        let mut p = rx
            .try_iter()
            .find_map(|m| if let Msg::Proxy(p) = m { Some(p) } else { None })
            .unwrap();
        assert!(p.index.len() > 5);
        assert!(p.get(4).unwrap().starts_with(&[0xff, 0xd8]));
        let out = std::env::temp_dir().join(format!("pv-still-{}.png", std::process::id()));
        still(src, out.clone(), 0.2, "00:00:00:05   测试 100%".into()).unwrap();
        assert!(out.metadata().unwrap().len() > 100);
        fs::remove_file(out).unwrap();
        eprintln!("ANALYSIS levels={n} frames={}", p.index.len());
    }
}
