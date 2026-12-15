//! Short SDR clips only. A partial index must never substitute the last frame
//! written for a later timestamp. Publish complete JPEGs individually.
use super::{Process, decoder};
use crate::{Session, prefs};
use std::{
    io::{self, BufRead, BufReader},
    path::Path,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const REST: Duration = Duration::from_millis(90);
type Slot = OnceLock<Box<[u8]>>;

struct Buffer {
    fps: f64,
    slots: Box<[Slot]>,
    pause: AtomicBool,
    stop: AtomicBool,
}
impl Buffer {
    fn new(fps: f64, count: usize) -> Self {
        Self {
            fps,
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
        self.slots.get(i as usize)?.get().map(Box::as_ref)
    }
    fn build(&self, file: &Path, quality: usize) -> io::Result<()> {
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
            "setpts=PTS-STARTPTS,fps={:.8}:start_time=0:round=near,scale={width}:{height}:force_original_aspect_ratio=decrease:force_divisible_by=2:flags=bicubic",
            self.fps
        );
        let mut p = Process(
            decoder(file, "4")?
                .args([
                    "-map",
                    "0:V:0",
                    "-an",
                    "-sn",
                    "-vf",
                    &filter,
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
        let mut left = [160, 256, 384][quality] * 1024 * 1024;
        for slot in &self.slots {
            while self.pause.load(Ordering::Relaxed) && !self.stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(32));
            }
            if self.stop.load(Ordering::Relaxed) {
                break;
            }
            let mut bytes = Vec::new();
            loop {
                if input.read_until(0xd9, &mut bytes)? == 0 || bytes.len() > left.min(4_000_000) {
                    return Ok(());
                }
                if bytes.ends_with(&[0xff, 0xd9]) {
                    break;
                }
            }
            if !bytes.starts_with(&[0xff, 0xd8]) {
                break;
            }
            left -= bytes.len();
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
        self.buffer.as_ref()?.get(t)
    }
    pub fn active(&self) -> bool {
        self.buffer.is_some()
    }
    pub fn visible(&self) -> bool {
        self.shown.is_some()
    }
    pub fn frame(&self) -> Option<(f64, &[u8])> {
        let t = self.shown?;
        Some((t, self.buffer.as_ref()?.get(t)?))
    }
    pub fn discard_frame(&mut self) {
        // Do not restart a failing decoder on every paint.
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
        let Some(b) = &self.buffer else {
            return false;
        };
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
        if b.stop.load(Ordering::Relaxed) || b.get(t).is_none() {
            return false;
        }
        self.shown = Some(t);
        true
    }
}
impl Session {
    pub fn quick_tick(&mut self, c: prefs::Prefs, enabled: bool, secondary_ready: bool) {
        let st = &self.st;
        let file = self.queue.current().filter(|file| {
            enabled
                && self.ready
                && self.seq.is_none()
                && c.flag(prefs::quick_mp4)
                && c.flag(prefs::live)
                && !c.flag(prefs::proxy)
                && !c.flag(prefs::rotate)
                && !c.flag(prefs::video_zoom)
                && !c.flag(prefs::pan_fit)
                && file
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("mp4"))
                && (4.0..=300.).contains(&st.dur)
                && (1.0..=120.).contains(&st.fps)
                && st.dur * st.fps <= 18000.
                && st.w > 0
                && st.h > 0
                && st.w.max(st.h) <= 4096
                && st.hdr() == "SDR"
                && !st.has_alpha()
                && st.rotation == 0
                && st
                    .tracks
                    .iter()
                    .filter(|t| t.get("type").and_then(crate::Value::string) == Some("video"))
                    .count()
                    == 1
        });
        let Some(path) = file else {
            if self.quick.active() {
                self.quick = Quick::default();
            }
            return;
        };
        if self
            .quick
            .buffer
            .as_ref()
            .is_some_and(|b| b.fps != st.fps || b.slots.len() != (st.dur * st.fps).round() as usize)
        {
            self.quick = Quick::default();
        }
        if let Some(b) = &self.quick.buffer {
            b.pause.store(self.limit_preview(), Ordering::Relaxed);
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
        } else if self.settled() && !self.limit_preview() {
            let buffer = Arc::new(Buffer::new(st.fps, (st.dur * st.fps).round() as usize));
            let file = path.to_owned();
            let quality = c[prefs::fast_quality];
            self.quick.buffer = Some(buffer.clone());
            // Missing or incompatible FFmpeg leaves empty slots. The normal
            // player handles every miss without waiting for the worker.
            let _ = std::thread::Builder::new()
                .name("mp4-preview".into())
                .spawn(move || {
                    if file.is_file() {
                        let _ = buffer.build(&file, quality);
                    }
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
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
