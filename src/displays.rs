//! Additional displays never replace the source video or enter a screen capture.
use super::*;
use compare::Mode;
#[derive(Default)]
pub struct Displays {
    plane: HWND,
    pub monitor: HWND,
    pub floating: bool,
    pub dock: View,
    region: Option<(R, usize, R)>,
    request: Option<(u64, Instant)>,
    seq: u64,
    last: Option<(f64, f64)>,
    diff: Vec<u8>,
    dimensions: (i32, i32),
    drawn: Option<f64>,
}
#[cfg(test)]
impl Displays {
    pub fn difference(&self) -> &[u8] {
        &self.diff
    }
}
impl Drop for Displays {
    fn drop(&mut self) {
        unsafe {
            for w in [self.monitor, self.plane] {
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
            wide(locale::tr("PvPlayer  ·  色彩监看").as_ref()).as_ptr(),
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
fn fit(R(x, y, w, h): R, t: &session::Status) -> R {
    let ratio = if t.aspect > 0. {
        t.aspect
    } else {
        t.w as f64 / t.h.max(1) as f64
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
fn subtract(a: &inspect::Pixels, b: &inspect::Pixels) -> (Vec<u8>, (i32, i32)) {
    let w = a.w.min(960);
    let h = (a.h * w / a.w).clamp(1, 720);
    let mut rgb = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let p = a.at(x * a.w / w, y * a.h / h);
            let q = b.at(x * b.w / w, y * b.h / h);
            rgb.extend([
                p[2].abs_diff(q[2]),
                p[1].abs_diff(q[1]),
                p[0].abs_diff(q[0]),
                255,
            ]);
        }
    }
    (rgb, (w as i32, h as i32))
}
impl App {
    pub fn floating(&mut self, on: bool) {
        let d = &mut self.displays;
        if on && d.monitor.is_null() {
            d.monitor = create(self.win, true);
            if d.monitor.is_null() {
                self.session.notice = Some("监看窗口创建失败".into());
                return;
            }
            skin::frame(d.monitor, false);
        }
        d.floating = on;
        d.dock.panel = Panel::Scopes;
        d.dock.detached = true;
        if on && self.v.panel == Panel::Scopes {
            self.v.panel = Panel::None;
        }
        unsafe {
            ShowWindow(d.monitor, if on { SW_SHOWNORMAL } else { SW_HIDE });
        }
        self.session.scopes.invalidate();
        self.layout();
        self.refresh();
    }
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
                    (d.diff, d.dimensions) = subtract(&a, &other);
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
                session.m.command(id, &["screenshot-raw", "window", "rgba"]);
            }
        }
        false
    }
    pub fn display_tick(&mut self, dirty: bool) {
        let new_diff = self.delta();
        let d = &mut self.displays;
        if d.floating && dirty {
            unsafe {
                InvalidateRect(d.monitor, null(), 0);
            }
        }
        let s = &self.session;
        let preview = s.scrubbing
            && s.studio.ready()
            && self.compare.as_ref().is_none_or(|b| {
                !b.overlap || b.b.studio.ready() && matches!(b.mode, Mode::Side | Mode::A | Mode::B)
            });
        let diff = !d.diff.is_empty() && !s.scrubbing;
        let style = if diff || preview {
            4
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
        let bounds = fit(R(0, 0, area.2, area.3), &s.st);
        let key = (area, style, bounds);
        unsafe {
            if d.plane.is_null() {
                d.plane = create(self.win, false);
                if d.plane.is_null() {
                    return;
                }
            }
            if d.region != Some(key) {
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
            if new_diff || preview && d.drawn != Some(self.v.seek) {
                InvalidateRect(d.plane, null(), 0);
            }
        }
    }
    pub(super) fn draw_plane(&mut self, c: &Canvas, area: R) {
        let d = &mut self.displays;
        let s = &mut self.session;
        let Some((_, style, _)) = d.region else {
            return;
        };
        if style != 4 {
            c.rect(area, 0xbfc6cf);
            return;
        }
        c.rect(area, 0x06070a);
        if s.scrubbing {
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
            c.round(R(12, 10, 98, 26), 8, 0x113e76);
            c.text(R(12, 10, 98, 26), "代理预览", 12, 0xffffff, true);
        } else {
            let (w, h) = d.dimensions;
            c.bitmap(area, w, h, &d.diff);
        }
    }
}
pub const DELTA: u64 = 1 << 52;

unsafe extern "system" fn display(win: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        if msg == WM_ERASEBKGND {
            return 1;
        }
        if GetWindowLongW(win, GWL_STYLE) as u32 & WS_CHILD == 0 {
            match msg {
                WM_NCACTIVATE => return DefWindowProcW(win, msg, w, -1),
                WM_NCCALCSIZE | WM_NCPAINT | 0x00ae | 0x00af => return 0,
                WM_GETMINMAXINFO => {
                    let dpi = GetDpiForWindow(win).max(96) as i32;
                    let info = &mut *(l as *mut MINMAXINFO);
                    info.ptMinTrackSize = POINT {
                        x: 600 * dpi / 96,
                        y: 350 * dpi / 96,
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
                        _ if y < 42 && (x < 124 || (x >= 190 && x < width - 366)) => HTCAPTION,
                        _ => HTCLIENT,
                    } as isize;
                }
                _ => {}
            }
        }
        if msg == WM_DPICHANGED {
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
                let float = win == a.displays.monitor;
                let dpi = if float {
                    GetDpiForWindow(win) as f32 / 96.
                } else {
                    1.
                };
                let c = Canvas::new(dc, (r.right, r.bottom), dpi);
                let area = R(
                    0,
                    0,
                    (r.right as f32 / dpi) as i32,
                    (r.bottom as f32 / dpi) as i32,
                );
                if float {
                    let dock = &mut a.displays.dock;
                    dock.hits.clear();
                    dock.w = area.2;
                    dock.h = area.3;
                    dock.scale = dpi;
                    dock.maximized = IsZoomed(win) != 0;
                    dock.scope_dock(&c, &a.session, area);
                } else {
                    a.draw_plane(&c, area);
                }
                c.present(dc);
            });
            EndPaint(win, &ps);
            return 0;
        }
        let handled = APP.with(|cell| {
            let Ok(mut slot) = cell.try_borrow_mut() else {
                return false;
            };
            let Some(a) = slot.as_mut() else { return false };
            if win != a.displays.monitor {
                return false;
            }
            match msg {
                WM_CLOSE => {
                    a.floating(false);
                    a.action(Scopes);
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP
                | WM_MOUSEWHEEL | WM_MBUTTONDOWN | WM_MBUTTONUP => {
                    let dock = &mut a.displays.dock;
                    if msg != WM_MOUSEWHEEL {
                        let (x, y) = xy(l);
                        dock.mouse = (
                            (x as f32 / dock.scale.max(1.)) as i32,
                            (y as f32 / dock.scale.max(1.)) as i32,
                        );
                    }
                    let hit = dock.hit();
                    if !a.dock_mouse(msg, w, l, true) && msg == WM_LBUTTONUP && hit != Blank {
                        if hit == Min {
                            ShowWindow(win, SW_MINIMIZE);
                        } else if hit == Max {
                            ShowWindow(
                                win,
                                if IsZoomed(win) != 0 {
                                    SW_RESTORE
                                } else {
                                    SW_MAXIMIZE
                                },
                            );
                        } else if hit == Hide {
                            a.floating(false);
                        } else if hit == ScopeExpand {
                            a.floating(false);
                            a.action(Scopes);
                        } else {
                            a.action(hit);
                        }
                    }
                    InvalidateRect(win, null(), 0);
                }
                WM_SIZE => {
                    InvalidateRect(win, null(), 0);
                }
                _ => return false,
            }
            true
        });
        if handled {
            0
        } else {
            DefWindowProcW(win, msg, w, l)
        }
    }
}
