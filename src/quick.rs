//! SDR review clips. A partial index must never substitute the last frame
//! written for a later timestamp. Publish complete JPEGs individually.
use super::{Process, decoder};
use crate::{Session, prefs, session::SCRUB_REST as REST};
use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader, Read},
    path::Path,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

// Read memory pressure on a slow clock. No WMI queries or hardware enumeration
// in the mouse path. Apply changes only at a stable presentation boundary.
#[repr(C)]
#[derive(Default)]
struct Memory {
    length: u32,
    load: u32,
    total: u64,
    available: u64,
    rest: [u64; 5],
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(info: *mut Memory) -> i32;
}
pub(crate) fn pressure(now: Instant) -> (bool, bool) {
    thread_local! {static LAST:std::cell::Cell<Option<(Instant,bool,bool)>>=const{std::cell::Cell::new(None)};}
    LAST.with(|last| {
        if let Some((stamp, low, critical)) = last.get()
            && now.duration_since(stamp) < Duration::from_secs(1)
        {
            return (low, critical);
        }
        let mut info = Memory {
            length: std::mem::size_of::<Memory>() as u32,
            ..Memory::default()
        };
        let ok = unsafe { GlobalMemoryStatusEx(&mut info) } != 0;
        let low = std::thread::available_parallelism().is_ok_and(|n| n.get() <= 4)
            || ok && (info.total <= 8 << 30 || info.available < 2 << 30);
        let critical = ok && (info.available < 768 << 20 || info.load >= 95);
        last.set(Some((now, low, critical)));
        (low, critical)
    })
}
fn throttle(
    mode: usize,
    low: bool,
    critical: bool,
    constrained: bool,
    paused: bool,
    dragging: bool,
) -> (bool, bool) {
    let light = mode == 1 || mode == 0 && low;
    let hold = critical || mode == 0 && constrained && !paused || light && (!paused || dragging);
    (light, hold)
}
#[test]
fn scheduler_prioritizes_playback() {
    for mode in 0..3 {
        assert!(throttle(mode, false, true, false, true, false).1);
    }
    assert_eq!(throttle(0, true, false, false, false, false), (true, true));
    assert_eq!(throttle(0, true, false, false, true, false), (true, false));
    assert_eq!(throttle(0, false, false, true, true, true), (false, false));
    assert_eq!(
        throttle(2, true, false, false, false, false),
        (false, false)
    );
}
type Slot = OnceLock<Box<[u8]>>;

const PAGES: usize = 4;
const STILL: Duration = Duration::from_millis(140);

// A memory budget is per decoder (including both active and retained pages).
// Never run a whole second pass over a long clip or a ProRes camera original.
#[derive(Clone, Copy, PartialEq)]
struct Plan {
    fps: f64,
    frames: usize,
    source: [i64; 2],
    paged: bool,
    quality: usize,
}
impl Plan {
    fn for_file(file: &Path, s: &crate::session::Status, quality: usize) -> Option<Self> {
        let ext = file.extension()?.to_str()?;
        // Matroska editions and broadcast programs may remap the visible
        // timeline or track. Only index simple, local H.264 variants.
        let transport = ext.eq_ignore_ascii_case("ts");
        let remux = transport || ext.eq_ignore_ascii_case("mkv");
        if remux && (s.codec != "h264" || s.editions.len() > 1) {
            return None;
        }
        if !remux
            && !["mp4", "mov", "m4v", "qt"]
                .iter()
                .any(|e| ext.eq_ignore_ascii_case(e))
            || !(1.0..=86_400.).contains(&s.dur)
            || !(1.0..=120.).contains(&s.fps)
            || !(1..=8192).contains(&s.w)
            || !(1..=8192).contains(&s.h)
            || s.pix.is_empty()
            || s.has_alpha()
            || s.rotation != 0
            || s.hdr() != "SDR"
            || s.tracks
                .iter()
                .filter(|t| t.get("type").and_then(crate::Value::string) == Some("video"))
                .count()
                != 1
        {
            return None;
        }
        let frames = (s.dur * s.fps).round() as usize;
        let large = s.w * s.h > 2560 * 1440;
        let short_delivery = large
            && !remux
            && matches!(s.codec.as_str(), "hevc" | "h264")
            && s.dur <= 90.
            && frames <= 5400
            && (1..=2_147_483_648).contains(&s.bytes)
            && quality > 0;
        let paged = !short_delivery
            && (s.dur > 300. || frames > 18_000 || large || s.bytes > 1_073_741_824);
        if transport && paged {
            return None;
        }
        Some(Self {
            fps: s.fps,
            source: [s.w, s.h],
            frames,
            paged,
            quality,
        })
    }
    fn range(self, t: f64) -> std::ops::Range<usize> {
        if !self.paged {
            return 0..self.frames;
        }
        let focus = ((t * self.fps).round() as usize).min(self.frames - 1);
        let len = ((self.fps * 4.).round() as usize)
            .clamp(1, 180)
            .min(self.frames);
        let start = focus.saturating_sub(len / 2).min(self.frames - len);
        start..start + len
    }
    fn high_resolution(self) -> bool {
        self.source[0] * self.source[1] > 2560 * 1440
    }
    fn key_window(self, at: f64) -> std::ops::Range<usize> {
        // Cover a five-second rewind and two forward taps. Near either
        // boundary use the unused budget on the other side.
        let len = ((self.fps * 18.).ceil() as usize).min(540).min(self.frames);
        let start = (((at - 6.).max(0.) * self.fps).floor() as usize).min(self.frames - len);
        start..start + len
    }
    fn can_fill(self, paused: bool, ready: bool, dragging: bool) -> bool {
        // The short-clip worker reads its own stream, independent of mpv seeks.
        // Waiting for a settled seek during a drag starves both cold A/B caches.
        // Paged jobs need a stable focus and must never chase a moving pointer.
        if self.high_resolution() && !paused {
            return false;
        }
        if dragging {
            return paused && !self.paged;
        }
        ready && (!self.paged || paused)
    }
    fn lanes(self, cores: usize, dual: bool) -> usize {
        // Reserve cores for playback, audio, analysis and the compositor.
        // A second lane can cover the tail of a short PV before the pointer
        // reaches it. Avoid parallel 4K passes and nested A/B decoders.
        if !self.paged
            && !dual
            && !self.high_resolution()
            && self.quality != 0
            && cores >= 24
            && (960..1800).contains(&self.frames)
        {
            return 2;
        }
        if self.paged || self.frames < 1800 {
            return 1;
        }
        (cores / if dual { 16 } else { 8 })
            .clamp(1, if dual { 2 } else { 4 })
            .min(self.frames / 900)
    }
    fn budget(self) -> usize {
        [160, 256, 384][self.quality] * 1024 * 1024 / if self.paged { PAGES } else { 1 }
    }
}

struct Buffer {
    sequential: bool,
    detail: Option<Detail>,
    start: usize,
    overflow: AtomicBool,
    fps: f64,
    slots: Box<[Slot]>,
    pause: AtomicBool,
    stop: AtomicBool,
}
impl Buffer {
    fn new(fps: f64, count: usize) -> Self {
        Self {
            sequential: false,
            detail: None,
            fps,
            start: 0,
            overflow: AtomicBool::new(false),
            slots: (0..count).map(|_| Slot::new()).collect(),
            pause: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        }
    }
    fn get(&self, t: f64) -> Option<&[u8]> {
        let i = (t * self.fps).round();
        if !i.is_finite() || t < 0. {
            return None;
        }
        self.slots
            .get((i as usize).checked_sub(self.start)?)?
            .get()
            .map(Box::as_ref)
    }
    fn build(&self, file: &Path, plan: Plan, dual: bool) {
        let lanes = if self.sequential {
            1
        } else {
            plan.lanes(
                std::thread::available_parallelism().map_or(1, usize::from),
                dual,
            )
        };
        let used: usize = self
            .slots
            .iter()
            .filter_map(Slot::get)
            .map(|bytes| bytes.len())
            .sum();
        let budget = self.detail.map_or(plan.budget(), |d| d.local_budget(plan));
        let remaining = AtomicUsize::new(budget.saturating_sub(used));
        std::thread::scope(|scope| {
            let mut parts = self.slots.chunks(self.slots.len().div_ceil(lanes));
            let first = parts.next().unwrap();
            for (i, part) in parts.enumerate() {
                let offset = (i + 1) * first.len();
                let budget = &remaining;
                let _ = std::thread::Builder::new()
                    .name("preview-part".into())
                    .spawn_scoped(scope, move || {
                        let _ = self.build_range(file, plan, offset, part, budget);
                    });
            }
            let _ = self.build_range(file, plan, 0, first, &remaining);
        });
    }
    fn build_range(
        &self,
        file: &Path,
        plan: Plan,
        offset: usize,
        slots: &[Slot],
        remaining: &AtomicUsize,
    ) -> io::Result<()> {
        // Playback can interrupt a high-resolution pass. Resume at the first
        // missing frame in each lane without discarding published previews.
        let Some(first) = slots.iter().position(|slot| slot.get().is_none()) else {
            return Ok(());
        };
        let slots = &slots[first..];
        let offset = offset + first;
        let quality = plan.quality;
        if self.stop.load(Ordering::Acquire) {
            return Ok(());
        }
        // Keep the original sampling phase across lanes and pages. Re-zeroing
        // at the first decoded frame after a PTS gap shifts the rest of a VFR
        // segment. Seek early on an integer output-frame boundary,
        // resample on the shared grid, then rebase. Release still uses mpv.
        let index = self.start + offset;
        let transport = crate::engine::transport(file);
        let preroll = index.min((self.fps * if transport { 6. } else { 1. }).ceil() as usize);
        let start = (index - preroll) as f64 / self.fps;
        let phase = preroll as f64 / self.fps;
        // Size long clips for the fixed byte budget. Never drop alternate frames.
        let tier = match self.slots.len() {
            0..=1800 => 0,
            1801..=3600 => 1,
            3601..=9000 => 2,
            _ => 3,
        };
        let height = [
            [288, 288, 216, 162],
            [540, 432, 324, 216],
            [720, 540, 432, 288],
        ][quality][tier];
        let width = height * 16 / 9;
        // Average the footprint of each destination pixel on large reductions.
        // Keep bicubic for near-native resolution and upscaling.
        let flags = if plan.source[0] >= width * 2 || plan.source[1] >= height * 2 {
            "area"
        } else {
            "bicubic"
        };
        // TS has no global seek index. A seek can land before a long GOP
        // but decode only its next IDR. Do not let fps pad that image over
        // missing timestamps. Bound the rejected segment's decode work.
        let mut filter = String::new();
        if transport && start > 0. {
            let limit = phase + slots.len() as f64 / self.fps + 0.5;
            let deadline = phase + 0.49 / self.fps;
            filter = format!("trim=end={limit:.9},select='lte(start_t,{deadline:.9})',");
        }
        let scale = self.detail.map_or_else(|| format!("scale={width}:{height}:force_original_aspect_ratio=decrease:force_divisible_by=2:flags={flags}"), Detail::filter);
        let filter = format!(
            "{filter}fps={:.8}:start_time={phase:.9}:round=near,setpts=PTS-STARTPTS,{scale}",
            self.fps
        );
        let keys = plan.paged && self.slots.len() > 180;
        let mut command = decoder(
            file,
            if keys {
                "6"
            } else if plan.paged && quality == 0 {
                "1"
            } else if plan.paged {
                "2"
            } else {
                "4"
            },
            start,
        )?;
        if (!plan.paged || keys)
            && quality > 0
            && std::thread::available_parallelism().is_ok_and(|n| n.get() >= 16)
        {
            command.args(["-filter_threads", if keys { "4" } else { "2" }]);
        }
        let mut p = Process(
            command
                .args([
                    "-map",
                    "0:V:0",
                    "-an",
                    "-sn",
                    "-vf",
                    &filter,
                    "-frames:v",
                    &slots.len().to_string(),
                    "-c:v",
                    "mjpeg",
                    "-q:v",
                    if self.detail.is_some() { "3" } else { "5" },
                    "-threads",
                    if self.detail.is_some() {
                        "4"
                    } else if quality == 0 {
                        "1"
                    } else {
                        "2"
                    },
                    "-f",
                    "image2pipe",
                    "pipe:1",
                ])
                .spawn()?,
        );
        let mut input = BufReader::with_capacity(65536, p.0.stdout.take().unwrap());
        for slot in slots {
            while self.pause.load(Ordering::Relaxed) && !self.stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(32));
            }
            if self.stop.load(Ordering::Relaxed) {
                break;
            }
            let mut bytes = Vec::new();
            let cap = remaining.load(Ordering::Relaxed).min(4_000_000);
            loop {
                if (&mut input)
                    .take((cap + 1 - bytes.len()) as u64)
                    .read_until(0xd9, &mut bytes)?
                    == 0
                {
                    return Ok(());
                }
                if bytes.len() > remaining.load(Ordering::Relaxed).min(4_000_000) {
                    self.overflow.store(true, Ordering::Release);
                    return Ok(());
                }
                if bytes.ends_with(&[0xff, 0xd9]) {
                    break;
                }
            }
            if !bytes.starts_with(&[0xff, 0xd8]) {
                break;
            }
            if slot.get().is_some() {
                continue;
            }
            // Keep compatibility with Rust 1.88 (renamed in 1.95).
            #[allow(deprecated)]
            if remaining
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                    left.checked_sub(bytes.len())
                })
                .is_err()
            {
                self.overflow.store(true, Ordering::Release);
                return Ok(());
            }
            let _ = slot.set(bytes.into_boxed_slice());
        }
        Ok(())
    }
}

// PlaybackRestart acknowledges the seek, but the child video swap chain and
// GDI preview are composited separately. A single refresh can still be
// displaying the previously queued present, especially after mouse-up.
fn refresh() -> Option<u64> {
    use windows_sys::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
    let mut timing = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    (unsafe { DwmGetCompositionTimingInfo(std::ptr::null_mut(), &mut timing) } >= 0)
        .then_some(timing.cRefresh)
}

#[derive(Default)]
struct Handoff {
    settled: Option<Instant>,
    ready: Option<(Instant, Option<u64>)>,
}
impl Handoff {
    fn complete(&mut self, now: Instant, at_target: bool, tick: Option<u64>) -> bool {
        let since = *self.settled.get_or_insert(now);
        // VFR timestamps and audio tails need not fall on the nominal frame grid.
        if !at_target && now.duration_since(since) < Duration::from_millis(150) {
            self.ready = None;
            return false;
        }
        let (start, first) = *self.ready.get_or_insert((now, tick));
        let age = now.duration_since(start);
        age >= Duration::from_millis(56)
            || age >= Duration::from_millis(26)
                && first
                    .zip(tick)
                    .is_some_and(|(a, b)| b.saturating_sub(a) >= 2)
    }
}

// No low-resolution proxy enlargement on the long-GOP path. Use the next
// display tier up, capped at source dimensions. Budget includes sync samples.
#[derive(Clone, Copy, PartialEq)]
struct Detail {
    width: i64,
    bt709: bool,
}
impl Detail {
    fn filter(self) -> String {
        let color = if self.bt709 {
            ":in_color_matrix=bt709:out_color_matrix=bt601"
        } else {
            ""
        };
        format!(
            "scale={}:-2:flags=lanczos:out_range=pc{color},format=yuvj420p",
            self.width
        )
    }
    fn pages(self) -> usize {
        if self.width > 2560 { 1 } else { 2 }
    }
    fn local_budget(self, plan: Plan) -> usize {
        (plan.budget() * PAGES - self.sync_budget(plan)) / self.pages()
    }
    fn sync_budget(self, plan: Plan) -> usize {
        if self.width > 2560 {
            plan.budget() * 3 / 2
        } else {
            plan.budget()
        }
    }
}

#[derive(Default)]
pub struct Quick {
    sequential: bool,
    pub(crate) view_width: i64,
    detail: Option<Detail>,
    sparse: Option<crate::session::sparse::Cache>,
    sync_target: Option<f64>,
    warm_until: Option<Instant>,
    prime: bool,
    buffer: Option<Arc<Buffer>>,
    recent: VecDeque<Arc<Buffer>>,
    plan: Option<Plan>,
    focus: Option<(usize, Instant)>,
    worker: Option<std::thread::JoinHandle<()>>,
    exhausted: bool,
    light: bool,
    recover: Option<Instant>,
    direction: i8,
    pub throttled: bool,
    failed: bool,
    suspended: bool,
    pointer: Option<(f64, Instant)>,
    shown: Option<f64>,
    handoff: Handoff,
}
impl Drop for Quick {
    fn drop(&mut self) {
        if let Some(b) = &self.buffer {
            b.stop.store(true, Ordering::Relaxed);
        }
    }
}
impl Quick {
    pub fn prime_keys(&mut self) {
        self.prime = true;
        self.warm_until = Some(Instant::now() + Duration::from_secs(18));
    }
    // Slow seeks are exactly when previously decoded frames matter most.
    // Suspend production separately from resizing the cache. A temporary
    // backlog must not turn a hot index into a cold on-demand page.
    fn low_memory_plan(&mut self, now: Instant, low: bool, dragging: bool) -> bool {
        if low {
            self.recover = Some(now + Duration::from_secs(5));
        }
        if dragging || self.visible() {
            self.light
        } else {
            low || self.recover.is_some_and(|until| now < until)
        }
    }
    pub fn at(&self, t: f64) -> Option<&[u8]> {
        if self.failed || self.suspended {
            return None;
        }
        self.buffer
            .as_ref()?
            .get(t)
            .or_else(|| self.recent.iter().find_map(|b| b.get(t)))
    }
    fn fill(
        &mut self,
        path: &Path,
        plan: Plan,
        at: f64,
        paused: bool,
        available: bool,
        dual: bool,
    ) {
        // Reads are lock-free. Only the UI rotates complete windows, and
        // never while either side of a paired seek still needs its image.
        if let Some(b) = &self.buffer {
            let busy = self.worker.as_ref().is_some_and(|w| !w.is_finished());
            if (plan.paged || plan.high_resolution()) && !paused && busy {
                b.stop.store(true, Ordering::Release);
            }
            b.pause.store(!available, Ordering::Relaxed);
            if !plan.paged {
                if available
                    && !busy
                    && plan.high_resolution()
                    && b.stop.swap(false, Ordering::AcqRel)
                {
                    self.start_worker(path, plan, dual, b.clone());
                }
                return;
            }
        }
        if !available || self.failed || self.visible() || (plan.paged && !paused) {
            self.focus = None;
            return;
        }
        if plan.paged {
            let pos = (at * plan.fps).round() as usize;
            let now = Instant::now();
            if self.focus.is_none_or(|(last, _)| last != pos) {
                self.focus = Some((pos, now));
                return;
            }
            if self
                .focus
                .is_some_and(|(_, since)| now.duration_since(since) < STILL)
                || self.worker.as_ref().is_some_and(|w| !w.is_finished())
                || self.at(at).is_some()
            {
                return;
            }
        }
        // Bias a new page towards the last movement. Never predict the actual
        // displayed frame, and always retain the exact focus inside the page.
        let range =
            plan.range((at + f64::from(self.direction) * (40. / plan.fps).min(0.9)).max(0.));
        self.load_page(path, plan, dual, range);
    }
    fn fill_keys(
        &mut self,
        path: &Path,
        plan: Plan,
        at: f64,
        step: f64,
        paused: bool,
        ready: bool,
    ) {
        // Warm once at open and briefly anticipate adjacent taps after use.
        // Drop a stale in-progress page on a large jump, not on every tick.
        if let Some(b) = &self.buffer {
            b.pause.store(!ready, Ordering::Relaxed);
            if self.worker.as_ref().is_some_and(|w| !w.is_finished()) {
                if self.prime
                    && ready
                    && ((at + step) * plan.fps < b.start as f64
                        || (at - step) * plan.fps > (b.start + b.slots.len()) as f64)
                {
                    b.stop.store(true, Ordering::Release);
                }
                return;
            }
        }
        if !ready || self.visible() || self.failed {
            return;
        }
        let requested = std::mem::take(&mut self.prime)
            || self.warm_until.is_some_and(|until| Instant::now() < until)
                && !paused
                && self.buffer.as_ref().is_some_and(|b| {
                    !b.overflow.load(Ordering::Relaxed)
                        && b.slots.last().is_some_and(|s| s.get().is_some())
                });
        if self.buffer.is_some()
            && !(paused && self.at(at).is_none()
                || requested
                    && [at - step, at + step].into_iter().any(|t| {
                        t >= 0. && t * plan.fps < plan.frames as f64 && self.at(t).is_none()
                    }))
        {
            return;
        }
        // The 18-second warm-up is sized for five-second jumps. On a
        // spindle, release the reader to the keyframe index sooner when the
        // current shortcut only needs the adjacent second on either side.
        let window = if self.sequential && step <= 1. {
            plan.range(at)
        } else {
            plan.key_window(at)
        };
        self.load_page(path, plan, false, window);
    }
    fn load_page(&mut self, path: &Path, plan: Plan, dual: bool, range: std::ops::Range<usize>) {
        // A decoder failure or a short audio tail must not trigger a process
        // loop. Interrupted jobs are eligible again at the next stable pause.
        if self
            .buffer
            .as_ref()
            .is_some_and(|b| b.start == range.start && !b.stop.load(Ordering::Acquire))
        {
            return;
        }
        if let Some(old) = self.buffer.take()
            && old.start != range.start
        {
            self.recent.push_front(old);
            self.recent
                .truncate(self.detail.map_or(PAGES, Detail::pages) - 1);
        }
        let mut page = Buffer::new(plan.fps, range.len());
        page.sequential = self.sequential;
        page.detail = self.detail;
        page.start = range.start;
        let b = Arc::new(page);
        self.buffer = Some(b.clone());
        self.start_worker(path, plan, dual, b);
    }
    fn start_worker(&mut self, path: &Path, plan: Plan, dual: bool, b: Arc<Buffer>) {
        let file = path.to_owned();
        self.worker = std::thread::Builder::new()
            .name("timeline-preview".into())
            .spawn(move || {
                if file.is_file() {
                    b.build(&file, plan, dual);
                }
            })
            .ok();
        self.failed = self.worker.is_none();
    }
    #[cfg(test)]
    pub fn active(&self) -> bool {
        self.buffer.is_some()
    }
    pub fn visible(&self) -> bool {
        self.shown.is_some()
    }
    pub fn frame(&self) -> Option<(f64, &[u8])> {
        let t = self.shown?;
        if self.sync_target.is_some() {
            return Some((t, self.sparse.as_ref()?.get(t)?));
        }
        Some((t, self.at(t)?))
    }
    pub(crate) fn show_sync(&mut self, key: f64) -> bool {
        let Some((target, _)) = self.pointer else {
            return false;
        };
        if self.suspended || self.failed || self.sparse.as_ref().and_then(|c| c.get(key)).is_none()
        {
            return false;
        }
        self.shown = Some(key);
        self.sync_target = Some(target);
        true
    }
    #[cfg(test)]
    pub(crate) fn has_sync(&self) -> bool {
        self.sparse.as_ref().and_then(|c| c.get(0.)).is_some()
    }
    pub fn discard_frame(&mut self) {
        // Do not restart a failing decoder on every paint.
        self.failed = true;
        if let Some(b) = &self.buffer {
            b.stop.store(true, Ordering::Relaxed);
        }
        self.clear();
    }
    pub fn clear(&mut self) {
        self.sync_target = None;
        self.handoff = Handoff::default();
        self.pointer = None;
        self.shown = None;
    }
    pub fn keep_at(&mut self, t: Option<f64>) {
        // Keep the moving preview over the old swap chain until the exact
        // frame is presented. Never accept the sync sample as the seek result.
        if let Some(target) = t
            && self.sync_target.is_some()
        {
            self.handoff = Handoff::default();
            if self.at(target).is_some() {
                self.sync_target = None;
                self.shown = Some(target);
            } else {
                self.sync_target = Some(target);
            }
            return;
        }
        if self.visible() && self.shown != t {
            self.clear();
            if let Some(target) = t {
                self.follow(target, Instant::now());
            }
        }
    }
    // Once the pointer rests, keep the preview in place until the exact
    // source request completes. An exact request is never satisfied by JPEG.
    pub fn follow(&mut self, t: f64, now: Instant) -> bool {
        if let Some((prev, then)) = self.pointer
            && t != prev
            && now.saturating_duration_since(then) < Duration::from_millis(180)
        {
            self.direction = if t > prev { 1 } else { -1 };
        }
        if self.buffer.is_none() {
            return false;
        }
        if self.pointer.is_none_or(|(last, _)| last != t) {
            self.handoff = Handoff::default();
            self.pointer = Some((t, now));
            self.shown = None;
            self.sync_target = None;
        }
        if self
            .pointer
            .is_some_and(|(_, since)| now.duration_since(since) >= REST)
        {
            return false;
        }
        if self.at(t).is_none() {
            return false;
        }
        self.sync_target = None;
        self.shown = Some(t);
        true
    }
}
impl Session {
    pub fn quick_tick(
        &mut self,
        c: prefs::Prefs,
        enabled: bool,
        secondary_ready: bool,
        dragging: bool,
        dual: bool,
    ) {
        let st = &self.st;
        let profile = c[prefs::workload];
        let file = self.queue.current().filter(|_| {
            enabled
                && self.mov.is_none()
                && profile != 2
                && self.ready
                && self.seq.is_none()
                && c.flag(prefs::quick_mp4)
                && c.flag(prefs::live)
                && (profile == 3 || !c.flag(prefs::proxy))
                && !c.flag(prefs::rotate)
                && !c.flag(prefs::pan_fit)
        });
        let Some((path, mut plan)) =
            file.and_then(|p| Plan::for_file(p, st, c[prefs::fast_quality]).map(|plan| (p, plan)))
        else {
            if self.quick.plan.is_some() {
                self.quick = Quick::default();
            }
            return;
        };
        // Geometry changes suspend compositing, not the index. Resetting
        // zoom should not make a fully indexed clip cold again.
        self.quick.suspended = c.flag(prefs::video_zoom);
        if self.quick.suspended {
            self.quick.clear();
            if let Some(b) = &self.quick.buffer {
                b.pause.store(true, Ordering::Relaxed);
            }
            return;
        }
        let (low, critical) = pressure(Instant::now());
        let mode = if profile == 3 {
            1
        } else {
            c[prefs::scrub_load]
        };
        let (light, hold) = throttle(
            mode,
            low,
            critical,
            self.health.constrained(),
            st.pause,
            dragging,
        );
        let light = self
            .quick
            .low_memory_plan(Instant::now(), light || critical, dragging);
        if critical && !dragging && !self.quick.visible() {
            self.quick = Quick::default();
            self.quick.throttled = true;
            return;
        }
        if light {
            plan.quality = 0;
            plan.paged = true;
        }
        let ready = self.settled() && !st.seeking && !self.limit_preview();
        // Switch to bounded on-demand windows when an unusually complex
        // short clip exhausts its byte budget. Never evict a visible frame.
        if !plan.paged
            && !self.quick.exhausted
            && st.pause
            && ready
            && !dragging
            && !self.quick.visible()
            && self
                .quick
                .buffer
                .as_ref()
                .is_some_and(|b| b.overflow.load(Ordering::Acquire) && b.get(st.time()).is_none())
        {
            self.quick.exhausted = true;
        }
        // Repeated TS on-demand reads would cost six seconds of preroll
        // per small page. Fall back to original frames under memory pressure.
        if (plan.paged || self.quick.exhausted) && crate::engine::transport(path) {
            if self.quick.buffer.is_some() {
                let exhausted = self.quick.exhausted;
                self.quick = Quick::default();
                self.quick.exhausted = exhausted;
            }
            self.quick.throttled = true;
            return;
        }
        plan.paged |= self.quick.exhausted;
        let keys = self.seek_threads
            && !dual
            && plan.paged
            && !light
            && c.step() <= 5.
            && st.codec == "h264"
            && (12.0..=30.).contains(&plan.fps)
            && (2560..=4096).contains(&st.w)
            && (720..=2160).contains(&st.h);
        let width = self.quick.view_width;
        let detail = keys.then(|| Detail {
            width: match width {
                ..=1920 => 1920,
                1921..=2560 => 2560,
                _ => st.w,
            }
            .min(st.w),
            bt709: st.matrix == "bt.709",
        });
        if self.quick.plan != Some(plan)
            || self.quick.detail != detail && !dragging && !self.quick.visible()
        {
            let exhausted = self.quick.exhausted;
            let recover = self.quick.recover;
            self.quick = Quick::default();
            self.quick.view_width = width;
            self.quick.detail = detail;
            self.quick.recover = recover;
            self.quick.plan = Some(plan);
            self.quick.exhausted = exhausted;
        }
        self.quick.sequential = self.hdd;
        let disk_busy = self.hdd
            && (dragging
                || !ready
                || !st.pause && st.dur - st.pos > 1. && st.buffer.is_some_and(|n| n < 0.6));
        self.quick.light = light;
        self.quick.throttled = hold || light;
        let can_fill = !disk_busy
            && !hold
            && (!light || st.pause && !dragging)
            && plan.can_fill(st.pause, ready, dragging);
        if keys {
            let jump = self.pending_jump();
            let focus = jump.unwrap_or_else(|| st.time());
            // The page has its own decoder. Waiting on each PlaybackRestart
            // prevents any cache progress during a series of exact taps.
            self.quick.fill_keys(
                path,
                plan,
                focus,
                c.step(),
                st.pause,
                (ready || jump.is_some()) && !hold && !dragging && !disk_busy,
            );
            // A tap can precede publication by a few milliseconds. Draw the
            // requested frame as soon as it lands while mpv is still seeking.
            if let Some(t) = jump
                && !self.quick.visible()
                && self.quick.at(t).is_some()
            {
                self.quick.follow(t, Instant::now());
            }
            let page_busy = self
                .quick
                .worker
                .as_ref()
                .is_some_and(|job| !job.is_finished());
            if let Some(index) = &self.quick.sparse {
                index.throttle(
                    self.hdd && (page_busy || hold || disk_busy && !dragging),
                    self.hdd && dragging,
                );
            }
            if !hold
                && !disk_busy
                && ready
                && !dragging
                && !page_busy
                && self.quick.sparse.is_none()
                && let Some(detail) = self.quick.detail
                && let Some(samples) = self.video_rate.sync_samples()
            {
                self.quick.sparse = Some(crate::session::sparse::Cache::start(
                    path,
                    samples,
                    detail.filter(),
                    detail.sync_budget(plan),
                ));
            }
        } else {
            self.quick
                .fill(path, plan, st.time(), st.pause, can_fill, dual);
        }
        if let Some(t) = self.quick.shown {
            if !self.settled() || !secondary_ready || st.seeking || self.dragging_preview() {
                self.quick.handoff = Handoff::default();
            } else {
                let delta = st.time() - self.quick.sync_target.unwrap_or(t);
                let at_target = st.eof
                    || delta.abs() * st.fps < 0.55
                    || !st.pause && (0.0..0.25).contains(&delta);
                if self
                    .quick
                    .handoff
                    .complete(Instant::now(), at_target, refresh())
                {
                    self.quick.shown = None;
                    self.quick.sync_target = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn release_can_move_past_the_last_mouse_sample() {
        let mut q = Quick::default();
        q.shown = Some(10.);
        q.sync_target = Some(11.);
        q.keep_at(Some(11.04));
        assert_eq!((q.shown, q.sync_target), (Some(10.), Some(11.04)));
        q.keep_at(Some(10.));
        assert_eq!(q.sync_target, Some(10.));
        let b = Arc::new(Buffer::new(25., 300));
        b.slots[276].set(vec![1].into_boxed_slice()).unwrap();
        q.buffer = Some(b);
        q.keep_at(Some(11.04));
        assert_eq!(q.frame(), Some((11.04, &[1u8][..])));
        q.keep_at(None);
        assert!(!q.visible());
    }

    #[test]
    fn eligibility_keeps_alpha_hdr_and_ambiguous_tracks_on_the_original() {
        use crate::Value;
        let video = Value::Map(vec![("type".into(), Value::Str("video".into()))]);
        let mut s = crate::session::Status {
            w: 1920,
            h: 1080,
            dur: 16.,
            fps: 60.,
            pix: "yuv420p".into(),
            gamma: "bt.1886".into(),
            tracks: vec![video.clone()],
            ..Default::default()
        };
        let eligible =
            |name: &str, s: &crate::session::Status| Plan::for_file(Path::new(name), s, 1);
        for name in ["a.MOV", "a.mov", "a.m4v", "a.mp4", "a.Qt"] {
            assert!(!eligible(name, &s).unwrap().paged);
        }
        assert!(eligible("a.ts", &s).is_none());
        s.codec = "h264".into();
        for file in ["a.MKV", "a.ts"] {
            assert!(!eligible(file, &s).unwrap().paged);
            s.editions = vec![video.clone(), video.clone()];
            assert!(eligible(file, &s).is_none());
            s.editions.clear();
        }
        s.dur = 321.;
        assert!(eligible("a.ts", &s).is_none());
        assert!(eligible("a.mp4", &s).unwrap().paged);
        s.dur = 16.;
        s.w = 3840;
        s.h = 2160;
        assert!(eligible("a.MOV", &s).unwrap().paged);
        s.bytes = 1_500_000_000;
        for codec in ["hevc", "h264"] {
            s.codec = codec.into();
            let plan = eligible("a.MOV", &s).unwrap();
            assert!(!plan.paged && !plan.can_fill(false, true, false));
            assert!(plan.can_fill(true, true, false) && plan.can_fill(true, false, true));
            assert_eq!(plan.budget(), 256 * 1024 * 1024);
            assert!(Plan::for_file(Path::new("a.mp4"), &s, 0).unwrap().paged);
            s.dur = 91.;
            assert!(eligible("a.mp4", &s).unwrap().paged);
            s.dur = 16.;
        }
        s.codec = "prores".into();
        assert!(eligible("a.mov", &s).unwrap().paged);
        for gamma in ["pq", "hlg", ""] {
            s.gamma = gamma.into();
            assert!(eligible("a.mp4", &s).is_none());
        }
        s.gamma = "bt.1886".into();
        s.pix = "yuva444p12le".into();
        assert!(eligible("a.mov", &s).is_none());
        s.pix = "yuv420p".into();
        s.tracks.push(video);
        assert!(eligible("a.mov", &s).is_none());
    }

    proptest! {
        #[test]
        fn cold_scrub_allows_only_independent_short_clip_jobs(
            timeline in prop::collection::vec((any::<bool>(),any::<bool>(),any::<bool>()),1..128)
        ){
            for (paused,ready,dragging) in timeline {
                let short=Plan{source:[1920,1080],fps:60.,frames:960,paged:false,quality:1};
                let paged=Plan{paged:true,..short};
                prop_assert_eq!(paged.can_fill(paused,ready,dragging),paused && ready && !dragging);
                if dragging {
                    prop_assert_eq!(short.can_fill(paused,ready,true),paused);
                } else {
                    prop_assert_eq!(short.can_fill(paused,ready,false),ready);
                }
            }
        }
        #[test]
        fn window_is_bounded_and_never_maps_a_neighbour(
            samples in 1usize..10_368_001,
            focus in 0usize..10_368_001,
            fps in prop::sample::select(vec![1.,24.,24000./1001.,60.,60000./1001.,120.]),
            quality in 0usize..3
        ){
            let plan=Plan{source:[1920,1080],fps,frames:samples,paged:true,quality};
            let i=focus%samples;
            let span=plan.range(i as f64/fps);
            if fps <= 30. {
                let keys=plan.key_window(i as f64/fps);
                prop_assert!(keys.len()<=540 && keys.end<=samples);
                for delta in [-5.,0.,5.,10.] {
                    let j=(i as f64 + delta*fps).round().clamp(0.,(samples-1) as f64) as usize;
                    prop_assert!(keys.contains(&j));
                }
            }
            for direction in [-1.,1.]{
                let biased=plan.range((i as f64/fps+direction*(40./fps).min(0.9)).max(0.));
                prop_assert!(biased.contains(&i));
            }
            prop_assert!(span.contains(&i) && span.len()<=180 && span.end<=samples);
            prop_assert_eq!(PAGES*plan.budget(),[160usize,256,384][quality]*1024*1024);
            let mut page=Buffer::new(fps,span.len());
            page.start=span.start;
            page.slots[i-span.start].set(vec![5].into_boxed_slice()).unwrap();
            prop_assert_eq!(page.get(i as f64/fps),Some(&[5u8][..]));
            for j in [i as f64-1.,i as f64+1.,span.start as f64-1.,span.end as f64] {
                prop_assert!(page.get(j/fps).is_none());
            }
        }

        #[test]
        fn partial_cache_never_substitutes_an_adjacent_frame(
            fps in prop::sample::select(vec![24., 24000./1001., 60., 60000./1001., 120.]),
            ready in 0..=64usize,
            positions in prop::collection::vec(0..=66usize, 1..100)
        ) {
            let b=Arc::new(Buffer::new(fps,64));
            for (i,slot) in b.slots.iter().take(ready).enumerate() {
                slot.set(vec![i as u8].into_boxed_slice()).unwrap();
            }
            let mut q=Quick::default();
            q.buffer=Some(b.clone());
            let now=Instant::now();
            for i in positions {
                let t=i as f64/fps;
                prop_assert_eq!(q.follow(t,now),i<ready);
                prop_assert_eq!(q.frame().map(|(t,b)|(t,b[0])),(i<ready).then_some((t,i as u8)));
            }
            drop(q);
            prop_assert!(b.stop.load(Ordering::Relaxed));
        }

        #[test]
        fn preview_survives_restart_and_retires_after_refresh(
            n in 1u64..100000, ms in 0..56u64, miss in 0..150u64
        ) {
            let mut h = Handoff::default();
            let t = Instant::now();
            prop_assert!(!h.complete(t, false, Some(n)));
            let start = t + Duration::from_millis(miss);
            prop_assert!(!h.complete(start, false, Some(n)));
            prop_assert!(!h.complete(start, true, Some(n)));
            prop_assert!(!h.complete(start + Duration::from_millis(ms),true,Some(n)));
            prop_assert!(!h.complete(start + Duration::from_millis(ms),true,Some(n+1)));
            prop_assert!(h.complete(start + Duration::from_millis(ms.max(26)),true,Some(n+2)));
            let mut vfr = Handoff::default();
            prop_assert!(!vfr.complete(t,false,None));
            prop_assert!(!vfr.complete(t+Duration::from_millis(150),false,None));
            prop_assert!(vfr.complete(t+Duration::from_millis(206),false,None));
        }

        #[test]
        fn stationary_drag_requests_source_once_preview_expires(
            frame in 0..64usize, ms in 0..500u64, change in proptest::bool::ANY
        ) {
            let b=Arc::new(Buffer::new(60.,64));
            b.slots[frame].set(vec![11].into_boxed_slice()).unwrap();
            let mut q=Quick::default();
            q.buffer=Some(b);
            let now=Instant::now();
            let t=frame as f64/60.;
            prop_assert!(q.follow(t,now));
            prop_assert_eq!(q.follow(t,now+Duration::from_millis(ms)),ms<90);
            q.keep_at(Some(if change {t+1./60.}else{t}));
            prop_assert_eq!(q.visible(), !change);
            q.keep_at(None);
            prop_assert!(!q.visible());
        }
    }

    #[test]
    fn invalid_or_failed_cache_falls_back_without_restarting() {
        let b = Arc::new(Buffer::new(24., 1));
        b.slots[0].set(vec![7].into_boxed_slice()).unwrap();
        let mut q = Quick::default();
        q.buffer = Some(b);
        for t in [f64::NAN, f64::INFINITY, -0.001, 1. / 24.] {
            assert!(!q.follow(t, Instant::now()));
        }
        assert!(q.follow(0., Instant::now()));
        q.discard_frame();
        assert!(q.active() && !q.follow(0., Instant::now()) && !q.visible());
    }
}

#[cfg(test)]
mod checks {
    use super::*;
    use proptest::prelude::*;
    #[test]
    fn contention_pauses_production_without_discarding_hot_frames() {
        let mut q = Quick::default();
        let now = Instant::now();
        let (low, hold) = throttle(0, false, false, true, false, false);
        assert!(hold);
        assert!(!q.low_memory_plan(now, low, false));
        assert!(!q.low_memory_plan(now, true, true));
        assert!(q.low_memory_plan(now, true, false));
        q.light = true;
        assert!(q.low_memory_plan(now + Duration::from_secs(4), false, false));
        assert!(q.low_memory_plan(now + Duration::from_secs(6), false, true));
        assert!(!q.low_memory_plan(now + Duration::from_secs(6), false, false));
    }
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4096))]
        #[test]
        fn fuzz_preview_partition(frames in 1usize..18001,cores in 1usize..257,paged in any::<bool>(),dual in any::<bool>(),quality in 0usize..3) {
            let p=Plan{source:[1920,1080],frames,fps:60.,quality,paged};
            let n=p.lanes(cores,dual);
            prop_assert!((1..=if dual{2}else{4}).contains(&n),"decoder count");
            if paged||cores<16||frames<960||frames<1800&&(cores<24||dual||quality==0){prop_assert_eq!(n,1);}
            if frames<1800 {prop_assert!(n<=2);}
            let size=frames.div_ceil(n);
            let mut total=0;
            for i in 0..n {
                prop_assert_eq!(total,i*size);
                total=(total+size).min(frames);
            }
            prop_assert_eq!(total,frames);
            prop_assert!(p.budget()*(if paged{PAGES}else{1})<=384<<20,"memory bound");
        }
    }
    #[test]
    #[ignore = "requires packaged FFmpeg"]
    fn remux_pages_match_mov_with_nonzero_transport_start() {
        use std::process::Command;
        use zune_jpeg::{JpegDecoder, zune_core::bytestream::ZCursor};
        let ffmpeg = super::super::ffmpeg().unwrap();
        let mov = std::env::temp_dir().join(format!("pv-remux-{}.mov", std::process::id()));
        let status = Command::new(&ffmpeg)
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-y",
                "-filter_threads",
                "1",
                "-f",
                "lavfi",
                "-i",
                "nullsrc=s=160x90:r=30,geq=lum='16+mod(N*47,210)':cb=128:cr=128",
                "-frames:v",
                "450",
                "-c:v",
                "libopenh264",
                "-b:v",
                "1M",
                "-g",
                "150",
                "-threads",
                "1",
            ])
            .arg(&mov)
            .status()
            .unwrap();
        assert!(status.success());
        let plan = Plan {
            frames: 450,
            source: [160, 90],
            fps: 30.,
            quality: 0,
            paged: false,
        };
        let full = Buffer::new(plan.fps, plan.frames);
        full.build(&mov, plan, false);
        for ext in ["mkv", "ts"] {
            let path = mov.with_extension(ext);
            let mut command = Command::new(&ffmpeg);
            command
                .args(["-nostdin", "-loglevel", "error", "-y", "-i"])
                .arg(&mov)
                .args(["-c", "copy"]);
            if ext == "ts" {
                command.args(["-output_ts_offset", "3.25"]);
            }
            assert!(command.arg(&path).status().unwrap().success());
            for start in [0, 172, 182, 210, 299, 310, 430] {
                let mut segment = Buffer::new(plan.fps, 7);
                segment.start = start;
                segment.build(&path, plan, false);
                for frame in start..start + 7 {
                    let at = frame as f64 / plan.fps;
                    let first_sample =
                        |jpeg: &[u8]| JpegDecoder::new(ZCursor::new(jpeg)).decode().unwrap()[0];
                    let expected = first_sample(full.get(at).unwrap());
                    let actual = first_sample(
                        segment
                            .get(at)
                            .unwrap_or_else(|| panic!("no {ext} frame {frame}")),
                    );
                    assert!(
                        actual.abs_diff(expected) <= 2,
                        "{ext} frame {frame}: {actual} != {expected}"
                    );
                }
            }
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_file(mov).unwrap();
    }

    #[test]
    #[ignore = "requires packaged FFmpeg"]
    fn vfr_pages_match_continuous_decode_across_pts_gaps() {
        use std::process::Command;
        use zune_jpeg::{JpegDecoder, zune_core::bytestream::ZCursor};
        let path = std::env::temp_dir().join(format!("pv-vfr-{}.mp4", std::process::id()));
        let first_sample = |jpeg: &[u8]| JpegDecoder::new(ZCursor::new(jpeg)).decode().unwrap()[0];
        for (num, den) in [(30, 1), (24000, 1001), (60000, 1001)] {
            // The cut can fall anywhere inside the five missing PTS. Keeping
            // B frames in the source exercises decode-order vs display-order.
            let source = format!(
                "nullsrc=s=64x36:r={num}/{den},geq=lum='16+mod(N*47,210)':cb=128:cr=128,select='not(between(n,64,68))'"
            );
            let status = Command::new(super::super::ffmpeg().unwrap())
                .args([
                    "-nostdin",
                    "-loglevel",
                    "error",
                    "-y",
                    "-filter_threads",
                    "1",
                    "-f",
                    "lavfi",
                    "-i",
                    &source,
                    "-frames:v",
                    "165",
                    "-fps_mode",
                    "vfr",
                    "-c:v",
                    "mpeg4",
                    "-threads",
                    "1",
                    "-q:v",
                    "2",
                    "-bf",
                    "2",
                    "-g",
                    "90",
                ])
                .arg(&path)
                .status()
                .unwrap();
            assert!(status.success());
            let plan = Plan {
                source: [64, 36],
                frames: 150,
                fps: num as f64 / den as f64,
                paged: false,
                quality: 0,
            };
            let full = Buffer::new(plan.fps, plan.frames);
            full.build(&path, plan, false);
            for cut in [0, 12, 62, 63, 64, 65, 66, 67, 68, 69, 72, 123] {
                let mut page = Buffer::new(plan.fps, 15);
                page.start = cut;
                page.build(
                    &path,
                    Plan {
                        paged: true,
                        ..plan
                    },
                    false,
                );
                for i in cut..cut + 15 {
                    let t = i as f64 / plan.fps;
                    let continuous = first_sample(full.get(t).unwrap());
                    let segmented = first_sample(page.get(t).unwrap());
                    assert!(
                        continuous.abs_diff(segmented) <= 2,
                        "{num}/{den} page {cut} frame {i}: {segmented} != {continuous}"
                    );
                }
            }
        }
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    #[ignore = "requires packaged FFmpeg"]
    fn decoded_segment_boundaries() {
        use std::process::Command;
        use zune_jpeg::{JpegDecoder, zune_core::bytestream::ZCursor};
        let path = std::env::temp_dir().join(format!("pv-split-{}.mp4", std::process::id()));
        // A temporal luminance code catches a one-frame shift even at a GOP boundary.
        let ok = Command::new(super::super::ffmpeg().unwrap())
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "nullsrc=s=160x90:r=60000/1001,geq=lum='16+mod(N*47,210)':cb=128:cr=128",
                "-frames:v",
                "3604",
                "-c:v",
                "libopenh264",
                "-b:v",
                "1M",
                "-g",
                "120",
                "-threads",
                "1",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(ok.success());
        let plan = Plan {
            source: [160, 90],
            frames: 3604,
            fps: 60000. / 1001.,
            quality: 0,
            paged: false,
        };
        let b = Buffer::new(plan.fps, plan.frames);
        b.build(&path, plan, false);
        crate::report::verify_temporal_code(&path, plan.fps);
        std::fs::remove_file(path).unwrap();
        for i in [
            0, 1, 899, 900, 901, 902, 1800, 1801, 1802, 1803, 2701, 2702, 2703, 2704, 3602, 3603,
        ] {
            let jpeg = b
                .get(i as f64 / plan.fps)
                .unwrap_or_else(|| panic!("missing {i}"));
            let pixels = JpegDecoder::new(ZCursor::new(jpeg)).decode().unwrap();
            let expected = ((i * 47 % 210) as f64 * 255. / 219.).round() as u8;
            assert!(
                pixels[0].abs_diff(expected) <= 4,
                "frame {i}: {} != {expected}",
                pixels[0]
            );
        }
    }
}
