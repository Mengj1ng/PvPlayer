//! Additional displays never replace the source video or enter a screen capture.
use super::*;
use compare::Mode;
pub(crate) mod tools;
use tools::Auxiliary;
pub(crate) use tools::Tool;
#[derive(Default)]
pub struct Displays {
    plane: HWND,
    reveal: bool,
    annotations: Vec<ink::Mark>,
    grips: Vec<ink::Pos>,
    pub(crate) scopes: Auxiliary,
    pub(crate) audio: Auxiliary,
    last_tool: Option<Tool>,
    anchor: Option<(R, bool)>,
    shifted: Option<(R, i32)>,
    region: Option<(R, usize, R)>,
    request: Option<(u64, Instant)>,
    seq: u64,
    pub(crate) last: Option<(f64, f64)>,
    diff: Vec<u8>,
    metrics: DiffMetrics,
    dimensions: (i32, i32),
    drawn: Option<f64>,
    surface: Option<Canvas>,
}
impl Displays {
    pub(crate) fn reset_anchor(&mut self) {
        self.anchor = None;
    }
}
#[cfg(test)]
impl Displays {
    pub fn has_ink(&self) -> bool {
        self.region.is_some_and(|(_, k, _)| k == 8)
    }
    #[cfg(test)]
    pub fn has_preview(&self) -> bool {
        self.region.is_some_and(|(_, style, _)| style == 4)
    }
    pub fn painted(&self, target: f64) -> bool {
        self.drawn == Some(target)
    }
    pub fn difference(&self) -> &[u8] {
        &self.diff
    }
}
impl Drop for Displays {
    fn drop(&mut self) {
        unsafe {
            for w in [self.scopes.hwnd, self.audio.hwnd, self.plane] {
                if !w.is_null() {
                    DestroyWindow(w);
                }
            }
        }
    }
}
const CLASS: &str = "PvPlayer.Workspace.1";
fn create(owner: HWND, monitor: bool) -> HWND {
    unsafe {
        let class = wide(CLASS);
        let instance = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(display),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            hInstance: instance,
            ..Default::default()
        });
        let style = if monitor {
            WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MAXIMIZEBOX | WS_MINIMIZEBOX
        } else {
            WS_CHILD | WS_DISABLED | WS_CLIPSIBLINGS
        };
        CreateWindowExW(
            0,
            class.as_ptr(),
            wide("PvPlayer").as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            800,
            570,
            owner,
            null_mut(),
            instance,
            null(),
        )
    }
}
pub(crate) fn fit(R(x, y, w, h): R, t: &session::Status) -> R {
    let ratio = if t.aspect > 0. {
        t.aspect
    } else {
        t.w as f64 / t.h.max(1) as f64
    };
    let ratio = if matches!(t.rotation, 90 | 270) {
        1. / ratio
    } else {
        ratio
    };
    let rw = ((h as f64 * ratio).round() as i32).clamp(1, w.max(1));
    let rh = ((rw as f64 / ratio).round() as i32).clamp(1, h.max(1));
    R(x + (w - rw) / 2, y + (h - rh) / 2, rw, rh)
}
fn guides(R(x, y, w, h): R, style: usize) -> Vec<R> {
    let mut list = Vec::new();
    if style & 1 != 0 {
        for d in [20, 10] {
            let (a, b) = (w / d, h / d);
            list.extend([
                R(x + a, y + b, w - 2 * a, 1),
                R(x + a, y + h - b, w - 2 * a, 1),
                R(x + a, y + b, 1, h - 2 * b),
                R(x + w - a, y + b, 1, h - 2 * b),
            ]);
        }
    }
    if style & 2 != 0 {
        for k in [1, 2] {
            list.extend([R(x + w * k / 3, y, 1, h), R(x, y + h * k / 3, w, 1)]);
        }
    }
    list
}
#[derive(Default)]
struct DiffMetrics {
    peak: u8,
    changed: usize,
}
impl DiffMetrics {
    fn pixel(&mut self, p: [u8; 4], q: [u8; 4]) -> [u8; 4] {
        let r = p[0].abs_diff(q[0]);
        let g = p[1].abs_diff(q[1]);
        let b = p[2].abs_diff(q[2]);
        let v = r.max(g).max(b);
        self.peak = self.peak.max(v);
        self.changed += usize::from(v >= 4);
        [b, g, r, 255]
    }
}
#[test]
fn difference_counts_pixels_above_noise_floor() {
    let mut meter = DiffMetrics::default();
    for n in 0..=255 {
        assert_eq!(meter.pixel([0, 0, 0, 255], [n, n, 0, 0]), [0, n, n, 255]);
    }
    assert_eq!((meter.peak, meter.changed), (255, 252));
}
fn subtract(
    a: &inspect::Pixels,
    b: &inspect::Pixels,
    mode: u8,
) -> (Vec<u8>, (i32, i32), DiffMetrics) {
    let mut metrics = DiffMetrics::default();
    let w = a.w.min(960);
    let h = (a.h * w / a.w).clamp(1, 720);
    let mut rgb = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let p = a.at(x * a.w / w, y * a.h / h);
            let q = b.at(x * b.w / w, y * b.h / h);
            let mut px = if mode < 4 {
                metrics.pixel(p, q)
            } else {
                [0, 0, 0, 255]
            };
            match mode {
                1..=3 => {
                    for x in &mut px[..3] {
                        *x = x.saturating_mul(1 << mode)
                    }
                }
                4 => {
                    let y = |v: [u8; 4]| {
                        ((v[0] as u32 * 2126 + v[1] as u32 * 7152 + v[2] as u32 * 722 + 5000)
                            / 10000) as u8
                    };
                    px = metrics.pixel([y(p); 4], [y(q); 4])
                }
                5 => px = metrics.pixel([p[3]; 4], [q[3]; 4]),
                _ => {}
            }
            rgb.extend(px);
        }
    }
    (rgb, (w as i32, h as i32), metrics)
}
impl App {
    fn delta(&mut self) -> bool {
        let d = &mut self.displays;
        let s = &mut self.session;
        let Some(b) = self
            .compare
            .as_mut()
            .filter(|b| b.overlap && b.mode == Mode::Diff && !s.scrubbing)
        else {
            d.diff.clear();
            d.request = None;
            d.last = None;
            s.delta = None;
            return false;
        };
        let t = (s.st.time(), b.b.st.time());
        if let Some((id, instant)) = d.request {
            if s.delta.as_ref().is_some_and(|f| f.0 == id)
                && b.b.delta.as_ref().is_some_and(|f| f.0 == id)
            {
                d.request = None;
                if let (Some((_, Some(a))), Some((_, Some(other)))) =
                    (s.delta.take(), b.b.delta.take())
                {
                    (d.diff, d.dimensions, d.metrics) = subtract(&a, &other, self.creator.diff);
                    return true;
                }
                s.notice = Some("差值回读失败".into());
            } else if instant.elapsed().as_secs() >= 2 {
                d.request = None;
            }
        }
        if b.synced
            && s.settled()
            && d.request.is_none()
            && d.last != Some(t)
            && s.delta_at.is_none_or(|v| v.elapsed().as_millis() >= 100)
        {
            d.seq += 1;
            let id = DELTA + d.seq;
            d.request = Some((id, Instant::now()));
            s.delta_at = Some(Instant::now());
            d.last = Some(t);
            for session in [s, &mut b.b] {
                session.m.command(
                    id,
                    &[
                        "screenshot-raw",
                        if self.creator.diff == 5 {
                            "video"
                        } else {
                            "window"
                        },
                        "rgba",
                    ],
                );
            }
        }
        false
    }
    pub fn display_tick(&mut self, dirty: bool, chart_changed: bool) {
        let new_diff = self.delta();
        let annotation = self.annotations();
        let grips = self.grips();
        let d = &mut self.displays;
        if dirty || chart_changed {
            d.scopes.redraw();
        }
        if dirty {
            d.audio.redraw();
        }
        let s = &self.session;
        let preview = s.quick.visible()
            || s.scrubbing
                && s.use_proxy
                && s.studio.ready()
                && self.compare.as_ref().is_none_or(|b| {
                    !b.overlap
                        || b.b.studio.ready() && matches!(b.mode, Mode::Side | Mode::A | Mode::B)
                });
        let diff = !d.diff.is_empty() && !s.scrubbing;
        let style = if diff || preview {
            4
        } else if annotation.is_some() {
            8
        } else if self.compare.is_none() {
            self.prefs[prefs::guides]
        } else {
            0
        };
        if style == 0 || !s.ready || s.st.w <= 0 || self.v.hidden && self.v.slide < 1. {
            if d.region.take().is_some() {
                unsafe {
                    ShowWindow(d.plane, SW_HIDE);
                }
            }
            return;
        }
        let R(x, y, w, h) = self.v.viewport();
        let px = |v| (v as f32 * self.v.scale).round() as i32;
        let area = R(px(x), px(y), px(w), px(h));
        let (bounds, marks) =
            annotation.unwrap_or_else(|| (fit(R(0, 0, area.2, area.3), &s.st), Vec::new()));
        let marks_changed = d.annotations != marks || d.grips != grips;
        d.grips = grips;
        if marks_changed {
            d.annotations = marks;
        }
        let key = (area, style, bounds);
        unsafe {
            if d.plane.is_null() {
                d.plane = create(self.win, false);
                if d.plane.is_null() {
                    return;
                }
                let style = GetWindowLongW(d.plane, GWL_EXSTYLE);
                SetWindowLongW(d.plane, GWL_EXSTYLE, style | WS_EX_LAYERED as i32);
                if SetLayeredWindowAttributes(d.plane, 0, 0, LWA_ALPHA) == 0 {
                    SetWindowLongW(d.plane, GWL_EXSTYLE, style);
                }
            }
            if style == 8 {
                if d.region != Some(key) || marks_changed {
                    let first = d.region.is_none_or(|(_, prior, _)| prior != 8);
                    if first {
                        ShowWindow(d.plane, SW_HIDE);
                        let bits = GetWindowLongW(d.plane, GWL_EXSTYLE);
                        SetWindowLongW(d.plane, GWL_EXSTYLE, bits & !(WS_EX_LAYERED as i32));
                        SetWindowLongW(d.plane, GWL_EXSTYLE, bits | WS_EX_LAYERED as i32);
                        SetWindowRgn(d.plane, null_mut(), 0);
                    }
                    d.reveal = false;
                    let size = (area.2, area.3);
                    if size.0 <= 0 || size.1 <= 0 {
                        return;
                    }
                    let canvas = d
                        .surface
                        .take()
                        .filter(|v| v.matches(size, 1.))
                        .unwrap_or_else(|| {
                            let dc = GetDC(self.win);
                            let c = Canvas::new(dc, size, 1.);
                            ReleaseDC(self.win, dc);
                            c
                        });
                    let unit = ink::weight(bounds);
                    let ok = canvas.composite(d.plane, |c| {
                        c.with_clip(bounds, || {
                            for m in &d.annotations {
                                m.paint(c, bounds, unit);
                            }
                            for &[u, v] in &d.grips {
                                let x =
                                    bounds.0 + (u as f64 * bounds.2 as f64 / 10000.).round() as i32;
                                let y =
                                    bounds.1 + (v as f64 * bounds.3 as f64 / 10000.).round() as i32;
                                c.circle(x, y, px(5), 0xffffff);
                                c.circle(x, y, px(3), c.p.accent);
                            }
                        })
                    });
                    d.surface = Some(canvas);
                    if !ok {
                        ShowWindow(d.plane, SW_HIDE);
                        d.region = None;
                        return;
                    }
                    d.region = Some(key);
                    SetWindowPos(
                        d.plane,
                        HWND_TOP,
                        area.0,
                        area.1,
                        0,
                        0,
                        SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW,
                    );
                }
                return;
            }
            if d.region != Some(key) {
                // Do not expose an unpainted window (or the previous drag's pixels).
                if d.region.is_none()
                    || d.region
                        .is_some_and(|(_, prior, _)| (style == 8) != (prior == 8))
                {
                    d.reveal = SetLayeredWindowAttributes(d.plane, 0, 0, LWA_ALPHA) != 0;
                }
                d.drawn = None;
                d.region = Some(key);
                let region = if style == 4 {
                    null_mut()
                } else {
                    let r = CreateRectRgn(0, 0, 0, 0);
                    for R(a, b, w, h) in guides(bounds, style) {
                        let line = CreateRectRgn(a, b, a + w, b + h);
                        CombineRgn(r, r, line, RGN_OR);
                        DeleteObject(line);
                    }
                    r
                };
                if SetWindowRgn(d.plane, region, 0) == 0 && !region.is_null() {
                    DeleteObject(region);
                }
                SetWindowPos(
                    d.plane,
                    HWND_TOP,
                    area.0,
                    area.1,
                    area.2,
                    area.3,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                InvalidateRect(d.plane, null(), 0);
            }
            let frame = self.session.quick.frame().map_or(self.v.seek, |(t, _)| t);
            if marks_changed || new_diff || preview && d.drawn != Some(frame) {
                InvalidateRect(d.plane, null(), 0);
            }
        }
    }
    pub(super) fn draw_plane(&mut self, c: &Canvas, area: R) -> bool {
        let d = &mut self.displays;
        let s = &mut self.session;
        let Some((_, style, _)) = d.region else {
            return false;
        };
        if style == 8 {
            return false;
        }
        if style != 4 {
            c.rect(area, 0xbfc6cf);
            return true;
        }
        if let Some((t, jpeg)) = s.quick.frame() {
            if let Some(b) = &self.compare {
                let Some(second) = b.target(s, t).and_then(|at| b.b.quick.at(at)) else {
                    return false;
                };
                let w = area.2 / 2;
                c.rect(area, 0x06070a);
                if !c.jpeg(fit(R(0, 0, w, area.3), &s.st), jpeg)
                    || !c.jpeg(fit(R(w, 0, area.2 - w, area.3), &b.b.st), second)
                {
                    s.quick.discard_frame();
                    return false;
                }
                d.drawn = Some(t);
                return true;
            }
            let bounds @ R(x, y, w, h) = fit(area, &s.st);
            // Avoid a full-surface clear before a full-surface opaque blit.
            for bar in [
                R(0, 0, area.2, y),
                R(0, y + h, area.2, area.3 - y - h),
                R(0, y, x, h),
                R(x + w, y, area.2 - x - w, h),
            ] {
                c.rect(bar, 0x06070a);
            }
            d.drawn = c.jpeg(bounds, jpeg).then_some(t);
            if d.drawn.is_none() {
                s.quick.discard_frame();
                return false;
            }
        } else if s.scrubbing && s.studio.ready() {
            c.rect(area, 0x06070a);
            let t = self.v.seek;
            d.drawn = Some(t);
            let b = self.compare.as_mut().filter(|b| b.overlap);
            let side = b.as_ref().is_some_and(|b| b.mode == Mode::Side);
            let w = if side { area.2 / 2 } else { area.2 };
            if b.as_ref().is_none_or(|b| b.mode != Mode::B)
                && let Some(jpeg) = s.studio.jpeg(t, s.st.fps)
            {
                c.jpeg(fit(R(0, 0, w, area.3), &s.st), jpeg);
            }
            if let Some(b) = b.filter(|b| b.mode != Mode::A)
                && let Some(jpeg) = b.b.studio.jpeg(b.last_target.unwrap_or(t), b.b.st.fps)
            {
                c.jpeg(fit(R(area.2 - w, 0, w, area.3), &b.b.st), jpeg);
            }
        } else if !s.scrubbing && !d.diff.is_empty() {
            let (w, h) = d.dimensions;
            c.bitmap(area, w, h, &d.diff);
            if area.2 > 320 && area.3 > 68 {
                let r = R(12, area.3 - 38, 294, 26);
                c.round(r, 5, 0x181d26);
                c.mono(
                    r,
                    &format!(
                        "{}×{}   MAX {:3}   Δ≥4 {:6.2}%",
                        w,
                        h,
                        d.metrics.peak,
                        100. * d.metrics.changed as f64 / f64::from(w * h)
                    ),
                    12,
                    0xd7e5fa,
                    true,
                );
            }
            return true;
        } else {
            // WM_PAINT may trail the seek that retired the preview.
            return false;
        }
        c.round(R(12, 10, 98, 26), 8, 0x113e76);
        c.text(R(12, 10, 98, 26), "代理预览", 12, 0xffffff, true);
        true
    }
}
pub const DELTA: u64 = 1 << 52;

unsafe extern "system" fn display(win: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        if msg == WM_ERASEBKGND {
            return 1;
        }
        if GetWindowLongW(win, GWL_STYLE) as u32 & WS_CHILD == 0 {
            if let Some(result) = crate::frame_message(win, msg, w) {
                return result;
            }
            match msg {
                WM_GETMINMAXINFO => {
                    let dpi = GetDpiForWindow(win).max(96) as i32;
                    let info = &mut *(l as *mut MINMAXINFO);
                    info.ptMinTrackSize = POINT {
                        x: tools::MIN_WIDTH * dpi / 96,
                        y: tools::MIN_HEIGHT * dpi / 96,
                    };
                    let m = monitor(win);
                    let r = m.rcWork;
                    info.ptMaxPosition = POINT {
                        x: r.left - m.rcMonitor.left,
                        y: r.top - m.rcMonitor.top,
                    };
                    info.ptMaxSize = POINT {
                        x: r.right - r.left,
                        y: r.bottom - r.top,
                    };
                    return 0;
                }
                WM_NCHITTEST => {
                    let (x, y) = xy(l);
                    let mut p = POINT { x, y };
                    ScreenToClient(win, &mut p);
                    let mut rect = RECT::default();
                    GetClientRect(win, &mut rect);
                    let dpi = GetDpiForWindow(win).max(96) as i32;
                    let (x, y, width, height) = (
                        p.x * 96 / dpi,
                        p.y * 96 / dpi,
                        rect.right * 96 / dpi,
                        rect.bottom * 96 / dpi,
                    );
                    let edge = if IsZoomed(win) != 0 { 0 } else { 5 };
                    return match (x < edge, x >= width - edge, y < edge, y >= height - edge) {
                        (true, _, true, _) => HTTOPLEFT,
                        (_, true, true, _) => HTTOPRIGHT,
                        (true, _, _, true) => HTBOTTOMLEFT,
                        (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, _, _, _) => HTLEFT,
                        (_, true, _, _) => HTRIGHT,
                        (_, _, true, _) => HTTOP,
                        (_, _, _, true) => HTBOTTOM,
                        _ if y < tools::HEADER && x < width - tools::ACTIONS => HTCAPTION,
                        _ => HTCLIENT,
                    } as isize;
                }
                _ => {}
            }
        }
        if msg == WM_DPICHANGED {
            // During placement the coordinates already use the destination DPI.
            // Applying the suggested rect again would resize the attached column.
            if APP.with(|app| app.try_borrow().is_err()) {
                return 0;
            }
            let r = *(l as *const RECT);
            SetWindowPos(
                win,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            return 0;
        }
        if msg == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(win, &mut ps);
            APP.with(|cell| {
                let Ok(mut slot) = cell.try_borrow_mut() else {
                    return;
                };
                let Some(a) = slot.as_mut() else { return };
                let mut r = RECT::default();
                GetClientRect(win, &mut r);
                if r.right == 0 || r.bottom == 0 {
                    return;
                }
                if let Some(kind) = a.displays.kind(win) {
                    let scale = GetDpiForWindow(win) as f32 / 96.;
                    let c = Canvas::new(dc, (r.right, r.bottom), scale);
                    a.paint_tool(kind, &c, (r.right, r.bottom), scale);
                    c.present(dc);
                    return;
                }
                let size = (r.right, r.bottom);
                let c = a
                    .displays
                    .surface
                    .take()
                    .filter(|c| c.matches(size, 1.))
                    .unwrap_or_else(|| Canvas::new(dc, size, 1.));
                // A full-coverage preview is already one opaque blit. Avoid
                // writing and then reading a second desktop-sized bitmap.
                let area = R(0, 0, size.0, size.1);
                let direct = if a.compare.is_none()
                    && a.displays.region.is_some_and(|(_, style, _)| style == 4)
                    && let Some((at, jpeg)) = a.session.quick.frame()
                    && fit(area, &a.session.st) == area
                    && c.jpeg_to(dc, area, jpeg)
                {
                    a.displays.drawn = Some(at);
                    true
                } else {
                    false
                };
                if direct || a.draw_plane(&c, area) {
                    if !direct {
                        c.present(dc);
                    }
                    if a.displays.reveal {
                        // Commit the first opaque blit before revealing the plane.
                        GdiFlush();
                        // Keep the underlying swap chain in the composition.
                        let alpha = if a.session.quick.visible() { 254 } else { 255 };
                        SetLayeredWindowAttributes(win, 0, alpha, LWA_ALPHA);
                        a.displays.reveal = false;
                    }
                }
                a.displays.surface = Some(c);
            });
            EndPaint(win, &ps);
            return 0;
        }
        let handled = APP.with(|cell| {
            let Ok(mut slot) = cell.try_borrow_mut() else {
                return false;
            };
            let Some(a) = slot.as_mut() else { return false };
            let Some(kind) = a.displays.kind(win) else {
                return false;
            };
            a.tool_event(kind, msg, w, l)
        });
        if handled {
            0
        } else {
            DefWindowProcW(win, msg, w, l)
        }
    }
}
