//! Passive video scopes. Only read A's composited video when the dock is visible.
//! One in-flight request, no frame queue, no work on the audio/video threads.
use super::*;
mod hdr;
use hdr::{Display, Gpu, Mouse};
use pvplayer::mpv::Mpv;
use std::sync::mpsc;
const W: usize = 480;
const H: usize = 288;
const V: usize = 400;
const RGB: [u32; 3] = [0xff706c, 0x60ec9d, 0x67acff];
const BASE: u32 = 0x10151c;
pub const REPLY: u64 = 717_000_005;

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
struct Chart {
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
        self.pan = Default::default();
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
            wide: st.out_prim == "bt.2020",
            crop: st.osd,
            epoch: self.epoch,
            depth,
            time: st.time(),
            full: paused,
            gain: [1., 2.8, 0.42][self.gain],
            trc: match st.out_gamma.as_str() {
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
                "window",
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
        let video = self.v.viewport();
        let s = &mut self.session;
        let v = &self.displays.scopes.view;
        let show = self.displays.scopes.running()
            && area.2 > 0
            && area.3 > 0
            && s.ready
            && s.st.w > 0
            && unsafe { IsIconic(self.win) == 0 };
        let settled = s.settled() && !s.scrubbing;
        let scope = &mut s.scopes;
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
        let dirty = scope.poll();
        if !show {
            return dirty;
        }
        let slow = !s.st.pause && s.health.constrained();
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
fn vector(cb: f32, cr: f32) -> (f32, f32) {
    (0.5 + 0.88 * cb, 0.5 - 0.88 * cr)
}
fn index(p: f32, n: usize) -> usize {
    (p.clamp(0., 1.) * (n - 1) as f32).round() as usize
}
// Match the *single* view even when the operator freezes a quad and enlarges it.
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
fn analyze(shot: Value, sample: Input, renderer: &mut Option<Gpu>) -> Option<Chart> {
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
            sample,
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
    if !native || cfg!(test) {
        for y in (t..b).step_by(skip) {
            let row = &bytes[y * stride..y * stride + w * step];
            for x in (l..r).step_by(skip) {
                let p = &row[x * step..];
                let rgb = [0, 1, 2].map(|k| {
                    if sample.depth {
                        u16::from_le_bytes([p[2 * k], p[2 * k + 1]]) as f32 / 65535.
                    } else {
                        p[k] as f32 / 255.
                    }
                });
                let (lum, cb, cr) = signal(rgb, sample.wide);
                let code = index(lum, 1024);
                low = low.min(code);
                high = high.max(code);
                count += 1;
                if native {
                    continue;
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
                    bins[index(rgb[k], levels)][k] += 1;
                }
                bins[index(lum, levels)][3] += 1;
                let (a, d) = vector(cb, cr);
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
        crate::oxi::draw_grid(&mut grid, pw as u32, ph as u32, 12, 8, [140, 122, 102, 48]);
        crate::oxi::draw_grid(&mut grid, pw as u32, ph as u32, 6, 4, [169, 153, 136, 70]);
        images[0] = grid.clone();
        images[1] = grid;
        let density = (ph as f32 * sample.gain / (b - t).div_ceil(skip) as f32).clamp(0.1, 4.);
        for (i, bin) in [wave, parade].into_iter().enumerate() {
            let norm = if i == 0 {
                density * 1.45
            } else {
                density * 0.75
            };
            for (j, v) in bin.into_iter().enumerate().filter(|(_, n)| *n > 0.) {
                let col = if i == 0 {
                    0xc0f4ff
                } else {
                    RGB[(j % pw * 3) / pw]
                };
                let power = (v * norm).ln_1p();
                glow(&mut images[i], j, col, power / (power + 1.15));
            }
        }
        {
            let bin = &vectors;
            let (width, height) = (V, V);
            let mut buf = vec![0f32; width * height];
            let kernel: &[f32] = &[1., 0.84, 0.57, 0.33, 0.16, 0.065, 0.021, 0.005];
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
                let col = vector_tint(x, y, sample.wide);
                let energy = (power * norm).ln_1p();
                glow(&mut images[2], j, col, (energy / (energy + 1.3)).min(1.));
            }
        }
        let split = sample.style[1] == 1;
        let mono = sample.style[1] == 2;
        let chan = if mono { 3..4 } else { 0..3 };
        let scale = |v: f32| if sample.style[2] == 0 { v.ln_1p() } else { v };
        let max = scale(
            bins.iter()
                .map(|b| b[chan.clone()].iter().max().copied().unwrap_or(0))
                .max()? as f32,
        )
        .max(1.);
        let band = if split { H / 3 } else { H };
        for k in chan {
            let base = if split { (k + 1) * band } else { H };
            let color = if mono { 0xe1edff } else { RGB[k] };
            let mut path = vec![0f32; W];
            for (j, bin) in bins.iter().enumerate() {
                let x = j * (W - 1) / (levels - 1);
                path[x] = path[x].max(scale(bin[k] as f32) / max);
            }
            for x in 0..W {
                let mut v = 0f32;
                for i in x.saturating_sub(2)..=(x + 2).min(W - 1) {
                    v = v.max(path[i] * [1., 0.65, 0.21][i.abs_diff(x)]);
                }
                if v > 0. {
                    let top = base - 1 - index(v, band);
                    for y in top..base {
                        glow(
                            &mut images[3],
                            y * W + x,
                            color,
                            if y <= top + 1 {
                                0.95
                            } else {
                                0.36 + 0.24 * (base - y) as f32 / band as f32
                            },
                        );
                    }
                }
            }
        }
    }
    Some(Chart {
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
fn physical_plot_and_trace() {
    assert_eq!(raster(R(0, 42, 1100, 632), 1000), (1030, 513));
    assert_eq!(raster(R(0, 42, 1100, 632), 2000), (2060, 1026));
    let mut grid = vec![0.; 8 * 1024];
    deposit(&mut grid, (8, 1024), 2, 5, 0.5);
    assert_eq!(grid.iter().sum::<f32>(), 3.);
    assert_eq!(grid.iter().filter(|v| **v > 0.).count(), 6);
}
fn vector_tint(x: usize, y: usize, wide: bool) -> u32 {
    let (kr, kb) = limits(wide);
    let u = (x as f32 / (V - 1) as f32 - 0.5) / 0.88;
    let v = (0.5 - y as f32 / (V - 1) as f32) / 0.88;
    let r = 2. * v * (1. - kr);
    let b = 2. * u * (1. - kb);
    let g = -(kr * r + kb * b) / (1. - kr - kb);
    let max = r.max(g).max(b);
    [r, g, b].into_iter().fold(0, |color, t| {
        (color << 8) | ((1. + 1.35 * (t - max)).clamp(0.32, 1.) * 255.) as u32
    })
}
fn backgrounds() -> &'static [Vec<u8>; 4] {
    static GRID_IMAGES: std::sync::OnceLock<[Vec<u8>; 4]> = std::sync::OnceLock::new();
    GRID_IMAGES.get_or_init(|| {
        let mut rect = (BASE | 0xff000000).to_le_bytes().repeat(W * H);
        crate::oxi::draw_grid(&mut rect, W as u32, H as u32, 12, 8, [140, 122, 102, 48]);
        crate::oxi::draw_grid(&mut rect, W as u32, H as u32, 6, 4, [169, 153, 136, 70]);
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
            } else if r < radius
                && ((r + radius / 8.).rem_euclid(radius / 4.) - radius / 8.).abs() < 0.85
            {
                70
            } else if r < radius && distance(30.) < 0.36 && r > 15. {
                46
            } else {
                0
            };
            if intensity != 0 {
                crate::oxi::blend_pixel(&mut vector, 4 * j, [153, 139, 125, intensity]);
            }
        }
        [Vec::new(), Vec::new(), vector, rect]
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
const FLAGS: [&str; 4] = ["Y′", "RGB", "75%", "LOG"];
impl View {
    pub fn scope_dock(&mut self, c: &Canvas, s: &Session, area: R) {
        let R(x, y, w, h) = area;
        let state = &s.scopes;
        c.rect(area, c.p.floor);
        let native = state.native();
        let r = R(x + 12, y + 6, 100, 30);
        let col = self.button(c, r, ScopeEngine, state.legacy);
        c.text(
            r,
            if native { "HDRScopes" } else { "基础视图" },
            12,
            col,
            true,
        );
        if w >= 510 {
            c.text(
                R(x + 122, y + 8, w - 306, 28),
                "滚轮缩放  ·  拖动平移  ·  双击复位",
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
            let r = R(x + w - 176, y + 8, 80, 28);
            let col = self.button(c, r, ScopeGain, state.gain != 0);
            c.text(
                r,
                ["亮度  1×", "亮度  2.8×", "亮度  0.42×"][state.gain],
                12,
                col,
                true,
            );
        }
        let hold = R(x + w - 84, y + 8, 70, 28);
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
            let label = format!(
                "A   {}   {}   ·   {}   ·   {}",
                if data.sample.wide { "2020" } else { "709" },
                data.sample.trc,
                if data.sample.depth { "16 bit" } else { "8 bit" },
                if matches!(data.sample.trc, "PQ" | "HLG") {
                    "HDR"
                } else {
                    "SDR 100 nit"
                }
            );
            c.text(
                R(x + 12, y + h - 36, w - 120, 36),
                &label,
                12,
                c.p.dim,
                false,
            );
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
        let n = if compact { 4 } else { 5 };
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
            let title = ["四分屏", "波形", "分量", "矢量", "直方图"][k];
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
        for k in 0..4 {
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
            c.round(r, 9, BASE);
            c.circle(
                r.0 + 14,
                r.1 + 14,
                3,
                [0x93ebd3, 0x74a3ff, 0xffc479, 0xc6a0ff][k],
            );
            c.text(
                R(r.0 + 24, r.1, r.2 - 72, 28),
                TITLES[k],
                -12,
                0xdee6ed,
                false,
            );
            c.mono(
                R(r.0 + r.2 - 51, r.1, 46, 28),
                if k == 3 && state.style[2] != 0 {
                    "LIN"
                } else {
                    FLAGS[k]
                },
                12,
                0x91a9b9,
                true,
            );
            if let Some(data) = &state.current {
                c.with_clip(r, || {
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
        let profile = R(x + 10, f + 3, w - 20, 28);
        self.hits.push((profile, Color));
        if profile.hit(self.mouse) {
            c.round(profile, 8, c.p.hot);
        }
        let desc = if let Some(data) = &state.current {
            format!(
                "A · 输出    {}   {}    {}    {}",
                if data.sample.wide { "2020" } else { "709" },
                data.sample.trc,
                if data.sample.depth { "16b" } else { "8b" },
                if data.sample.full { "全量" } else { "抽样" }
            )
        } else {
            "A · 播放器输出".into()
        };
        c.text(R(x + 16, f + 3, w - 92, 28), &desc, 12, c.p.dim, false);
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
                    "F9  开关面板     单击图表放大",
                    12,
                    c.p.dim,
                    false,
                );
            }
        }
    }
}
fn paint_plot(c: &Canvas, data: &Chart, k: usize, R(x, y, w, h): R, mouse: (i32, i32)) {
    if h < 66 || w < 90 {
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
            0x927f6b,
        );
        for (rgb, col, label) in [
            ([0.75, 0., 0.], RGB[0], "R"),
            ([0., 0.75, 0.], RGB[1], "G"),
            ([0., 0., 0.75], RGB[2], "B"),
            ([0., 0.75, 0.75], 0x4ad8de, "Cy"),
            ([0.75, 0., 0.75], 0xe37ddc, "Mg"),
            ([0.75, 0.75, 0.], 0xf7ce64, "Yl"),
        ] {
            let (_, cb, cr) = signal(rgb, data.sample.wide);
            let (u, v) = vector(cb, cr);
            let px = r.0 + (side as f32 * u).round() as i32;
            let py = r.1 + (side as f32 * v).round() as i32;
            c.stroke(
                &[
                    (px - 3, py - 3),
                    (px + 3, py - 3),
                    (px + 3, py + 3),
                    (px - 3, py + 3),
                    (px - 3, py - 3),
                ],
                1.,
                col,
            );
            if side >= 122 {
                c.mono(
                    R(px - 11 + if px < mx { -13 } else { 13 }, py - 9, 22, 18),
                    label,
                    10,
                    col,
                    true,
                );
            }
        }
    } else {
        let r = if k == 3 {
            R(x + 12, y + 30, w - 24, h - 51)
        } else {
            R(x + 36, y + 32, w - 46, h - 47)
        };
        let (rw, rh) = if k < 2 { data.raster } else { (W, H) };
        c.bitmap(r, rw as i32, rh as i32, &data.image[k]);
        if k != 3 {
            for (j, l) in ["1023", "768", "512", "256", "0"].iter().enumerate() {
                if h < 130 && j % 2 == 1 {
                    continue;
                }
                c.mono(
                    R(x + 2, r.1 + r.3 * j as i32 / 4 - 9, 32, 18),
                    l,
                    10,
                    0x90a4b2,
                    true,
                );
            }
        } else {
            let levels = data.bins.len();
            let labels = if levels == 256 {
                ["0", "64", "128", "192", "255"]
            } else {
                ["0", "256", "512", "768", "1023"]
            };
            for (j, l) in labels.iter().enumerate() {
                c.mono(
                    R(x + (w - 32) * j as i32 / 4, y + h - 20, 32, 18),
                    l,
                    10,
                    0x90a4b2,
                    true,
                );
            }
            if r.hit(mouse) && levels > 0 {
                let bin = index((mouse.0 - r.0) as f32 / r.2 as f32, levels);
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
