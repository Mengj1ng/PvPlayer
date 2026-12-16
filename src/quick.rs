//! SDR review clips. A partial index must never substitute the last frame
//! written for a later timestamp. Publish complete JPEGs individually.
use super::{Process, decoder};
use crate::{Session, prefs};
use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader},
    path::Path,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

// Read memory pressure on a slow clock. No WMI queries or hardware enumeration
// in the mouse path. The quality chosen at open stays stable for this clip.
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
fn pressure(now: Instant) -> (bool, bool) {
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
const REST: Duration = Duration::from_millis(90);
type Slot = OnceLock<Box<[u8]>>;

const PAGES: usize = 4;
const STILL: Duration = Duration::from_millis(140);

// A memory budget is per decoder (including both active and retained pages).
// Never run a whole second pass over a long clip or a 4K camera original.
#[derive(Clone, Copy, PartialEq)]
struct Plan {
    fps: f64,
    frames: usize,
    paged: bool,
    quality: usize,
}
impl Plan {
    fn for_file(file: &Path, s: &crate::session::Status, quality: usize) -> Option<Self> {
        let ext = file.extension()?.to_str()?;
        if !["mp4", "mov", "m4v", "qt"]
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
        let paged =
            s.dur > 300. || frames > 18_000 || s.w * s.h > 2560 * 1440 || s.bytes > 1_073_741_824;
        Some(Self {
            fps: s.fps,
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
    fn can_fill(self, paused: bool, ready: bool, dragging: bool) -> bool {
        // The short-clip worker reads its own stream, independent of mpv seeks.
        // Waiting for a settled seek during a drag starves both cold A/B caches.
        // Paged jobs need a stable focus and must never chase a moving pointer.
        if dragging {
            return paused && !self.paged;
        }
        ready && (!self.paged || paused)
    }
    fn lanes(self, cores: usize, dual: bool) -> usize {
        // Reserve cores for playback, audio, analysis and the compositor.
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
        let lanes = plan.lanes(
            std::thread::available_parallelism().map_or(1, usize::from),
            dual,
        );
        let remaining = AtomicUsize::new(plan.budget());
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
        let quality = plan.quality;
        if self.stop.load(Ordering::Acquire) {
            return Ok(());
        }
        // Input seek uses integer microseconds. Stay just before the selected
        // CFR frame so rounding cannot discard it for rates such as 24000/1001.
        let cut = ((self.start + offset) as f64 - 0.25).max(0.) / self.fps;
        // Seek before the page for reordered GOPs. Trim on timestamps
        // before rebasing, so missing preroll cannot shift slot zero.
        let start = (cut - 1.).max(0.);
        let trim = cut - start;
        // Rebase timestamps, then sample on the same grid as Status::snap.
        // For VFR this is a time preview, never the source of a release seek.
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
        let filter = format!(
            "trim=start={trim:.9},setpts=PTS-STARTPTS,fps={:.8}:start_time=0:round=near,scale={width}:{height}:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=bicubic",
            self.fps
        );
        let mut p = Process(
            decoder(
                file,
                if plan.paged && quality == 0 {
                    "1"
                } else if plan.paged {
                    "2"
                } else {
                    "4"
                },
                start,
            )?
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
                "5",
                "-threads",
                if quality == 0 { "1" } else { "2" },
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
            loop {
                if input.read_until(0xd9, &mut bytes)? == 0 {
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

#[derive(Default)]
pub struct Quick {
    buffer: Option<Arc<Buffer>>,
    recent: VecDeque<Arc<Buffer>>,
    plan: Option<Plan>,
    focus: Option<(usize, Instant)>,
    worker: Option<std::thread::JoinHandle<()>>,
    exhausted: bool,
    light: Option<bool>,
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
            if plan.paged && !paused && self.worker.as_ref().is_some_and(|w| !w.is_finished()) {
                b.stop.store(true, Ordering::Release);
            }
            b.pause.store(!available, Ordering::Relaxed);
            if !plan.paged {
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
        let range = plan.range(at);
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
            if self.recent.len() >= PAGES - 1 {
                self.recent.pop_front();
            }
            self.recent.push_back(old);
        }
        let mut page = Buffer::new(plan.fps, range.len());
        page.start = range.start;
        let b = Arc::new(page);
        self.buffer = Some(b.clone());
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
    pub fn active(&self) -> bool {
        self.buffer.is_some()
    }
    pub fn visible(&self) -> bool {
        self.shown.is_some()
    }
    pub fn frame(&self) -> Option<(f64, &[u8])> {
        let t = self.shown?;
        Some((t, self.at(t)?))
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
        self.handoff = Handoff::default();
        self.pointer = None;
        self.shown = None;
    }
    pub fn keep_at(&mut self, t: Option<f64>) {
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
        if self.buffer.is_none() {
            return false;
        }
        if self.pointer.is_none_or(|(last, _)| last != t) {
            self.handoff = Handoff::default();
            self.pointer = Some((t, now));
            self.shown = None;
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
        let file = self.queue.current().filter(|_| {
            enabled
                && self.ready
                && self.seq.is_none()
                && c.flag(prefs::quick_mp4)
                && c.flag(prefs::live)
                && !c.flag(prefs::proxy)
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
        let mode = c[prefs::scrub_load];
        let (light, hold) = throttle(
            mode,
            low,
            critical,
            self.health.constrained(),
            st.pause,
            dragging,
        );
        let light = if mode == 0 {
            *self.quick.light.get_or_insert(light)
        } else {
            light
        };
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
        plan.paged |= self.quick.exhausted;
        if self.quick.plan != Some(plan) {
            let exhausted = self.quick.exhausted;
            self.quick = Quick::default();
            self.quick.plan = Some(plan);
            self.quick.exhausted = exhausted;
        }
        self.quick.light = Some(light);
        self.quick.throttled = hold || light;
        let can_fill = !hold && plan.can_fill(st.pause, ready, dragging);
        self.quick
            .fill(path, plan, st.time(), st.pause, can_fill, dual);
        if let Some(t) = self.quick.shown {
            if !self.settled()
                || !secondary_ready
                || st.seeking
                || (self.scrubbing && self.drag_target() != Some(t))
            {
                self.quick.handoff = Handoff::default();
            } else {
                let delta = st.time() - t;
                let at_target = st.eof
                    || delta.abs() * st.fps < 0.55
                    || !st.pause && (0.0..0.25).contains(&delta);
                if self
                    .quick
                    .handoff
                    .complete(Instant::now(), at_target, refresh())
                {
                    self.quick.shown = None;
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
        s.dur = 321.;
        assert!(eligible("a.mp4", &s).unwrap().paged);
        s.dur = 16.;
        s.w = 3840;
        s.h = 2160;
        assert!(eligible("a.MOV", &s).unwrap().paged);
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
                let short=Plan{fps:60.,frames:960,paged:false,quality:1};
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
            let plan=Plan{fps,frames:samples,paged:true,quality};
            let i=focus%samples;
            let span=plan.range(i as f64/fps);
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
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4096))]
        #[test]
        fn fuzz_preview_partition(frames in 1usize..18001,cores in 1usize..257,paged in any::<bool>(),dual in any::<bool>(),quality in 0usize..3) {
            let p=Plan{frames,fps:60.,quality,paged};
            let n=p.lanes(cores,dual);
            prop_assert!((1..=if dual{2}else{4}).contains(&n),"decoder count");
            if paged||cores<16||frames<1800{prop_assert_eq!(n,1);}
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
                "libx264",
                "-crf",
                "12",
                "-g",
                "120",
                "-sc_threshold",
                "0",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(ok.success());
        let plan = Plan {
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
