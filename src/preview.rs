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
        if self.entered.get_or_insert_with(Instant::now).elapsed() < Duration::from_millis(75) {
            return;
        }
        if !self.active || (self.at - seconds).abs() > 0.0001 {
            self.settled = Some(Instant::now());
        }
        self.active = true;
        self.at = seconds;
        let period = (duration / 1800.).clamp(0.125, 2.);
        let bucket = (seconds / period).floor() as u64;
        let exact = !self.limited
            && self
                .settled
                .is_some_and(|x| x.elapsed() >= Duration::from_millis(380));
        let key = (
            self.generation,
            if exact {
                (seconds * 1000.).round() as u64
            } else {
                bucket
            },
            exact,
        );
        if self.limited && self.worker.is_none() {
            self.requested = Some(key);
            return;
        }
        let w = self.worker.get_or_insert_with(Worker::spawn);
        for frame in w.rx.try_iter() {
            if frame.key.0 != self.generation {
                continue;
            }
            self.cache.retain(|x| x.key != frame.key);
            self.cache.push_front(frame);
            self.cache.truncate(64);
            self.revision += 1;
        }
        if self.requested == Some(key) {
            return;
        }
        self.requested = Some(key);
        self.revision += 1;
        if let Some(index) = self.cache.iter().position(|x| x.key == key) {
            let hit = self.cache.remove(index).unwrap();
            self.cache.push_front(hit);
            *w.latest.lock().unwrap() = None;
        } else if !self.limited {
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
            ("vd-lavc-threads", "4"),
            ("vd-lavc-skiploopfilter", "all"),
            ("hwdec", "no"),
            ("demuxer-max-bytes", "12MiB"),
            ("demuxer-readahead-secs", "0.15"),
            ("demuxer-max-back-bytes", "2MiB"),
            (
                "vf",
                "lavfi=[scale=224:126:force_original_aspect_ratio=decrease:flags=fast_bilinear]",
            ),
        ],
    )
    .ok()?;
    engine::load(&m, path, 81);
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
    m.command(91, &["screenshot-raw", "video", "bgra"]);
    let result = wait(m, true)?;
    let n = |key| usize::try_from(result.get(key)?.int()?).ok();
    let (width, height, stride) = (n("w")?, n("h")?, n("stride")?);
    let Value::Bytes(bytes) = result.get("data")? else {
        return None;
    };
    if !(1..=224).contains(&width)
        || !(1..=126).contains(&height)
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

// A separate, bounded queue. Only request a single idle frame at a time.
// The cache contains colors, never full-sized source frames.
const BINS: usize = 96;
pub struct Strip {
    worker: Option<Worker>,
    pub colors: [Option<u32>; BINS],
    next: usize,
    busy: bool,
    generation: u64,
}
impl Default for Strip {
    fn default() -> Self {
        Self {
            worker: None,
            colors: [None; BINS],
            next: 0,
            busy: false,
            generation: 0,
        }
    }
}
impl Strip {
    pub fn tick(&mut self, id: u64, path: Option<&Path>, duration: f64, idle: bool) -> bool {
        if id != self.generation {
            *self = Self {
                generation: id,
                ..Default::default()
            };
        }
        let mut dirty = false;
        if let Some(w) = &self.worker
            && let Ok(f) = w.rx.try_recv()
        {
            self.busy = false;
            if let Some(image) = f.image {
                let mut rgb = [0u64; 3];
                let mut n = 0;
                for px in image.pixels.as_chunks::<4>().0.iter().step_by(7) {
                    for k in 0..3 {
                        rgb[k] += px[2 - k] as u64;
                    }
                    n += 1;
                }
                if let Some(n) = std::num::NonZeroU64::new(n) {
                    self.colors[f.key.1 as usize] =
                        Some(((rgb[0] / n) << 16 | (rgb[1] / n) << 8 | (rgb[2] / n)) as u32);
                }
                dirty = true;
            }
        }
        if self.next >= BINS && !self.busy {
            self.worker = None;
            return dirty;
        }
        if !self.busy
            && idle
            && duration > 0.
            && let Some(path) = path
        {
            let w = self.worker.get_or_insert_with(Worker::spawn);
            let i = self.next;
            *w.latest.lock().unwrap() = Some(Request {
                key: (id, i as u64, true),
                path: path.into(),
                t: duration * (i as f64 + 0.5) / BINS as f64,
            });
            self.busy = w.signal.try_send(()).is_ok();
            if self.busy {
                self.next += 1;
            }
        }
        dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
            assert_eq!(img.pixels.len(), 224 * 126 * 4);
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
