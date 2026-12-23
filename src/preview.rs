//! Lazy thumbnail decoder. A single overwriteable slot avoids mouse-move backlogs.
//! Only local paths are accepted. UI never waits for a frame or opens a second audio stream.
use pvplayer::{
    engine,
    mpv::{Event, Mpv, Value, sys},
};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};
type Key = (u64, u64, bool);
struct Request {
    key: Key,
    path: PathBuf,
    t: f64,
}
pub struct Image {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u8>,
}
// Nearby first frames. Keep a single worker and at most six 448x252 surfaces.
#[derive(Default)]
pub struct Neighbors {
    key: Option<(u64, usize, usize)>,
    frames: Vec<(PathBuf, Image)>,
    job: Option<std::thread::JoinHandle<Vec<(PathBuf, Image)>>>,
    cancel: Arc<std::sync::atomic::AtomicBool>,
}
impl Neighbors {
    pub fn clear(&mut self) {
        self.cancel
            .store(true, std::sync::atomic::Ordering::Release);
        self.key = None;
        self.frames.clear();
        if self.job.as_ref().is_some_and(|j| j.is_finished()) {
            self.job = None;
        }
    }
    pub fn get(&self, path: &Path) -> Option<&Image> {
        self.frames.iter().find(|(p, _)| p == path).map(|(_, i)| i)
    }
    pub fn schedule(&mut self, q: &pvplayer::app::play_queue::PlayQueue, epoch: u64, fast: bool) {
        let key = Some((epoch, q.len(), q.cursor()));
        if let Some(j) = &self.job {
            if !j.is_finished() {
                if self.key != key {
                    self.cancel
                        .store(true, std::sync::atomic::Ordering::Release);
                }
                return;
            }
            if let Ok(mut items) = self.job.take().unwrap().join()
                && self.key == key
            {
                self.frames.append(&mut items);
            }
        }
        if self.key == key {
            return;
        }
        self.key = key;
        let mut todo = Vec::new();
        for step in 1..=if fast { 3 } else { 2 } {
            for dir in [step, -step] {
                let Some(path) = q
                    .cursor()
                    .checked_add_signed(dir)
                    .and_then(|i| q.items().get(i))
                else {
                    continue;
                };
                if path.to_string_lossy().starts_with("\\") {
                    continue;
                }
                let ext = path
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                if matches!(
                    ext.as_str(),
                    "png" | "jpg" | "jpeg" | "bmp" | "webp" | "heic" | "heif" | "avif"
                ) || step == 1 && matches!(ext.as_str(), "mp4" | "mov" | "mkv" | "m4v" | "webm")
                {
                    todo.push(path.clone());
                }
            }
        }
        self.frames.retain(|(p, _)| todo.contains(p));
        todo.retain(|p| self.get(p).is_none());
        if todo.is_empty() {
            return;
        }
        self.cancel = Arc::default();
        let stop = self.cancel.clone();
        self.job = Some(std::thread::spawn(move || {
            let mut frames = vec![];
            for p in todo {
                if stop.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                if let Some(mut m) = make(&p)
                    && let Some(frame) = read_image(&mut m)
                {
                    frames.push((p, frame));
                }
            }
            frames
        }));
    }
}
impl Drop for Neighbors {
    fn drop(&mut self) {
        self.clear()
    }
}
struct ResultFrame {
    at: f64,
    key: Key,
    image: Option<Image>,
}
struct Worker {
    latest: Arc<Mutex<Option<Request>>>,
    signal: SyncSender<()>,
    rx: Receiver<ResultFrame>,
}
impl Worker {
    fn spawn() -> Self {
        let latest = Arc::new(Mutex::new(None::<Request>));
        let slot = latest.clone();
        let (signal, work) = mpsc::sync_channel(1);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut decoder = None;
            loop {
                match work.recv_timeout(Duration::from_secs(10)) {
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        decoder = None;
                        continue;
                    }
                    Ok(_) => {}
                }
                let Some(req) = slot.lock().unwrap().take() else {
                    continue;
                };
                if decoder.as_ref().is_none_or(|(id, _)| *id != req.key.0) {
                    decoder = make(&req.path).map(|m| (req.key.0, m));
                }
                let image = decoder
                    .as_mut()
                    .and_then(|(_, m)| get_frame(m, req.t, req.key.2));
                if image.is_none() {
                    decoder = None;
                }
                if tx
                    .send(ResultFrame {
                        key: req.key,
                        at: req.t,
                        image,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Self { latest, signal, rx }
    }
}
#[derive(Default)]
pub struct Preview {
    worker: Option<Worker>,
    cache: VecDeque<ResultFrame>,
    requested: Option<Key>,
    generation: u64,
    entered: Option<Instant>,
    pub active: bool,
    pub limited: bool,
    pub at: f64,
    settled: Option<Instant>,
    pub revision: u64,
}
impl Preview {
    pub fn set_limited(&mut self, limited: bool) {
        if self.limited != limited {
            self.limited = limited;
            self.requested = None;
            self.revision += 1;
            if limited && let Some(w) = &self.worker {
                *w.latest.lock().unwrap() = None;
            }
        }
    }
    pub fn leave(&mut self) {
        self.active = false;
        self.entered = None;
        self.settled = None;
        if let Some(w) = &self.worker {
            *w.latest.lock().unwrap() = None;
        }
        self.requested = None;
    }
    pub fn reset(&mut self, id: u64) {
        if id != self.generation {
            self.leave();
            self.worker = None;
            self.cache.clear();
            self.generation = id;
        }
    }
    pub fn request(&mut self, path: &Path, seconds: f64, duration: f64) {
        self.preview_at(path, seconds, duration, false);
    }
    pub fn preview_at(&mut self, path: &Path, seconds: f64, duration: f64, drag: bool) {
        let precise = (self.generation, seconds.to_bits(), true);
        let period = (duration / 1800.).clamp(0.125, 2.);
        let coarse = (self.generation, (seconds / period).floor() as u64, false);
        // Debounce decoder work only. Existing frames can be shown on entry,
        // including during playback when the decoder budget is exhausted.
        let cold = !drag
            && self.entered.get_or_insert_with(Instant::now).elapsed() < Duration::from_millis(65);
        let cached = |key| self.cache.iter().any(|x| x.key == key && x.image.is_some());
        let ready = cached(precise);
        if cold && !ready && !cached(coarse) {
            return;
        }
        if !self.active || self.at != seconds {
            self.settled = Some(Instant::now());
        }
        self.active = true;
        self.at = seconds;
        let exact = ready
            || !self.limited
                && (drag
                    || self
                        .settled
                        .is_some_and(|x| x.elapsed() >= Duration::from_millis(110)));
        let key = if exact { precise } else { coarse };
        if let Some(w) = &self.worker {
            for frame in w.rx.try_iter() {
                if frame.key.0 == self.generation {
                    self.cache.retain(|x| x.key != frame.key);
                    self.cache.push_front(frame);
                    self.cache.truncate(64);
                    self.revision += 1;
                }
            }
        }
        if self.requested == Some(key) {
            return;
        }
        self.requested = Some(key);
        self.revision += 1;
        if let Some(index) = self.cache.iter().position(|x| x.key == key) {
            let hit = self.cache.remove(index).unwrap();
            self.cache.push_front(hit);
            if let Some(w) = &self.worker {
                *w.latest.lock().unwrap() = None;
            }
        } else if !self.limited {
            let w = self.worker.get_or_insert_with(Worker::spawn);
            *w.latest.lock().unwrap() = Some(Request {
                key,
                path: path.into(),
                t: seconds.min((duration - 0.001).max(0.)),
            });
            let _ = w.signal.try_send(());
        }
    }
    pub fn precise(&self) -> bool {
        self.requested
            .is_some_and(|k| k.2 && self.cache.iter().any(|f| f.key == k && f.image.is_some()))
    }
    pub fn image(&self) -> Option<&Image> {
        self.cache
            .iter()
            .find(|f| Some(f.key) == self.requested)
            .or_else(|| {
                self.cache.iter().find(|f| {
                    f.key.0 == self.generation
                        && !f.key.2
                        && (f.at - self.at).abs() < 2.
                        && f.image.is_some()
                        && self.active
                })
            })?
            .image
            .as_ref()
    }
    pub fn failed(&self) -> bool {
        self.cache
            .iter()
            .any(|f| Some(f.key) == self.requested && f.image.is_none())
    }
}
pub(crate) fn wait(m: &mut Mpv, shot: bool) -> Option<Value> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        match m.next_event() {
            Some(Event::PlaybackRestart) if !shot => return Some(Value::None),
            Some(
                Event::CommandReply { error: Some(_), .. }
                | Event::EndFile { .. }
                | Event::Shutdown,
            ) => return None,
            Some(Event::CommandReply { id: 91, result, .. }) if shot => return Some(result),
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(3)),
        }
    }
    None
}
fn make(path: &Path) -> Option<Mpv> {
    make_scaled(path, false)
}
fn make_scaled(path: &Path, strip: bool) -> Option<Mpv> {
    if !path.is_file() {
        return None;
    }
    let mut m = Mpv::new(
        sys::api().ok()?,
        &[
            ("config", "no"),
            ("load-scripts", "no"),
            ("ytdl", "no"),
            ("vo", "null"),
            ("audio", "no"),
            ("sub", "no"),
            ("sub-auto", "no"),
            ("pause", "yes"),
            ("keep-open", "yes"),
            ("vd-lavc-threads", if strip { "2" } else { "4" }),
            ("vd-lavc-skiploopfilter", if strip { "none" } else { "all" }),
            ("hwdec", "no"),
            ("demuxer-max-bytes", "12MiB"),
            ("demuxer-readahead-secs", "0.15"),
            ("demuxer-max-back-bytes", "2MiB"),
            (
                "vf",
                if strip {
                    "lavfi=[scale=96:54:force_original_aspect_ratio=decrease:flags=area]"
                } else {
                    "lavfi=[scale=448:252:force_original_aspect_ratio=decrease:flags=fast_bilinear]"
                },
            ),
        ],
    )
    .ok()?;
    if !crate::sequence::preview(&m, path) {
        engine::load(&m, path, 81);
    }
    wait(&mut m, false)?;
    Some(m)
}
fn get_frame(m: &mut Mpv, t: f64, exact: bool) -> Option<Image> {
    m.command(
        90,
        &[
            "seek",
            &t.to_string(),
            if exact {
                "absolute+exact"
            } else {
                "absolute+keyframes"
            },
        ],
    );
    wait(m, false)?;
    read_image(m)
}
fn read_image(m: &mut Mpv) -> Option<Image> {
    m.command(91, &["screenshot-raw", "video", "bgra"]);
    let result = wait(m, true)?;
    let n = |key| usize::try_from(result.get(key)?.int()?).ok();
    let (width, height, stride) = (n("w")?, n("h")?, n("stride")?);
    let Value::Bytes(bytes) = result.get("data")? else {
        return None;
    };
    if !(1..=448).contains(&width)
        || !(1..=252).contains(&height)
        || stride < width * 4
        || stride.checked_mul(height)? > bytes.len()
    {
        return None;
    }
    let mut pixels = Vec::with_capacity(width * height * 4);
    for (y, row) in bytes.chunks_exact(stride).take(height).enumerate() {
        for (x, p) in row[..width * 4].as_chunks::<4>().0.iter().enumerate() {
            let a = p[3] as u32;
            let bg = if (x / 8 + y / 8) % 2 == 0 { 95 } else { 140 };
            for ch in &p[..3] {
                pixels.push(((*ch as u32 * a + bg * (255 - a)) / 255) as u8)
            }
            pixels.push(0)
        }
    }
    Some(Image {
        width: width as i32,
        height: height as i32,
        pixels,
    })
}

// Keep the native demuxer/decoder and its lifetime outside the playback process.
// Binary, one request in flight. No shell, command strings, or media in logs.
pub fn strip_child(path: &Path) -> std::io::Result<()> {
    use std::io::{Read, Write};
    let mut decoder = make_scaled(path, true).ok_or(std::io::ErrorKind::InvalidData)?;
    let mut input = std::io::stdin().lock();
    let mut out = std::io::stdout().lock();
    let mut bytes = [0; 8];
    while input.read_exact(&mut bytes).is_ok() {
        let time = f64::from_le_bytes(bytes);
        if !time.is_finite() || time < 0. {
            break;
        }
        let color = get_frame(&mut decoder, time, true)
            .map(stripe)
            .unwrap_or(u32::MAX);
        out.write_all(&color.to_le_bytes())?;
        out.flush()?;
    }
    Ok(())
}
struct StripWorker(std::process::Child, Receiver<u32>);
impl Drop for StripWorker {
    fn drop(&mut self) {
        self.0.stdin.take();
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl StripWorker {
    fn open(exe: &Path, path: &Path) -> std::io::Result<Self> {
        use std::{
            io::Read,
            os::windows::process::CommandExt,
            process::{Command, Stdio},
        };
        let mut p = Command::new(exe)
            .arg("--pv-strip-child")
            .arg(path)
            .creation_flags(0x08004000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut output = p.stdout.take().unwrap();
        let (tx, rx) = mpsc::sync_channel(1);
        let worker = Self(p, rx);
        std::thread::Builder::new()
            .name("strip-read".into())
            .spawn(move || {
                let mut data = [0; 4];
                while output.read_exact(&mut data).is_ok() {
                    if tx.send(u32::from_le_bytes(data)).is_err() {
                        break;
                    }
                }
            })?;
        Ok(worker)
    }
    fn sample(&mut self, t: f64, gate: &std::sync::atomic::AtomicU8) -> Option<u32> {
        use std::io::Write;
        self.0.stdin.as_mut()?.write_all(&t.to_le_bytes()).ok()?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5)
            && gate.load(std::sync::atomic::Ordering::Acquire) != 255
        {
            match self.1.recv_timeout(Duration::from_millis(50)) {
                Ok(c) => return (c <= 0xffffff).then_some(c),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => {}
            }
        }
        None
    }
}
#[derive(PartialEq)]
struct Stamp(PathBuf, u64, std::time::SystemTime, usize, u64, u64);
type StripCache = VecDeque<(Stamp, Vec<u32>)>;
static STRIPS: Mutex<StripCache> = Mutex::new(VecDeque::new());
pub fn clear_strips() {
    if let Ok(mut cache) = STRIPS.lock() {
        cache.clear()
    }
}
fn stamp(file: &Path, n: usize, dur: f64, fps: f64) -> Option<Stamp> {
    if file.extension()?.eq_ignore_ascii_case("pvframes") {
        return None;
    }
    let m = file.metadata().ok()?;
    Some(Stamp(
        file.to_owned(),
        m.len(),
        m.modified().ok()?,
        n,
        dur.to_bits(),
        fps.to_bits(),
    ))
}
// Build a sparse whole-clip overview first, then refine at frame-centre
// timestamps. A bounded channel decouples decoder throughput from WM_TIMER.
#[derive(Default)]
pub struct Strip {
    pub colors: Vec<Option<u32>>,
    pub raster: Vec<u8>,
    pub failed: bool,
    generation: u64,
    receiver: Option<Receiver<(usize, Option<u32>)>>,
    throttle: Arc<std::sync::atomic::AtomicU8>,
    pub done: usize,
    resolution: usize,
}
fn order(n: usize) -> Vec<usize> {
    let mut seen = vec![false; n];
    let mut samples = Vec::with_capacity(n);
    let mut level = 24.min(n);
    while level > 0 {
        for i in 0..level {
            let j = (2 * i + 1) * n / (2 * level);
            if !seen[j] {
                seen[j] = true;
                samples.push(j);
            }
        }
        if level == n {
            break;
        }
        level = (level * 2).min(n);
    }
    samples
}
fn stripe(image: Image) -> u32 {
    let mut sum = [0u64; 3];
    for p in image.pixels.as_chunks::<4>().0 {
        for k in 0..3 {
            sum[k] += p[2 - k] as u64;
        }
    }
    let n = (image.pixels.len() / 4).max(1) as u64;
    sum.into_iter()
        .fold(0, |col, c| (col << 8) | ((c + n / 2) / n) as u32)
}
impl Drop for Strip {
    fn drop(&mut self) {
        self.throttle
            .store(255, std::sync::atomic::Ordering::Release);
    }
}
impl Strip {
    pub fn busy(&self) -> bool {
        self.receiver.is_some()
    }
    pub fn tick(
        &mut self,
        id: u64,
        path: Option<&Path>,
        dur: f64,
        fps: f64,
        resolution: usize,
        pace: u8,
    ) -> bool {
        use std::sync::atomic::Ordering;
        if id != self.generation || self.resolution != resolution {
            *self = Self::default();
            self.generation = id;
            self.resolution = resolution;
        }
        self.throttle.store(pace, Ordering::Release);
        if self.colors.is_empty()
            && dur > 0.
            && pace < 254
            && let Some(path) = path
        {
            let n = resolution.min(if fps > 0. {
                (dur * fps).round().max(1.) as usize
            } else {
                resolution
            });
            self.colors.resize(n, None);
            let (tx, rx) = mpsc::sync_channel(24);
            self.receiver = Some(rx);
            let gate = self.throttle.clone();
            let file = path.to_owned();
            let _ = std::thread::Builder::new()
                .name("strip-controller".into())
                .spawn(move || {
                    let key = stamp(&file, n, dur, fps);
                    if let Some(ref k) = key
                        && let Some(colors) = STRIPS
                            .lock()
                            .ok()
                            .and_then(|cache| cache.iter().find(|e| e.0 == *k).map(|e| e.1.clone()))
                    {
                        for (i, c) in colors.into_iter().enumerate() {
                            if tx.send((i, Some(c))).is_err() {
                                break;
                            }
                        }
                        return;
                    }
                    let mut decoder = None;
                    let mut worker: Option<StripWorker> = None;
                    let mut complete = vec![0; n];
                    let mut errors = 0;
                    for j in order(n) {
                        loop {
                            let pause = gate.load(Ordering::Acquire);
                            if pause == 255 {
                                return;
                            }
                            if pause != 254 {
                                if pause > 0 {
                                    std::thread::sleep(Duration::from_millis(pause as u64));
                                }
                                break;
                            }
                            std::thread::sleep(Duration::from_millis(32));
                        }
                        let t = (j as f64 + 0.5) * dur / n as f64;
                        let at = if fps >= 1. {
                            (t * fps).floor().min((dur * fps).round() - 1.).max(0.) / fps
                        } else {
                            t
                        };
                        let color = loop {
                            let sample = if cfg!(test) {
                                if decoder.is_none() {
                                    decoder = make_scaled(&file, true)
                                }
                                decoder
                                    .as_mut()
                                    .and_then(|m| get_frame(m, at, true))
                                    .map(stripe)
                            } else {
                                if worker.is_none() {
                                    worker = std::env::current_exe()
                                        .ok()
                                        .and_then(|exe| StripWorker::open(&exe, &file).ok())
                                }
                                worker.as_mut().and_then(|p| p.sample(at, &gate))
                            };
                            if let Some(c) = sample {
                                break c;
                            }
                            if gate.load(Ordering::Acquire) == 255 {
                                return;
                            }
                            if !cfg!(test) {
                                let why = match worker.as_mut() {
                                    None => "启动失败".to_string(),
                                    Some(p) => match p.0.try_wait() {
                                        Ok(Some(status)) => format!("解码器退出 {status}"),
                                        _ => "超时或无图像".to_string(),
                                    },
                                };
                                strip_diagnostic(&why, j, n, errors);
                            }
                            worker = None;
                            decoder = None;
                            errors += 1;
                            if errors >= 2 {
                                return;
                            }
                            std::thread::sleep(Duration::from_millis(200));
                        };
                        complete[j] = color;
                        if tx.send((j, Some(color))).is_err() {
                            return;
                        }
                    }
                    if let Some(k) = key
                        && stamp(&file, n, dur, fps).as_ref() == Some(&k)
                        && let Ok(mut cache) = STRIPS.lock()
                    {
                        cache.push_front((k, complete));
                        cache.truncate(12);
                    }
                });
        }
        let before = self.done;
        if let Some(rx) = &self.receiver {
            loop {
                match rx.try_recv() {
                    Ok((i, c)) => {
                        self.colors[i] = c;
                        self.done += 1;
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.failed = self.done < self.colors.len();
                        self.receiver = None;
                        break;
                    }
                }
            }
            if self.done == self.colors.len() {
                self.receiver = None;
            }
        }
        if self.done == before {
            return false;
        }
        // Fill to the nearest measured column, never blend across a hard cut.
        self.raster.clear();
        let mut right = self
            .colors
            .iter()
            .enumerate()
            .filter_map(|(j, c)| c.map(|v| (j, v)))
            .peekable();
        let mut left = None;
        for i in 0..self.colors.len() {
            if right.peek().is_some_and(|(j, _)| *j == i) {
                left = right.next();
            }
            let color = match (left, right.peek().copied()) {
                (Some((a, c)), Some((b, d))) => {
                    if i - a <= b - i {
                        c
                    } else {
                        d
                    }
                }
                (Some((_, c)), _) | (_, Some((_, c))) => c,
                _ => return true,
            };
            self.raster.extend(color.to_le_bytes());
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    proptest::proptest! {
        #[test]
        fn cached_reentry_is_immediate_and_source_bound(g in 1u64..u64::MAX, us in 0u64..59_999_999,limited in proptest::bool::ANY) {
            let t=us as f64/1e6;
            let mut p=Preview::default();
            p.reset(g);
            p.set_limited(limited);
            p.cache.push_back(ResultFrame{at:t,key:(g,t.to_bits(),true),
                image:Some(Image{width:1,height:1,pixels:vec![1,2,3,0]})});
            p.leave();
            p.request(Path::new("a.mov"),t,60.);
            proptest::prop_assert!(p.active && p.precise() && p.worker.is_none());
            p.leave();
            p.set_limited(true);
            p.preview_at(Path::new("a.mov"),t+1e-6,60.,true);
            proptest::prop_assert!(!p.precise());
            p.reset(g+1);
            proptest::prop_assert!(p.cache.is_empty() && p.image().is_none());
        }
        #[test]
        fn strip_resumes_and_fills_nearest_column(n in 2usize..160,a in 0usize..500,b in 0usize..500) {
            let (tx,rx)=mpsc::sync_channel(2);
            let mut strip=Strip{failed:false,generation:1,resolution:n,colors:vec![None;n],receiver:Some(rx),raster:Vec::new(),throttle:Default::default(),done:0};
            let (left,right)=(a%(n/2),n/2+b%(n-n/2));
            strip.tick(1,None,1.,24.,n,254);
            tx.send((left,Some(11))).unwrap();
            tx.send((right,Some(22))).unwrap();
            proptest::prop_assert!(strip.tick(1,None,1.,24.,n,42));
            proptest::prop_assert_eq!(strip.throttle.load(std::sync::atomic::Ordering::Relaxed),42);
            proptest::prop_assert_eq!(strip.raster.len(),4*n);
            for i in 0..n {
                proptest::prop_assert_eq!(strip.raster[4*i],if i.abs_diff(left)<=i.abs_diff(right){11}else{22});
            }
        }
        #[test]
        fn progressive_color_strip_is_a_permutation(n in 0usize..4097){
            let mut samples=order(n);
            samples.sort_unstable();
            proptest::prop_assert!(samples.into_iter().eq(0..n));
        }
    }
    #[test]
    fn strip_covers_all_frames_without_duplicate_decodes() {
        for n in [0, 1, 23, 24, 25, 72, 383, 384, 519, 768, 1536] {
            let mut indices = order(n);
            if n >= 24 {
                for (i, col) in indices[..24].iter().enumerate() {
                    assert!((*col * 24).abs_diff(i * n + n / 2) <= 24);
                }
            }
            indices.sort_unstable();
            assert_eq!(indices, (0..n).collect::<Vec<_>>());
        }
    }
    #[test]
    #[ignore = "needs libmpv and fixtures"]
    fn lazy_and_cached() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples");
        let mut p = Preview::default();
        for (id, name) in [
            (1, "alpha-4444.mov"),
            (2, "h264-aac.mp4"),
            (3, "stress/8k24.mp4"),
        ] {
            if id == 3 && std::env::var_os("MPLAYER_BENCH").is_none() {
                continue;
            }
            let path = dir.join(name);
            p.reset(id);
            let start = Instant::now();
            while p.image().is_none() {
                p.request(&path, 1.25, 3.);
                assert!(start.elapsed().as_secs() < 7 && !p.failed(), "{name}");
                std::thread::sleep(Duration::from_millis(8));
            }
            let img = p.image().unwrap();
            assert_eq!(img.pixels.len(), 448 * 252 * 4);
            assert!(img.pixels.iter().any(|b| *b > 160));
            eprintln!("preview {name} {:?}", start.elapsed());
            p.request(&path, 2.3, 3.);
            p.request(&path, 1.25, 3.);
            assert!(p.image().is_some());
            while !p.precise() {
                p.request(&path, 1.25, 3.);
                assert!(start.elapsed().as_secs() < 8 && !p.failed(), "{name}");
                std::thread::sleep(Duration::from_millis(8));
            }
            p.reset(id + 1);
            assert!(p.image().is_none());
        }
    }
}

fn strip_diagnostic(why: &str, sample: usize, total: usize, retries: u8) {
    use std::io::Write;
    let Some(dir) = std::env::var_os("LOCALAPPDATA") else {
        return;
    };
    let dir = PathBuf::from(dir).join("PvPlayer");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let file = dir.join("strip.log");
    if file.metadata().is_ok_and(|m| m.len() >= 64 * 1024) {
        return;
    }
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    if let Ok(mut log) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
    {
        let _ = writeln!(
            log,
            "{ts} v{} sample={sample}/{total} retries={retries} {why}",
            env!("CARGO_PKG_VERSION")
        );
    }
}
#[test]
#[ignore = "packaged worker executable"]
fn strip_process_recovers_from_decoder_exit() {
    let Some(exe) = std::env::var_os("PV_TEST_PLAYER") else {
        return;
    };
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/h264-aac.mp4");
    let gate = std::sync::atomic::AtomicU8::new(0);
    let mut w = StripWorker::open(Path::new(&exe), &path).unwrap();
    let first = w.sample(0.5, &gate).unwrap();
    w.0.kill().unwrap();
    w.0.wait().unwrap();
    assert!(w.sample(0.7, &gate).is_none());
    drop(w);
    let mut w = StripWorker::open(Path::new(&exe), &path).unwrap();
    assert_eq!(w.sample(0.5, &gate), Some(first));
}
