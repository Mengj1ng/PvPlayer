//! Passive video scopes. Only read A's composited video when the dock is visible.
//! One in-flight request, no frame queue, no work on the audio/video threads.
use super::*;
mod hdr;
mod signal;
use hdr::{Display, Gpu, Mouse};
use pvplayer::mpv::Mpv;
use std::sync::mpsc;
const V: usize = 576;
const RGB: [u32; 3] = [0xff4538, 0x32ef60, 0x248fff];
const BASE: u32 = 0x030405;
const SCALE: u32 = 0x90a4b2;
pub const REPLY: u64 = 717_000_005;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Vectors {
    scale: f32,
    full_targets: bool,
}
impl Default for Vectors {
    fn default() -> Self {
        Self {
            scale: 0.83,
            full_targets: false,
        }
    }
}
impl Vectors {
    fn label(self) -> &'static str {
        if self.full_targets { "100%" } else { "75%" }
    }
    // The basic raster reserves 6% margins. Express the same Cb/Cr
    // displacement as HDRScopes relative to the *circle*, not the tile.
    fn diameter(self) -> f32 {
        0.88 * self.scale
    }
}

#[derive(Clone, Copy)]
struct Input {
    style: [usize; 4],
    display: Display,
    wide: bool,
    crop: [usize; 6],
    epoch: u64,
    depth: bool,
    time: f64,
    full: bool,
    gain: f32,
    trc: &'static str,
}
// Luma-code zones only. A high code is not proof of sensor clipping.
const ZONES: [(usize, u32); 7] = [
    (0, 0x794acb),
    (32, 0x2763bd),
    (103, 0x425569),
    (410, 0x56bb8b),
    (462, 0x8c96a3),
    (921, 0xf3be51),
    (992, 0xed5057),
];
fn zone(code: usize) -> usize {
    ZONES.partition_point(|&(edge, _)| edge <= code) - 1
}

struct Exposure {
    size: (usize, usize),
    map: Vec<u8>,
    count: [usize; 7],
}
impl Exposure {
    fn new(w: usize, h: usize, skip: usize) -> Self {
        let step = skip * w.div_ceil(800 * skip).max(h.div_ceil(450 * skip)).max(1);
        let size = (w.div_ceil(step), h.div_ceil(step));
        Self {
            size,
            map: vec![0; size.0 * size.1 * 4],
            count: [0; 7],
        }
    }
    fn draw(&self, c: &Canvas, r: R, total: usize) {
        if r.2 < 96 || r.3 < 85 {
            return;
        }
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let factor = ((r.2 - 12) as f32 / w as f32).min((r.3 - 76) as f32 / h as f32);
        let (dw, dh) = (
            (w as f32 * factor).round() as i32,
            (h as f32 * factor).round() as i32,
        );
        c.bitmap(
            R(r.0 + (r.2 - dw) / 2, r.1 + 28 + (r.3 - 76 - dh) / 2, dw, dh),
            w,
            h,
            &self.map,
        );
        let y = r.1 + r.3 - 43;
        let band = (r.2 - 12) / 7;
        for (i, (low, color)) in ZONES.iter().copied().enumerate() {
            let x = r.0 + 6 + band * i as i32;
            c.rect(R(x, y, band - 1, 6), color);
            c.mono(R(x, y + 7, band, 15), &low.to_string(), 10, c.p.dim, true);
            c.mono(
                R(x, y + 22, band, 17),
                &format!("{:.1}%", self.count[i] as f32 * 100. / total.max(1) as f32),
                10,
                c.p.ink,
                true,
            );
        }
    }
}
#[test]
fn every_code_maps_to_one_exposure_zone() {
    let mut n = [0; 7];
    for i in 0..1024 {
        n[zone(i)] += 1;
    }
    assert_eq!(n, [32, 71, 307, 52, 459, 71, 32]);
    for skip in 1..9 {
        let e = Exposure::new(3841, 2161, skip);
        assert!(e.size.0 <= 800 && e.size.1 <= 450);
    }
}
struct Chart {
    exposure: Option<Exposure>,
    raster: (usize, usize),
    bins: Vec<[u32; 4]>,
    layout: i32,
    #[cfg(test)]
    frame: Option<(i32, i32, Vec<u8>)>,
    image: [Vec<u8>; 4],
    low: usize,
    high: usize,
    sample: Input,
    count: usize,
}
type Job = (Value, Input);
struct Worker {
    tx: mpsc::SyncSender<Job>,
    rx: mpsc::Receiver<Option<Chart>>,
}
impl Worker {
    fn new(wake: usize) -> Self {
        let (tx, job) = mpsc::sync_channel::<Job>(1);
        let (done, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut gpu = Gpu::load();
            while let Ok((frame, input)) = job.recv() {
                if done.send(analyze(frame, input, &mut gpu)).is_err() {
                    break;
                }
                if wake != 0 {
                    unsafe {
                        PostMessageW(wake as HWND, WAKE, 0, 0);
                    }
                }
            }
        });
        Self { tx, rx }
    }
}
#[derive(Default)]
pub struct Scopes {
    vectors: Vectors,
    region: u8,
    pub details: bool,
    source: signal::Source,
    pub legacy: bool,
    wake: usize,
    area: R,
    mouse: Mouse,
    video_mouse: (i32, i32),
    down: i32,
    events: std::collections::VecDeque<Mouse>,
    interaction: Option<Instant>,
    pub single: usize,
    pan: ZoomPan,
    style: [usize; 4],
    pub frozen: bool,
    pub slow: bool,
    active: bool,
    epoch: u64,
    current: Option<Chart>,
    pending: Option<Input>,
    worker: Option<Worker>,
    computing: bool,
    pub gain: usize,
    pub revision: u64,
    next_due: Option<Instant>,
    refresh: Option<Instant>,
    fallback: bool,
    failed: bool,
    pos: Option<f64>,
}
impl Scopes {
    pub fn toggle_targets(&mut self) {
        self.vectors.full_targets = !self.vectors.full_targets;
        self.invalidate();
    }
    pub fn select(&mut self, k: usize) {
        self.single = k;
        self.pan = Default::default();
    }
    pub fn workspace(&self) -> String {
        let R(x, y, w, h) = self.pan.zone.unwrap_or_default();
        let native = hdr::WORKSPACE.lock().map(|v| *v).unwrap_or_default();
        format!(
            "scope {} {} {} {x} {y} {w} {h} {} {} {} {} {} {}\n",
            self.legacy as i32,
            self.single,
            self.gain,
            self.pan.extra,
            self.pan.x,
            self.pan.y,
            native.map(|v| v.to_string()).join(" "),
            self.vectors.scale,
            self.vectors.full_targets as i32,
        )
    }
    pub fn restore(&mut self, s: &str) {
        let a: Vec<_> = s.split_whitespace().collect();
        if !matches!(a.len(), 35 | 37) || a[0] != "scope" {
            return;
        }
        let val = |i: usize| a[i].parse::<i32>().unwrap_or(0);
        self.legacy = val(1) == 1;
        self.single = val(2).clamp(0, 5) as usize;
        self.gain = val(3).clamp(0, 2) as usize;
        if let Ok(mut data) = hdr::WORKSPACE.lock() {
            *data = std::array::from_fn(|i| val(11 + i));
        }
        let n = |i: usize| {
            a[i].parse::<f32>()
                .ok()
                .filter(|f| f.is_finite())
                .unwrap_or(0.)
        };
        self.vectors = Vectors::default();
        if a.len() == 37 {
            let scale = n(35);
            if (0.06..=1.).contains(&scale) {
                self.vectors.scale = scale;
            }
            self.vectors.full_targets = val(36) == 1;
        }
        let zone = R(val(4), val(5), val(6), val(7));
        if (1..=32768).contains(&zone.2) && (1..=32768).contains(&zone.3) {
            let extra = n(8).clamp(0., 7.);
            self.pan = ZoomPan {
                zone: Some(zone),
                extra,
                x: n(9).clamp(0., zone.2 as f32 * extra),
                y: n(10).clamp(0., zone.3 as f32 * extra),
                last: None,
            };
        }
    }
    pub fn native(&self) -> bool {
        self.current.as_ref().is_some_and(|d| d.layout > 0)
    }
    #[cfg(test)]
    pub fn paint_test(&self, c: &Canvas, r: R) {
        let (w, h, p) = self.current.as_ref().unwrap().frame.as_ref().unwrap();
        c.bitmap(r, *w, *h, p);
    }
    #[cfg(test)]
    pub fn trace_hash(&self) -> Option<u64> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        self.current.as_ref().map(|frame| {
            let mut h = DefaultHasher::new();
            frame.image[0].hash(&mut h);
            h.finish()
        })
    }
    #[cfg(test)]
    pub fn layout_for_test(&self) -> i32 {
        self.current.as_ref().map_or(0, |c| c.layout)
    }
    #[cfg(test)]
    pub fn has_chart(&self) -> bool {
        if let Some(frame) = &self.current {
            eprintln!(
                "DOCK layout={} pixels={} 16b={} y={}..{}",
                frame.layout, frame.count, frame.sample.depth, frame.low, frame.high
            );
            if std::env::var_os("PV_REQUIRE_HDR").is_some() {
                assert_eq!(frame.layout, 4, "GPU quad did not render");
            }
            assert!(frame.count > 30000 && frame.high > 450 && frame.low < 100);
        }
        self.current.is_some()
    }
    pub fn reset(&mut self) {
        self.epoch += 1;
        self.current = None;
        self.events.clear();
        self.down = 0;
        self.interaction = None;
        self.computing = false;
        self.worker = None;
        self.pan.last = None;
        self.frozen = false;
        self.pos = None;
        self.failed = false;
        self.refresh = None;
        self.next_due = None;
    }
    pub fn invalidate(&mut self) {
        if self.active && !self.frozen {
            self.epoch += 1;
            self.pos = None;
            self.next_due = None;
            self.refresh = Some(Instant::now());
        }
    }
    pub fn receive(&mut self, result: Value) {
        let Some(input) = self.pending.take() else {
            return;
        };
        if self.epoch != input.epoch || !self.active || self.frozen {
            return;
        }
        if !matches!(result, Value::Map(_)) {
            self.fallback = true;
            self.failed = !input.depth;
            self.pos = None;
            return;
        }
        #[cfg(test)]
        calibration::verify_window(&result, input);
        let worker = self.worker.get_or_insert_with(|| Worker::new(self.wake));
        self.computing = worker.tx.try_send((result, input)).is_ok();
        if !self.computing {
            self.worker = None;
            self.pos = None;
        }
    }
    fn poll(&mut self) -> bool {
        if !self.computing {
            return false;
        }
        let rx = &self.worker.as_ref().unwrap().rx;
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => None,
            Ok(r) => r,
        };
        self.computing = false;
        if self.frozen || !self.active {
            return false;
        }
        match result {
            Some(mut data) if data.sample.epoch == self.epoch => {
                if data.layout == 0
                    && data.sample.style[3] > 0
                    && !data.sample.full
                    && let Some(old) = &self.current
                    && old.layout == 0
                    && old.raster == data.raster
                    && old.sample.epoch == self.epoch
                    && (old.sample.time - data.sample.time).abs() < 0.18
                {
                    let alpha = if data.sample.style[3] == 1 { 134 } else { 201 };
                    for (dst, src) in data.image[..3].iter_mut().zip(&old.image) {
                        for (d, s) in dst.iter_mut().zip(src) {
                            if *s > *d {
                                *d += (((*s - *d) as u16 * alpha) >> 8) as u8;
                            }
                        }
                    }
                }
                self.vectors.scale = data.sample.display.vectors.scale;
                self.current = Some(data);
                self.revision += 1;
                self.failed = false;
                true
            }
            None => {
                self.failed = self.fallback;
                self.fallback = true;
                self.pos = None;
                true
            }
            _ => false,
        }
    }
    fn request(&mut self, m: &Mpv, st: &session::Status, display: Display) -> bool {
        if self.pending.is_some() || self.computing || self.frozen {
            return false;
        }
        let [w, h, ..] = st.osd;
        let paused = st.pause || st.eof;
        let high = w * h > 2_300_000 || st.w >= 7000;
        if self.pos == Some(st.time())
            && paused
            && !self.failed
            && !self
                .interaction
                .is_some_and(|t| t.elapsed() < Duration::from_millis(750))
        {
            return false;
        }
        let ms = if self.failed {
            1_800_000
        } else if paused {
            20_000
        } else if self.slow {
            180_000
        } else if high {
            display.period.max(66_667)
        } else {
            display.period
        };
        let now = Instant::now();
        if self.next_due.is_some_and(|t| now < t)
            || self
                .refresh
                .is_some_and(|t| t.elapsed() < Duration::from_millis(85))
        {
            return false;
        }
        let depth = !self.fallback
            && (paused
                || display.precision == 1
                || (display.precision == 0 && !high && w * h < 800000));
        self.pending = Some(Input {
            style: self.style,
            display,
            wide: if self.region == 2 {
                &st.prim
            } else {
                &st.out_prim
            } == "bt.2020",
            crop: match self.region {
                1 => {
                    let [w, h, l, t, r, b] = st.osd;
                    let x = w.saturating_sub(l + r) / 4;
                    let y = h.saturating_sub(t + b) / 4;
                    [w, h, l + x, t + y, r + x, b + y]
                }
                2 => [0; 6],
                _ => st.osd,
            },
            epoch: self.epoch,
            depth,
            time: st.time(),
            full: paused || display.aa == 2,
            gain: [1., 2.8, 0.42][self.gain],
            trc: match if self.region == 2 {
                st.gamma.as_str()
            } else {
                st.out_gamma.as_str()
            } {
                "bt.1886" => "BT.1886",
                "pq" => "PQ",
                "hlg" => "HLG",
                "srgb" => "sRGB",
                "gamma2.2" => "γ2.2",
                "linear" => "Linear",
                _ => "≈2.4",
            },
        });
        // Deadline pacing keeps a late Windows timer tick from slowing every
        // subsequent frame. Skip missed work instead of accumulating jobs.
        let period = Duration::from_micros(ms);
        let base = self.next_due.unwrap_or(now).max(now - period / 3);
        self.next_due = Some(base + period);
        self.pos = Some(st.time());
        m.command(
            REPLY,
            &[
                "screenshot-raw",
                if self.region == 2 { "video" } else { "window" },
                if depth { "rgba64" } else { "rgba" },
            ],
        );
        true
    }
}
impl App {
    pub(crate) fn hdr_area(&self) -> R {
        let v = &self.displays.scopes.view;
        R(
            0,
            displays::tools::HEADER + 42,
            v.w,
            v.h - displays::tools::HEADER - 78,
        )
    }
    pub(crate) fn dock_mouse(&mut self, msg: u32, w: usize) -> bool {
        let area = self.hdr_area();
        let tool = &self.displays.scopes;
        let state = &mut self.session.scopes;
        if tool.view.hit() == ScopeDetails {
            return false;
        }
        if !state.native()
            && let Some((_, ScopeSelect(k))) =
                tool.view.hits.iter().find(|(r, a)| {
                    matches!(a, ScopeSelect(_)) && r.3 > 48 && r.hit(tool.view.mouse)
                })
        {
            if msg == WM_LBUTTONDBLCLK {
                state.select(*k);
                tool.redraw();
                return true;
            }
            if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONUP) && state.pan.extra == 0. {
                return true;
            }
        }
        if !state.native() || state.frozen {
            let pos = tool.view.mouse;
            let plot = if state.native() {
                Some(area)
            } else {
                tool.view.hits.iter().find_map(|(r, a)| {
                    (matches!(a, ScopeSelect(_)) && r.3 > 48 && r.hit(pos)).then_some(*r)
                })
            };
            if state.pan.input(msg, w, tool.hwnd, pos, plot) {
                tool.redraw();
                return true;
            }
            return false;
        }
        if msg == WM_MOUSEMOVE {
            return false;
        }

        let owner = self.displays.scopes.hwnd;
        let mask = match msg {
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP => 1,
            WM_RBUTTONDOWN | WM_RBUTTONDBLCLK | WM_RBUTTONUP => 2,
            WM_MBUTTONDOWN | WM_MBUTTONDBLCLK | WM_MBUTTONUP => 4,
            WM_MOUSEWHEEL => 0,
            WM_CAPTURECHANGED => {
                self.session.scopes.down = 0;
                return false;
            }
            _ => return false,
        };
        let area = self.hdr_area();
        let pos = self.displays.scopes.view.mouse;
        let state = &mut self.session.scopes;
        if state.down == 0 && (!area.hit(pos) || !state.native()) {
            return false;
        }
        if state.frozen {
            return true;
        }
        let up = matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP);
        if mask != 0 {
            if up {
                state.down &= !mask;
            } else {
                state.down |= mask;
            }
        }
        if state.events.len() >= 32 {
            state.events.clear();
        }
        state.events.push_back(Mouse {
            pos,
            down: state.down,
            wheel: if mask == 0 {
                (w >> 16) as i16 as i32
            } else {
                0
            },
        });
        if mask != 0 {
            unsafe {
                if !up {
                    SetCapture(owner);
                } else if state.down == 0 && GetCapture() == owner {
                    ReleaseCapture();
                }
            }
        }
        true
    }
    pub fn scopes_tick(&mut self) -> bool {
        let area = self.hdr_area();
        let video = self.v.picture();
        let s = &mut self.session;
        let v = &self.displays.scopes.view;
        let show = self.displays.scopes.running()
            && area.2 > 0
            && area.3 > 0
            && s.ready
            && s.st.w > 0
            && unsafe { IsIconic(self.win) == 0 };
        let settled = s.settled() && !s.scrubbing && !s.quick.visible();
        let file = if show {
            s.playback_path().map(|p| p.to_owned())
        } else {
            None
        };
        let scope = &mut s.scopes;
        scope.region = self.creator.scope;
        scope.style = [
            self.prefs[prefs::scope_bins],
            self.prefs[prefs::scope_kind],
            self.prefs[prefs::scope_log],
            self.prefs[prefs::persist],
        ];
        scope.wake = self.win as usize;
        if scope.active != show {
            scope.reset();
            scope.active = show;
            scope.invalidate();
        }
        let dirty = scope.poll() | (show && scope.source.update(s.generation, &s.st, file));
        if !show {
            return dirty;
        }
        // Back off readbacks while another decoder is competing for presentation time.
        // A paused inspection always requests the configured precision.
        let slow = !s.st.pause
            && (s.health.constrained()
                || self.prefs[prefs::scrub_load] == 1
                || self.prefs[prefs::scrub_load] == 0
                    && (s.quick.throttled || self.qc.running() && s.st.w >= 3840));
        let changed = scope.slow != slow;
        scope.slow = slow;
        if settled && !s.monitor.probing {
            let mouse = Mouse {
                pos: v.mouse,
                down: scope.down,
                wheel: 0,
            };
            if (scope.native()
                && (scope.mouse != mouse
                    || scope.video_mouse != self.v.mouse
                    || !scope.events.is_empty()))
                || scope.area != area
            {
                scope.interaction = Some(Instant::now());
                scope.area = area;
                scope.mouse = mouse;
                scope.video_mouse = self.v.mouse;
            }
            let display = Display {
                vectors: scope.vectors,
                area,
                video,
                video_mouse: self.v.mouse,
                mouse: scope.events.front().copied().unwrap_or(mouse),
                gain: scope.gain,
                legacy: scope.legacy,
                dpi: (v.scale * 1000.).round() as i32,
                large: self.prefs.flag(prefs::scope_light),
                period: [66_667, 41_667, 33_333][self.prefs[prefs::scope_rate]],
                precision: self.prefs[prefs::scope_quality],
                aa: self.prefs[prefs::scope_aa],
            };
            if scope.request(&s.m, &s.st, display) {
                scope.events.pop_front();
            }
        }
        dirty || changed
    }
}
// Integer weights avoid f32 rounding just below/above a half-code
// boundary. The largest numerator is 65535 * 10000 * 1023.
#[inline]
fn luma_codes([r, g, b]: [u32; 3], wide: bool, depth: bool, levels: usize) -> (usize, usize) {
    let total = if wide {
        2627 * r + 6780 * g + 593 * b
    } else {
        2126 * r + 7152 * g + 722 * b
    };
    let round = |top| {
        let n = total as u64 * top;
        if depth {
            (n + 327675000) / 655350000
        } else {
            (n + 1275000) / 2550000
        }
    };
    let y = round(1023u64) as usize;
    (
        y,
        if levels == 1024 {
            y
        } else {
            round(255u64) as usize
        },
    )
}
fn limits(wide: bool) -> (f32, f32) {
    if wide {
        (0.2627, 0.0593)
    } else {
        (0.2126, 0.0722)
    }
}
fn signal([r, g, b]: [f32; 3], wide: bool) -> (f32, f32, f32) {
    let (kr, kb) = limits(wide);
    let y = kr * r + (1. - kr - kb) * g + kb * b;
    (y, (b - y) / (2. * (1. - kb)), (r - y) / (2. * (1. - kr)))
}
fn vector(cb: f32, cr: f32, config: Vectors) -> (f32, f32) {
    (0.5 + config.diameter() * cb, 0.5 - config.diameter() * cr)
}
fn index(p: f32, n: usize) -> usize {
    (p.clamp(0., 1.) * (n - 1) as f32).round() as usize
}
// Codes include both endpoints. Use the same nearest-pixel rule for
// density rows, graticules and the bin under the cursor.
fn code_pixel(value: usize, levels: usize, pixels: usize) -> usize {
    (value * (pixels - 1) + (levels - 1) / 2) / (levels - 1)
}
fn wave_tick(j: usize, divisions: usize, height: usize) -> (usize, usize) {
    let code = ((divisions - j) * 1024 / divisions).min(1023);
    (code, code_pixel(1023 - code, 1024, height))
}
fn histogram_tick(j: usize, divisions: usize, levels: usize, width: usize) -> (usize, usize) {
    let code = code_pixel(j, divisions + 1, levels);
    (code, code_pixel(code, levels, width))
}
fn target_pixel(primary: [f32; 3], wide: bool, side: usize, config: Vectors) -> (i32, i32) {
    let amplitude = if config.full_targets { 1. } else { 0.75 };
    let (_, cb, cr) = signal(primary.map(|v| v * amplitude), wide);
    let (u, v) = vector(cb, cr, config);
    (index(u, side) as i32, index(v, side) as i32)
}
// Match the single view even when the operator freezes a quad and enlarges it.
fn raster(area: R, dpi: i32) -> (usize, usize) {
    let h = area.3 + 78;
    let footer = if h >= 325 { 65 } else { 34 };
    let px = |n: i32| (n as f32 * dpi as f32 / 1000.).round() as usize;
    (
        px(area.2 - 70).clamp(180, 2560),
        px(h - footer - 132).clamp(96, 1440),
    )
}
// A sample occupies its horizontal extent in the source. Split sub-bin energy
// vertically; never blur a near-black trace into adjacent code values.
#[inline]
fn deposit(bin: &mut [f32], (w, h): (usize, usize), x: usize, end: usize, value: f32) {
    let pos = (1. - value.clamp(0., 1.)) * (h - 1) as f32;
    let y = pos as usize;
    let d = pos - y as f32;
    for u in x..end.max(x + 1) {
        bin[y * w + u] += 1. - d;
        if d > 0. && y + 1 < h {
            bin[(y + 1) * w + u] += d;
        }
    }
}
fn analyze(shot: Value, mut sample: Input, renderer: &mut Option<Gpu>) -> Option<Chart> {
    let n = |key| usize::try_from(shot.get(key)?.int()?).ok();
    let (w, h, stride) = (n("w")?, n("h")?, n("stride")?);
    let step = if sample.depth { 8 } else { 4 };
    let Value::Bytes(bytes) = shot.get("data")? else {
        return None;
    };
    if shot.get("format")?.string()? != if sample.depth { "rgba64" } else { "rgba" }
        || w == 0
        || h == 0
        || w > 16384
        || h > 16384
        || stride < w * step
        || bytes.len() < stride.checked_mul(h)?
    {
        return None;
    }
    let [ow, oh, l, t, r, b] = sample.crop;
    let (l, t, r, b) = if (w, h) == (ow, oh) && l + r < w && t + b < h {
        (l, t, w - r, h - b)
    } else {
        (0, 0, w, h)
    };
    let mut gpu = None;
    if !sample.display.legacy
        && sample.display.area.2 >= 240
        && sample.display.area.3 >= 120
        && let Some(engine) = renderer.as_mut()
    {
        gpu = engine.draw(
            &bytes[t * stride + l * step..],
            [r - l, b - t, stride],
            &mut sample,
        );
        if gpu.is_none() {
            *renderer = None;
        }
    }
    let native = gpu.is_some();
    let mut images = std::array::from_fn(|_| Vec::new());
    let raster = raster(sample.display.area, sample.display.dpi);
    let (pw, ph) = raster;
    let mut wave = vec![0f32; if native { 0 } else { pw * ph }];
    let mut parade = vec![0f32; wave.len()];
    let mut vectors = vec![0u32; if native { 0 } else { V * V }];
    let levels = if sample.style[0] == 1 || !sample.depth {
        256
    } else {
        1024
    };
    let mut bins = vec![[0u32; 4]; if native { 0 } else { levels }];
    let mut low = 1023;
    let mut high = 0;
    let mut count = 0;
    let skip = if sample.full {
        1
    } else {
        crate::oxi::adaptive_factor((r - l) as u32, (b - t) as u32, 550000)
    }
    .max(1);
    let mut exposure = (!native).then(|| Exposure::new(r - l, b - t, skip));
    if !native || cfg!(test) {
        for y in (t..b).step_by(skip) {
            let row = &bytes[y * stride..y * stride + w * step];
            for x in (l..r).step_by(skip) {
                let p = &row[x * step..];
                let raw = [0, 1, 2].map(|k| {
                    if sample.depth {
                        u32::from(u16::from_le_bytes([p[2 * k], p[2 * k + 1]]))
                    } else {
                        u32::from(p[k])
                    }
                });
                let max = if sample.depth { 65535 } else { 255 };
                let rgb = raw.map(|v| v as f32 / max as f32);
                let (lum, cb, cr) = signal(rgb, sample.wide);
                let (code, y_bin) = luma_codes(raw, sample.wide, sample.depth, levels);
                low = low.min(code);
                high = high.max(code);
                count += 1;
                if native {
                    continue;
                }
                if let Some(e) = exposure.as_mut() {
                    let k = zone(code);
                    e.count[k] += 1;
                    let (mw, mh) = e.size;
                    let (col, row) = ((x - l) * mw / (r - l), (y - t) * mh / (b - t));
                    let j = (row * mw + col) * 4;
                    if e.map[j + 3] == 0 {
                        e.map[j..j + 4].copy_from_slice(&(0xff000000 | ZONES[k].1).to_le_bytes());
                    }
                }
                let u = (x - l) * pw / (r - l);
                let end = (x + skip - l).min(r - l) * pw / (r - l);
                deposit(&mut wave, raster, u, end, lum);
                for k in 0..3 {
                    deposit(
                        &mut parade,
                        raster,
                        (k * pw + u) / 3,
                        (k * pw + end) / 3,
                        rgb[k],
                    );
                    let bin = (raw[k] * (levels as u32 - 1) + max / 2) / max;
                    bins[bin as usize][k] += 1;
                }
                bins[y_bin][3] += 1;
                let (a, d) = vector(cb, cr, sample.display.vectors);
                vectors[index(d, V) * V + index(a, V)] += 1;
            }
        }
    }
    let mut layout = 0;
    if let Some((pixels, n)) = gpu {
        images[0] = pixels;
        layout = n;
    } else {
        images = backgrounds().clone();
        let mut grid = (BASE | 0xff000000).to_le_bytes().repeat(pw * ph);
        let rows: [usize; 9] = std::array::from_fn(|j| wave_tick(j, 8, ph).1);
        crate::oxi::draw_grid(
            &mut grid,
            pw as u32,
            ph as u32,
            1,
            &rows,
            [155, 135, 115, 73],
        );
        images[0] = grid.clone();
        images[1] = grid;
        for x in [pw / 3, 2 * pw / 3] {
            for y in 0..ph {
                crate::oxi::blend_pixel(&mut images[1], (y * pw + x) * 4, [169, 153, 136, 80]);
            }
        }
        let density = (ph as f32 * sample.gain / (b - t).div_ceil(skip) as f32).clamp(0.1, 4.);
        for (i, bin) in [wave, parade].into_iter().enumerate() {
            let norm = if i == 0 {
                density * 1.45
            } else {
                density * 0.75
            };
            for (j, v) in bin.into_iter().enumerate().filter(|(_, n)| *n > 0.) {
                let col = if i == 0 {
                    0xe0f2f8
                } else {
                    RGB[((j % pw + 1) * 3 - 1) / pw]
                };
                let power = (v * norm).ln_1p();
                glow(&mut images[i], j, col, power / (power + 1.15));
            }
        }
        {
            let bin = &vectors;
            let (width, height) = (V, V);
            let mut buf = vec![0f32; width * height];
            let kernel: &[f32] = &[1., 0.74, 0.32, 0.08, 0.012];
            let radius = kernel.len() - 1;
            for (j, &hits) in bin.iter().enumerate().filter(|(_, n)| **n > 0) {
                let x = j % width;
                for dx in x.saturating_sub(radius)..=(x + radius).min(width - 1) {
                    buf[j - x + dx] += hits as f32 * kernel[dx.abs_diff(x)];
                }
            }
            let norm = (width * height) as f32 * sample.gain / count.max(1) as f32;
            for j in 0..buf.len() {
                let (x, y) = (j % width, j / width);
                let mut power = 0.;
                for a in y.saturating_sub(radius)..=(y + radius).min(height - 1) {
                    power += buf[a * width + x] * kernel[a.abs_diff(y)];
                }
                if power == 0. {
                    continue;
                }
                let col = vector_tint(x, y, sample.wide, sample.display.vectors);
                let energy = (power * norm).ln_1p();
                glow(&mut images[2], j, col, (energy / (energy + 1.3)).min(1.));
            }
        }
        images[3] = histogram_plot(&bins, raster, sample.style);
    }
    Some(Chart {
        exposure,
        bins,
        layout,
        #[cfg(test)]
        frame: if std::env::var_os("PV_DEMO").is_some() {
            let mut bgra = Vec::with_capacity(w * h * 4);
            let q = step / 4;
            for y in 0..h {
                for x in 0..w {
                    let p = &bytes[y * stride + x * step..];
                    bgra.extend([p[q * 3 - 1], p[q * 2 - 1], p[q - 1], 255]);
                }
            }
            Some((w as i32, h as i32, bgra))
        } else {
            None
        },
        image: images,
        raster,
        low,
        high,
        sample,
        count,
    })
}
#[test]
fn neutral_ramp_preserves_every_code_and_achromatic_center() {
    for code in 0..1024 {
        let value = ((code as f32 / 1023.) * 65535.).round() / 65535.;
        for wide in [false, true] {
            let (y, cb, cr) = signal([value; 3], wide);
            assert_eq!(index(y, 1024), code);
            assert!(cb.abs() < 1e-6 && cr.abs() < 1e-6);
        }
        let mut rows = [0.; 1024];
        deposit(&mut rows, (1, 1024), 0, 1, value);
        assert!(rows[1023 - code] > 0.99);
    }
}

#[test]
fn physical_plot_and_trace() {
    assert_eq!(raster(R(0, 42, 1100, 632), 1000), (1030, 513));
    assert_eq!(raster(R(0, 42, 1100, 632), 2000), (2060, 1026));
    let mut grid = vec![0.; 8 * 1024];
    deposit(&mut grid, (8, 1024), 2, 5, 0.5);
    assert_eq!(grid.iter().sum::<f32>(), 3.);
    assert_eq!(grid.iter().filter(|v| **v > 0.).count(), 6);
}
fn vector_tint(x: usize, y: usize, wide: bool, config: Vectors) -> u32 {
    let (kr, kb) = limits(wide);
    let u = (x as f32 / (V - 1) as f32 - 0.5) / config.diameter();
    let v = (0.5 - y as f32 / (V - 1) as f32) / config.diameter();
    let r = 2. * v * (1. - kr);
    let b = 2. * u * (1. - kb);
    let g = -(kr * r + kb * b) / (1. - kr - kb);
    let max = r.max(g).max(b);
    [r, g, b].into_iter().fold(0, |color, t| {
        (color << 8) | ((1. + 1.35 * (t - max)).clamp(0.32, 1.) * 255.) as u32
    })
}
// Map discrete counts into a display density before applying the vertical
// scale. Normalization at each sample handles the black/white endpoints.
// Leave the actual bins untouched for the cursor, clipping and QC.
fn histogram_curve(bins: &[[u32; 4]], channel: usize, width: usize, log: bool) -> Vec<f32> {
    let sigma = if bins.len() > 256 { 2.45f32 } else { 0.86 };
    let radius = (sigma * 3.).ceil() as usize;
    let density: Vec<_> = (0..bins.len())
        .map(|x| {
            let mut sum = 0.;
            let mut mass = 0.;
            let lo = x.saturating_sub(radius);
            for (i, cell) in bins.iter().enumerate().take(x + radius + 1).skip(lo) {
                let dx = x.abs_diff(i) as f32 / sigma;
                let w = (-0.5 * dx * dx).exp();
                sum += cell[channel] as f32 * w;
                mass += w;
            }
            let y = sum / mass;
            if log { y.ln_1p() } else { y }
        })
        .collect();
    // Interpolate between adjacent density samples, never extrapolate through
    // a gap or overshoot the envelope with an unconstrained cubic.
    (0..width)
        .map(|x| {
            let p = x as f32 * (density.len() - 1) as f32 / (width - 1) as f32;
            let i = p.floor() as usize;
            density[i] + (density[(i + 1).min(density.len() - 1)] - density[i]) * p.fract()
        })
        .collect()
}

fn histogram_plot(bins: &[[u32; 4]], size: (usize, usize), style: [usize; 4]) -> Vec<u8> {
    let (w, h) = size;
    let split = style[1] == 1;
    let mono = style[1] == 2;
    let channels = if mono { 3..4 } else { 0..3 };
    let paths: Vec<_> = channels
        .map(|k| histogram_curve(bins, k, w, style[2] == 0))
        .collect();
    let peak = paths
        .iter()
        .flatten()
        .copied()
        .fold(0f32, f32::max)
        .max(0.0001);
    let mut buf = 0xff000000u32.to_le_bytes().repeat(w * h);
    for (k, path) in paths.iter().enumerate() {
        let (top, base) = if split {
            (h * k / 3, h * (k + 1) / 3)
        } else {
            (0, h)
        };
        let color = if mono { 0xe1edff } else { RGB[k] };
        let height = |x: usize| (base - 1) as f32 - path[x] / peak * (base - 1 - top) as f32;
        for x in 0..w {
            let y = height(x);
            let prev = height(x.saturating_sub(1));
            let next = height((x + 1).min(w - 1));
            let start = (y + y.min(prev).min(next)) * 0.5;
            let end = (y + y.max(prev).max(next)) * 0.5;
            for row in (start as usize).saturating_sub(1).max(top)..base {
                let dist = (start - row as f32).max(row as f32 - end).max(0.);
                let coverage = (1.38 - dist).clamp(0., 1.);
                let fill = if row as f32 >= y { 0.21 } else { 0. };
                glow(
                    &mut buf,
                    row * w + x,
                    color,
                    fill + (0.91 - fill) * coverage,
                );
            }
        }
    }
    buf
}

#[test]
fn histogram_fills_eight_bit_comb_without_inventing_distant_signal() {
    let mut bins = vec![[0; 4]; 1024];
    for i in (128..384).step_by(4) {
        bins[i][0] = 100;
    }
    for width in [224, 480, 1024, 1973] {
        for log in [false, true] {
            let curve = histogram_curve(&bins, 0, width, log);
            let plateau = &curve[width / 6..width / 3];
            let min = plateau.iter().copied().fold(f32::INFINITY, f32::min);
            let max = plateau.iter().copied().fold(0f32, f32::max);
            assert!(min > 0. && max / min < 1.01);
            assert_eq!(curve[width / 2], 0.);
            assert_eq!(bins[129][0], 0);
        }
    }
}
fn backgrounds() -> &'static [Vec<u8>; 4] {
    static GRID_IMAGES: std::sync::OnceLock<[Vec<u8>; 4]> = std::sync::OnceLock::new();
    GRID_IMAGES.get_or_init(|| {
        let mut vector = (BASE | 0xff000000).to_le_bytes().repeat(V * V);
        let center = (V - 1) as f32 * 0.5;
        for j in 0..V * V {
            let (x, y) = ((j % V) as f32 - center, (j / V) as f32 - center);
            let r = x.hypot(y);
            let angle = y.atan2(x).to_degrees() + 180.;
            let radius = center * 0.88;
            let distance = |n: f32| ((angle + n / 2.).rem_euclid(n) - n / 2.).abs();
            let tick = if distance(30.) < 0.44 {
                10.
            } else if distance(5.) < 0.30 {
                4.
            } else {
                0.
            };
            let intensity = if (r - radius).abs() < 1.2 || (r < radius + tick && r >= radius) {
                188
            } else if r < radius && (x.abs() < 0.92 || y.abs() < 0.92) {
                112
            } else {
                0
            };
            if intensity != 0 {
                crate::oxi::blend_pixel(&mut vector, 4 * j, [153, 139, 125, intensity]);
            }
        }
        [Vec::new(), Vec::new(), vector, Vec::new()]
    })
}
fn glow(buf: &mut [u8], i: usize, color: u32, a: f32) {
    for (v, c) in buf[4 * i..4 * i + 3].iter_mut().zip(color.to_le_bytes()) {
        *v = (*v).max((a * c as f32) as u8);
    }
}

#[derive(Default)]
struct ZoomPan {
    zone: Option<R>,
    extra: f32,
    x: f32,
    y: f32,
    last: Option<(i32, i32)>,
}
impl ZoomPan {
    fn bounds(&self, r: R) -> R {
        if self.zone != Some(r) {
            return r;
        }
        R(
            r.0 - self.x.round() as i32,
            r.1 - self.y.round() as i32,
            (r.2 as f32 * (1. + self.extra)).round() as i32,
            (r.3 as f32 * (1. + self.extra)).round() as i32,
        )
    }
    fn input(&mut self, msg: u32, w: usize, win: HWND, p: (i32, i32), zone: Option<R>) -> bool {
        if msg == WM_CAPTURECHANGED {
            self.last = None;
            return false;
        }
        if matches!(msg, WM_LBUTTONUP | WM_MBUTTONUP) && self.last.take().is_some() {
            unsafe {
                ReleaseCapture();
            }
            return true;
        }
        let Some(r) = (if self.last.is_some() {
            self.zone
        } else {
            zone.filter(|r| r.hit(p))
        }) else {
            return false;
        };
        match msg {
            WM_LBUTTONDBLCLK | WM_MBUTTONDBLCLK => *self = Self::default(),
            WM_MOUSEWHEEL => {
                if self.zone != Some(r) {
                    *self = Self {
                        zone: Some(r),
                        ..Default::default()
                    };
                }
                let old = 1. + self.extra;
                self.extra = (old * 1.2f32.powf((w >> 16) as i16 as f32 / 120.) - 1.).clamp(0., 7.);
                let factor = (self.extra + 1.) / old - 1.;
                self.x += (self.x + (p.0 - r.0) as f32) * factor;
                self.y += (self.y + (p.1 - r.1) as f32) * factor;
            }
            WM_LBUTTONDOWN | WM_MBUTTONDOWN if self.zone == Some(r) && self.extra > 0. => {
                self.last = Some(p);
                unsafe {
                    SetCapture(win);
                }
            }
            WM_MOUSEMOVE if self.last.is_some() => {
                let prev = self.last.replace(p).unwrap();
                self.x -= (p.0 - prev.0) as f32;
                self.y -= (p.1 - prev.1) as f32;
            }
            _ => return false,
        }
        self.x = self.x.clamp(0., r.2.max(0) as f32 * self.extra);
        self.y = self.y.clamp(0., r.3.max(0) as f32 * self.extra);
        true
    }
}
const TITLES: [&str; 4] = ["亮度波形", "RGB 分量", "矢量图", "直方图"];
impl View {
    pub fn scope_dock(&mut self, c: &Canvas, s: &Session, area: R) {
        let R(x, y, w, h) = area;
        let state = &s.scopes;
        c.rect(area, c.p.floor);
        let native = state.native();
        let narrow = w < 396;
        let r = if narrow {
            R(x + 4, y + 7, 88, 28)
        } else {
            R(x + 12, y + 7, 100, 28)
        };
        let col = self.button(c, r, ScopeEngine, state.legacy);
        c.text(
            r,
            if native { "HDRScopes" } else { "基础视图" },
            12,
            col,
            true,
        );
        if w >= 240 {
            let compact = narrow;
            let r = if narrow {
                R(x + 96, y + 7, 48, 28)
            } else {
                R(x + 118, y + 7, 92, 28)
            };
            let col = self.button(c, r, ScopeTarget, state.vectors.full_targets);
            let label = state.vectors.label();
            let title = if compact {
                label.to_owned()
            } else {
                format!("{} {label}", locale::tr("靶框"))
            };
            c.text(r, &title, 12, col, true);
        }
        if w >= 612 {
            c.text(
                R(x + 222, y + 8, w - 406, 28),
                "滚轮缩放 · 双击放大 · 双击中键复位",
                12,
                c.p.dim,
                false,
            );
        }
        let status = if !s.ready {
            "无信号"
        } else if state.failed {
            "回读失败"
        } else if state.frozen {
            "已冻结"
        } else if state.slow {
            "降频"
        } else if s.st.pause {
            "暂停"
        } else {
            "实时"
        };
        if w >= 300 {
            let r = if narrow {
                R(x + w - 148, y + 7, 60, 28)
            } else {
                R(x + w - 176, y + 7, 80, 28)
            };
            let col = self.button(c, r, ScopeGain, state.gain != 0);
            c.text(
                r,
                if narrow {
                    ["1×", "2.8×", "0.42×"][state.gain]
                } else {
                    ["亮度  1×", "亮度  2.8×", "亮度  0.42×"][state.gain]
                },
                12,
                col,
                true,
            );
        }
        let hold = R(x + w - 84, y + 7, 70, 28);
        let col = self.button(c, hold, ScopeHold, state.frozen);
        c.circle(
            hold.0 + 9,
            hold.1 + 14,
            3,
            if state.slow || state.frozen {
                0xffab32
            } else {
                c.p.mint
            },
        );
        c.text(R(hold.0 + 16, hold.1, 52, 28), status, 12, col, true);

        if native && let Some(data) = &state.current {
            let (pw, ph) = data.sample.display.pixels();
            c.rect(R(x, y + 42, w, h - 78), 0x191919);
            let plot = R(x, y + 42, w, h - 78);
            c.with_clip(plot, || {
                c.bitmap(state.pan.bounds(plot), pw, ph, &data.image[0])
            });
            self.signal_footer(c, s, area, R(x + 7, y + h - 34, w - 123, 32));
            c.mono(
                R(x + w - 112, y + h - 36, 109, 36),
                &s.st.tc_label(data.sample.time),
                12,
                c.p.ink,
                true,
            );
            return;
        }
        let compact = w < 374 || h < 392;
        let single = if compact {
            state.single.max(1)
        } else {
            state.single
        };
        let n = if compact { 5 } else { 6 };
        let tab = (w - 24) / n;
        let bar = R(x + 12, y + 45, tab * n, 30);
        c.round(bar, 9, c.p.hot);
        for j in 0..n {
            let k = j as usize + usize::from(compact);
            let r = R(bar.0 + j * tab + 2, bar.1 + 2, tab - 4, 26);
            let selected = k == single;
            self.hits.push((r, ScopeSelect(k)));
            if selected || r.hit(self.mouse) {
                c.round(r, 8, if selected { c.p.bar } else { c.p.active });
            }
            let title = ["四分屏", "波形", "分量", "矢量", "直方图", "假色"][k];
            c.text(
                r,
                title,
                12,
                if selected { c.p.accent } else { c.p.dim },
                true,
            );
        }
        let footer = if h >= 325 { 65 } else { 34 };
        let a = R(x + 12, y + 85, w - 24, h - footer - 85);
        if single == 5 {
            c.round(a, 4, BASE);
            c.text(
                R(a.0 + 10, a.1, a.2 - 132, 27),
                "输出亮度码值",
                -12,
                0xdee6ed,
                false,
            );
            c.mono(
                R(a.0 + a.2 - 120, a.1, 112, 27),
                "Y′ 0 – 1023",
                12,
                SCALE,
                true,
            );
            if let Some(data) = &state.current
                && let Some(e) = &data.exposure
            {
                e.draw(c, a, data.count);
            }
        }
        for (k, title) in TITLES.iter().enumerate() {
            if single != 0 && single != k + 1 {
                continue;
            }
            let r = if single != 0 {
                a
            } else {
                let (cw, ch) = ((a.2 - 8) / 2, (a.3 - 8) / 2);
                R(
                    a.0 + k as i32 % 2 * (cw + 8),
                    a.1 + k as i32 / 2 * (ch + 8),
                    cw,
                    ch,
                )
            };
            self.hits
                .push((r, ScopeSelect(if single == 0 { k + 1 } else { 0 })));
            c.round(r, 4, BASE);
            c.text(R(r.0 + 10, r.1, r.2 - 63, 28), title, -12, 0xdee6ed, false);
            c.mono(
                R(r.0 + r.2 - 51, r.1, 46, 28),
                match k {
                    0 => "Y′",
                    1 => "RGB",
                    2 => state.vectors.label(),
                    _ if state.style[2] != 0 => "LIN",
                    _ => "LOG",
                },
                12,
                0x91a9b9,
                true,
            );
            if let Some(data) = &state.current {
                c.with_clip(R(r.0, r.1 + 27, r.2, (r.3 - 27).max(1)), || {
                    paint_plot(c, data, k, state.pan.bounds(r), self.mouse)
                });
            } else {
                c.text(
                    R(r.0, r.1 + 10, r.2, r.3 - 16),
                    if state.failed {
                        "回读不可用"
                    } else if s.ready {
                        "采集中…"
                    } else {
                        "—"
                    },
                    13,
                    0x95a9b8,
                    true,
                );
            }
        }
        let f = y + h - footer;
        self.signal_footer(c, s, area, R(x + 8, f + 3, w - 98, 28));
        self.hits.push((R(x + w - 88, f + 3, 78, 28), Color));
        c.text(
            R(x + w - 86, f + 3, 74, 28),
            "色彩设置 ›",
            12,
            c.p.accent,
            true,
        );
        if footer > 35 {
            if let Some(data) = &state.current {
                let stats = format!(
                    "Y′  {} – {}    ·    {}k px",
                    data.low,
                    data.high,
                    data.count / 1000
                );
                c.mono(R(x + 16, f + 30, w - 141, 26), &stats, 12, c.p.ink, false);
                c.mono(
                    R(x + w - 124, f + 30, 116, 26),
                    &s.st.tc_label(data.sample.time),
                    12,
                    c.p.dim,
                    true,
                );
            } else {
                c.text(
                    R(x + 16, f + 30, w - 32, 26),
                    "F9  开关面板     双击图表放大",
                    12,
                    c.p.dim,
                    false,
                );
            }
        }
    }
}
fn paint_plot(c: &Canvas, data: &Chart, k: usize, R(x, y, w, h): R, mouse: (i32, i32)) {
    if h < 66 || w < 90 || (k == 3 && data.bins.len() < 2) {
        return;
    }
    if k == 2 {
        let side = (h - 39).min(w - 20);
        let r = R(x + (w - side) / 2, y + 26 + (h - 32 - side) / 2, side, side);
        c.bitmap(r, V as i32, V as i32, &data.image[k]);
        let radius = side as f32 * 0.44;
        let (mx, my) = r.mid();
        c.stroke(
            &[
                (mx, my),
                (mx - (radius * 0.46) as i32, my - (radius * 0.89) as i32),
            ],
            1.,
            0x596e82,
        );
        for (rgb, label) in [
            ([1., 0., 0.], "R"),
            ([0., 1., 0.], "G"),
            ([0., 0., 1.], "B"),
            ([0., 1., 1.], "Cy"),
            ([1., 0., 1.], "Mg"),
            ([1., 1., 0.], "Yl"),
        ] {
            let col = 0x93a7bc;
            let (u, v) = target_pixel(
                rgb,
                data.sample.wide,
                side as usize,
                data.sample.display.vectors,
            );
            let px = r.0 + u;
            let py = r.1 + v;
            let d = if side >= 240 { 6 } else { 4 };
            for a in [-1, 1] {
                for b in [-1, 1] {
                    c.stroke(
                        &[
                            (px + a * d / 2, py + b * d),
                            (px + a * d, py + b * d),
                            (px + a * d, py + b * d / 2),
                        ],
                        1.,
                        col,
                    );
                }
            }
            if side >= 122 {
                c.mono(
                    R(
                        px - 11
                            + if (px < mx && u >= 24) || u + 24 >= side {
                                -13
                            } else {
                                13
                            },
                        py - 9,
                        22,
                        18,
                    ),
                    label,
                    10,
                    col,
                    true,
                );
            }
        }
    } else {
        let r = if k == 3 {
            R(x + 12, y + 47, w - 24, h - 58)
        } else {
            R(x + 36, y + 32, w - 46, h - 47)
        };
        let (rw, rh) = data.raster;
        c.bitmap(r, rw as i32, rh as i32, &data.image[k]);
        if k != 3 {
            let divisions = if r.3 >= 250 {
                8
            } else if r.3 >= 100 {
                4
            } else {
                2
            };
            for j in 0..=divisions {
                let (value, row) = wave_tick(j, divisions, r.3 as usize);
                let yy = r.1 + row as i32;
                c.mono(
                    R(x + 1, yy - 9, 32, 18),
                    &value.to_string(),
                    10,
                    SCALE,
                    true,
                );
            }
        } else {
            let levels = data.bins.len();
            let divisions = if w >= 450 { 10 } else { 4 };
            for j in 0..=divisions {
                let (value, col) = histogram_tick(j, divisions, levels, r.2 as usize);
                let xx = r.0 + col as i32;
                c.stroke(&[(xx, r.1), (xx, r.1 + r.3 - 1)], 1., 0x2e3741);
                let left = (xx - 16).clamp(x + 2, x + w - 34);
                c.mono(
                    R(left, r.1 - 19, 32, 18),
                    &value.to_string(),
                    10,
                    SCALE,
                    true,
                );
                if j < divisions && w >= 260 {
                    for n in 1..5 {
                        let tick = r.0
                            + histogram_tick(j * 5 + n, divisions * 5, levels, r.2 as usize).1
                                as i32;
                        c.rect(R(tick, r.1, 1, 4), 0x374451);
                    }
                }
            }
            if r.hit(mouse) && levels > 0 {
                let bin = code_pixel((mouse.0 - r.0) as usize, r.2 as usize, levels);
                let b = data.bins[bin];
                let pct = |b: u32| b as f32 * 100. / data.count.max(1) as f32;
                let info = if w >= 345 {
                    format!(
                        "{}  R {} G {} B {}   Y {} · {:.2}%",
                        bin,
                        b[0],
                        b[1],
                        b[2],
                        b[3],
                        pct(b[3])
                    )
                } else {
                    format!("{}  Y {} · {:.2}%", bin, b[3], pct(b[3]))
                };
                c.stroke(&[(mouse.0, r.1), (mouse.0, r.1 + r.3)], 1., 0xe5f1ff);
                c.rect(R(r.0, r.1, r.2, 35), 0x19202c);
                c.mono(R(r.0, r.1, r.2, 17), &info, 12, 0xf3f6ff, true);
                c.mono(
                    R(r.0, r.1 + 17, r.2, 17),
                    &format!(
                        "Y 0  {:.2}%    MAX  {:.2}%",
                        pct(data.bins[0][3]),
                        pct(data.bins[levels - 1][3])
                    ),
                    11,
                    0xaacbff,
                    true,
                );
            }
        }
    }
}

#[cfg(test)]
proptest::proptest! {
    #[test]
    fn waveform_preserves_trace_density_and_tracks_dpi(w in 240i32..3840,h in 200i32..2000,dpi in 1000i32..3000,level in -0.5f32..1.5,span in 1usize..33){
        let area=R(0,0,w,h);
        let (a,b)=raster(area,dpi);
        let (x,y)=raster(area,dpi+1);
        proptest::prop_assert!((180..=2560).contains(&a)&&(96..=1440).contains(&b));
        proptest::prop_assert!(x>=a&&y>=b);
        let mut bins=vec![0.;span*32];
        deposit(&mut bins,(span,32),0,span,level);
        proptest::prop_assert!((bins.iter().sum::<f32>()-span as f32).abs()<0.0001);
    }
}

#[cfg(test)]
proptest::proptest! {
    #[test]
    fn zoom_covers_plot_without_moving_header(w in 200i32..3000,h in 120i32..2000,x in 0i32..2000,y in 0i32..1500,steps in 1usize..20){
        let mut pan=ZoomPan::default();let r=R(12,90,w,h);
        let p=(12+x%w,90+y%h);
        for _ in 0..steps{assert!(pan.input(WM_MOUSEWHEEL,120<<16,null_mut(),p,Some(r)));}
        let z=pan.bounds(r);
        proptest::prop_assert!(z.0<=r.0&&z.1<=r.1&&z.0+z.2>=r.0+w-1&&z.1+z.3>=r.1+h-1);
        pan.input(WM_LBUTTONDBLCLK,0,null_mut(),p,Some(r));proptest::prop_assert_eq!(pan.bounds(r),r);
    }
}

#[cfg(test)]
mod calibration;
