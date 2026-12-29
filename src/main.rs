#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod argus;
mod compare;
mod creator;
mod deliver;
mod displays;
mod draw;
mod drop_zone;
mod explorer;
mod exr_color;
mod health;
mod ink;
mod input;
mod inspect;
mod integration;
mod menu;
mod notes;
mod oxi;
mod prefs;
mod prompt;
mod scopes;
mod skin;
use pvplayer::color::Profile;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
mod layers;
mod library;
mod lifecycle;
mod locale;
mod movie;
mod navigation;
mod preview;
mod report;
mod reveal;
mod review;
mod review_tools;
mod sequence;
mod session;
mod studio;
mod timeline;
mod view;
use displays::Tool;
use draw::{Canvas, R};
use pvplayer::{
    app::media_ext::media_dialog_filter_spec,
    engine::{self, Backdrop},
    mpv::Value,
    win::wide,
};
use session::{RATES, Session};
use std::{
    cell::RefCell,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use view::{
    Action::{self, *},
    Panel, View,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{
        Gdi::*,
        GdiPlus::{GdiplusShutdown, GdiplusStartup, GdiplusStartupInput},
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::Dialogs::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*,
        WindowsAndMessaging::*,
    },
};

unsafe extern "system" fn bubble(win: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        if msg == WM_ERASEBKGND {
            return 1;
        }
        if msg != WM_PAINT {
            return DefWindowProcW(win, msg, w, l);
        }
        let mut ps = PAINTSTRUCT::default();
        let target = BeginPaint(win, &mut ps);
        APP.with(|cell| {
            if let Ok(app) = cell.try_borrow()
                && let Some(a) = app.as_ref()
            {
                let mut r = RECT::default();
                GetClientRect(win, &mut r);
                let c = Canvas::new(target, (r.right, r.bottom), a.v.scale);
                a.draw_preview(&c);
                c.present(target);
            }
        });
        EndPaint(win, &ps);
        0
    }
}
fn preview_window(owner: HWND) -> HWND {
    unsafe {
        let cls = wide("PvPlayer.Preview");
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(bubble),
            hInstance: instance,
            lpszClassName: cls.as_ptr(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
            cls.as_ptr(),
            null(),
            WS_POPUP | WS_DISABLED,
            0,
            0,
            1,
            1,
            owner,
            null_mut(),
            instance,
            null(),
        )
    }
}
fn motion_allowed() -> bool {
    unsafe {
        let mut enabled = 1i32;
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0);
        enabled != 0
    }
}
const WAKE: u32 = WM_APP + 101;
const CHROME_FRAME: u32 = WM_APP + 102;
// Only wait for the compositor while a control bar is moving. The UI thread
// never blocks on DWM and at most one frame request can be outstanding.
#[derive(Default)]
struct ChromeClock {
    worker: Option<std::sync::mpsc::SyncSender<()>>,
    pending: bool,
}
impl ChromeClock {
    fn request(&mut self, hwnd: HWND) {
        if self.pending {
            return;
        }
        let tx = self.worker.get_or_insert_with(|| {
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            let win = hwnd as usize;
            std::thread::spawn(move || {
                while rx.recv().is_ok() {
                    let start = Instant::now();
                    let hr = unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() };
                    if hr < 0 || start.elapsed() < Duration::from_millis(2) {
                        std::thread::sleep(Duration::from_millis(if hr < 0 { 14 } else { 4 }));
                    }
                    if unsafe { PostMessageW(win as HWND, CHROME_FRAME, 0, 0) } == 0 {
                        break;
                    }
                }
            });
            tx
        });
        self.pending = tx.try_send(()).is_ok();
    }
}

const MOUSE_LEAVE: u32 = 0x02a3;
struct App {
    life: lifecycle::Lifetime,
    creator: creator::Workspace,
    qc: review_tools::Quality,
    pan: review_tools::Pan,
    jobs: (
        Arc<std::sync::mpsc::Sender<String>>,
        std::sync::mpsc::Receiver<String>,
    ),
    displays: displays::Displays,
    compare: Option<compare::Compare>,
    input: Option<input::Input>,
    popup: Option<menu::Popup>,
    prefs: prefs::Prefs,
    preview: preview::Preview,
    popup_win: HWND,
    preview_pos: Option<(i32, i32, u64, i32)>,
    back_buffer: Option<Canvas>,
    woken: Arc<AtomicBool>,
    timer: u32,
    chrome: ChromeClock,
    tooltip_shown: bool,
    tooltip: Option<(String, i32)>,
    dropping: Option<(R, bool)>,
    drop_fade: reveal::Fade,
    pointer_tool: bool,
    extension: i32,
    search: library::Search,
    fine: Option<(i32, f64)>,
    win: HWND,
    video: HWND,
    session: Session,
    v: View,
    last_move: Instant,
    pointer: Option<(i32, i32)>,
    restore: RECT,
    panel_growth: Option<(i32, i32, i32)>,
    last_monitor_paint: Option<Instant>,
    clip: Option<(i32, i32, i32)>,
    press: Option<u32>,
    cursor_idle: bool,
    host: Option<(R, bool)>,
    last_title: String,
    saved_max: bool,
    before_click: Option<bool>,
    before_rate: Option<f64>,
    arrow: Option<navigation::Press>,
    coast: Option<navigation::Coast>,
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
const STYLE: u32 =
    WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU;
fn xy(l: isize) -> (i32, i32) {
    (l as i16 as i32, (l >> 16) as i16 as i32)
}
fn monitor(hwnd: HWND) -> MONITORINFO {
    unsafe {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info);
        info
    }
}
fn select_files(win: HWND) -> Vec<PathBuf> {
    unsafe {
        let filter = wide(format!(
            "{}\0{}\0{}\0*.*\0",
            locale::tr("媒体文件与字幕"),
            media_dialog_filter_spec(),
            locale::tr("所有文件")
        ));
        let mut buf = vec![0u16; 65536];
        let mut ofn = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: win,
            lpstrFilter: filter.as_ptr(),
            nFilterIndex: 1,
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            Flags: OFN_ALLOWMULTISELECT
                | OFN_EXPLORER
                | OFN_FILEMUSTEXIST
                | OFN_NOCHANGEDIR
                | OFN_PATHMUSTEXIST,
            ..Default::default()
        };
        if GetOpenFileNameW(&mut ofn) == 0 {
            return vec![];
        }
        let mut parts = buf
            .split(|v| *v == 0)
            .take_while(|p| !p.is_empty())
            .map(|p| PathBuf::from(OsString::from_wide(p)));
        let Some(dir) = parts.next() else {
            return vec![];
        };
        let paths: Vec<_> = parts.map(|p| dir.join(p)).collect();
        if paths.is_empty() { vec![dir] } else { paths }
    }
}
fn dropped(h: HDROP) -> Vec<PathBuf> {
    unsafe {
        (0..DragQueryFileW(h, u32::MAX, null_mut(), 0))
            .map(|i| {
                let n = DragQueryFileW(h, i, null_mut(), 0);
                let mut data = vec![0u16; n as usize + 1];
                DragQueryFileW(h, i, data.as_mut_ptr(), n + 1);
                PathBuf::from(OsString::from_wide(&data[..n as usize]))
            })
            .collect()
    }
}
fn select_folder(owner: HWND) -> Vec<PathBuf> {
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    unsafe {
        let init = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let title = wide(locale::tr("选择媒体文件夹").as_ref());
        let mut name = [0u16; 260];
        let info = BROWSEINFOW {
            hwndOwner: owner,
            lpszTitle: title.as_ptr(),
            pszDisplayName: name.as_mut_ptr(),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_NONEWFOLDERBUTTON,
            ..Default::default()
        };
        let id = SHBrowseForFolderW(&info);
        let mut items = vec![];
        if !id.is_null() {
            let mut buf = vec![0u16; 32768];
            if SHGetPathFromIDListEx(id, buf.as_mut_ptr(), buf.len() as u32, 0) != 0 {
                let n = buf.iter().position(|&x| x == 0).unwrap_or(buf.len());
                items.push(PathBuf::from(OsString::from_wide(&buf[..n])));
            }
            CoTaskMemFree(id.cast());
        }
        if init >= 0 {
            CoUninitialize();
        }
        items
    }
}

impl App {
    fn create(win: HWND, prewarm: bool) -> Result<Self, String> {
        draw::prepare_text();
        let video = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_CHILD | WS_DISABLED | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                640,
                360,
                win,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        if video.is_null() {
            return Err("无法创建视频窗口".into());
        }
        let mut m = engine::player(video as isize, false)?;
        // Initialize the embedded video output asynchronously while the home screen is visible.
        if prewarm {
            m.set("force-window", &Value::Str("yes".into()));
        }
        let woken = Arc::new(AtomicBool::new(false));
        let signal = woken.clone();
        let destination = win as usize;
        m.set_wakeup(move || {
            if !signal.swap(true, Ordering::Relaxed) {
                unsafe {
                    PostMessageW(destination as HWND, WAKE, 0, 0);
                }
            }
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let mut app = Self {
            life: Default::default(),
            creator: creator::Workspace::new(),
            qc: Default::default(),
            pan: Default::default(),
            jobs: (Arc::new(tx), rx),
            displays: Default::default(),
            compare: None,
            input: None,
            popup: None,
            prefs: Default::default(),
            preview: Default::default(),
            popup_win: preview_window(win),
            preview_pos: None,
            back_buffer: None,
            woken,
            timer: 0,
            chrome: ChromeClock::default(),
            tooltip_shown: false,
            tooltip: None,
            dropping: None,
            drop_fade: reveal::Fade::default(),
            pointer_tool: false,
            extension: 0,
            search: Default::default(),
            fine: None,
            win,
            video,
            session: Session::new(m),
            v: View {
                ink: 3,
                tc_mode: 0,
                motion: motion_allowed(),
                ..Default::default()
            },
            last_move: Instant::now(),
            pointer: None,
            restore: RECT::default(),
            panel_growth: None,
            last_monitor_paint: None,
            clip: None,
            press: None,
            cursor_idle: false,
            host: None,
            last_title: String::new(),
            saved_max: false,
            before_click: None,
            before_rate: None,
            arrow: None,
            coast: None,
        };
        app.apply_prefs(prefs::Prefs::read(), true);
        app.layout();
        Ok(app)
    }
    fn layout(&mut self) {
        unsafe {
            if IsIconic(self.win) != 0 {
                return;
            }
            self.sync_tools(false);
            let mut rect = RECT::default();
            GetClientRect(self.win, &mut rect);
            let s = GetDpiForWindow(self.win) as f32 / 96.;
            self.v.scale = s;
            self.v.w = (rect.right as f32 / s).ceil() as i32;
            self.v.h = (rect.bottom as f32 / s).ceil() as i32;
            self.v.maximized = IsZoomed(self.win) != 0;
            let st = &self.session.st;
            let follow = self.v.review.drag.is_none() && self.v.drag != Seek && st.dur > 0.;
            self.v.ruler.sync(
                self.session.generation,
                self.session.ready
                    && st.dur > 0.
                    && !self.v.still
                    && self.prefs.flag(prefs::time_ruler),
                follow.then(|| self.session.shuttle.unwrap_or_else(|| st.time()) / st.dur),
            );
            self.v.review.height = if self.session.ready
                && !self.v.still
                && (self.v.review.drag.is_some()
                    || self.v.panel == Panel::Notes
                    || !self.session.notes.items.is_empty())
            {
                if self.v.h >= 500 {
                    (self.session.notes.items.len().clamp(1, 3) as i32) * 16 + 2
                } else {
                    18
                }
            } else {
                0
            };
            let R(_, y, w, h) = self.v.viewport();
            let px = |x| (x as f32 * s).round() as i32;
            let r = R(
                0,
                px(y),
                px(w).min(rect.right),
                px(y + h).min(rect.bottom) - px(y),
            );
            // Centre on the visible video area. Only full-screen transient
            // controls clip the stable swapchain, never a sidebar or waveform.
            let trims = if self.v.full {
                (r.1, (rect.bottom - r.1 - r.3).max(0))
            } else {
                (0, 0)
            };
            let clip = (trims != (0, 0)).then_some((r.2, rect.bottom - trims.1, trims.0));
            let r = if self.v.full {
                R(0, 0, r.2, rect.bottom)
            } else {
                r
            };
            let visible = self.session.ready && self.session.st.w > 0
                || self.session.browsing_photos()
                    && (self.session.loading || self.session.ready || self.session.photo_pending())
                    && self.host.is_some_and(|(_, visible)| visible);
            let r = if let Some(c) = &mut self.compare {
                c.layout(r, visible, trims)
            } else {
                r
            };
            // Windows stretches the old swapchain while the VO presents its
            // first resized frame. Give it a constant display aspect, and let
            // the parent own the changing letterbox instead.
            let fit = visible
                && self.compare.is_none()
                && !self.v.still
                && self.creator.actual.is_none()
                && !self.prefs.flag(prefs::video_zoom)
                && !self.prefs.flag(prefs::pan_fit)
                && st.w > 0
                && st.h > 0
                && r.2 > 0
                && r.3 > 0;
            let surface = if fit { displays::fit(r, st) } else { r };
            self.v.matte = fit.then_some(surface);
            let clip = clip.map(|(w, h, y)| {
                (
                    (w - surface.0).clamp(0, surface.2.max(0)),
                    (h + r.1 - surface.1).clamp(0, surface.3.max(0)),
                    (y + r.1 - surface.1).clamp(0, surface.3.max(0)),
                )
            });
            if self.clip != clip {
                let region = clip.map_or(null_mut(), |(w, h, y)| CreateRectRgn(0, y, w, h));
                if SetWindowRgn(self.video, region, 1) != 0 {
                    self.clip = clip;
                } else if !region.is_null() {
                    DeleteObject(region);
                }
            }
            let r = surface;
            if self.host != Some((r, visible)) {
                self.host = Some((r, visible));
                self.session.scopes.invalidate();
                self.session.monitor.probe = None;
                SetWindowPos(
                    self.video,
                    null_mut(),
                    r.0,
                    r.1,
                    r.2,
                    r.3,
                    SWP_NOZORDER
                        | SWP_NOCOPYBITS
                        | SWP_NOACTIVATE
                        | if visible {
                            SWP_SHOWWINDOW
                        } else {
                            SWP_HIDEWINDOW
                        },
                );
                InvalidateRect(self.win, null(), 0);
            }
        }
    }
    fn refresh(&self) {
        unsafe {
            InvalidateRect(self.win, null(), 0);
        }
    }
    fn marquee_region(&self) -> Option<RECT> {
        let R(x, y, w, h) = self.v.scroll_title()?;
        let f = |n| (n as f32 * self.v.scale).round() as i32;
        Some(RECT {
            left: f(x),
            top: f(y),
            right: f(x + w),
            bottom: f(y + h),
        })
    }
    fn refresh_drag(&self) {
        let Some((top, _)) = self.v.transport_update() else {
            return self.refresh();
        };
        unsafe {
            let mut r = RECT::default();
            GetClientRect(self.win, &mut r);
            r.top = top;
            InvalidateRect(self.win, &r, 0);
        }
    }
    fn paint(&mut self) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let target = BeginPaint(self.win, &mut ps);
            let mut r = RECT::default();
            GetClientRect(self.win, &mut r);
            if self.life.idle.is_none() && r.right > 0 && r.bottom > 0 {
                let size = (r.right, r.bottom);
                let reusable = self
                    .back_buffer
                    .as_ref()
                    .is_some_and(|c| c.matches(size, self.v.scale));
                if !reusable {
                    self.back_buffer = Some(Canvas::new(target, size, self.v.scale));
                }
                let c = self.back_buffer.as_ref().unwrap();
                if reusable
                    && self.marquee_region().is_some_and(|r| {
                        ps.rcPaint.left >= r.left
                            && ps.rcPaint.top >= r.top
                            && ps.rcPaint.right <= r.right
                            && ps.rcPaint.bottom <= r.bottom
                    })
                {
                    self.v.paint_scroll_title(c);
                } else if reusable
                    && let Some((top, n)) = self.v.transport_update()
                    && ps.rcPaint.top >= top
                {
                    self.v.hits.truncate(n);
                    self.v.paint_transport(c, &self.session);
                } else {
                    self.v.paint(c, &self.session, &self.displays, &mut self.qc);
                }
                c.present_region(target, ps.rcPaint);
            }
            EndPaint(self.win, &ps);
        }
    }
    fn resize_deck(&mut self, delta: i32) {
        unsafe {
            if self.v.full || IsZoomed(self.win) != 0 || IsIconic(self.win) != 0 {
                return;
            }
            let mut r = RECT::default();
            GetWindowRect(self.win, &mut r);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            GetMonitorInfoW(
                MonitorFromWindow(self.win, MONITOR_DEFAULTTONEAREST),
                &mut info,
            );
            let extra = if delta > 0 {
                (delta as f32 * self.v.scale).round() as i32
            } else {
                -self.extension
            };
            if extra == 0 {
                return;
            }
            let y = r.top - (r.bottom + extra - info.rcWork.bottom).max(0);
            if y >= info.rcWork.top
                && SetWindowPos(
                    self.win,
                    null_mut(),
                    r.left,
                    y,
                    r.right - r.left,
                    r.bottom - r.top + extra,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                ) != 0
            {
                self.extension += extra;
            }
        }
    }
    fn thumb_width(&self) -> i32 {
        [112, 160, 224][self.prefs[prefs::thumb_size]]
            .min(self.v.w - 28)
            .max(80)
    }
    fn draw_preview(&self, c: &Canvas) {
        if let Some((r, right)) = self.dropping {
            c.rect(R(0, 0, r.2, r.3), c.p.bar);
            for (i, title, sub) in [
                (0, "替换播放", "将文件作为主画面 A"),
                (1, "A/B 对比", "保留 A，载入参考画面 B"),
            ] {
                let x = i * r.2 / 2;
                let on = i == (right as i32);
                c.round(
                    R(x + 6, 6, r.2 / 2 - 12, r.3 - 12),
                    12,
                    if on { c.p.active } else { c.p.layer },
                );
                c.text(
                    R(x, 17, r.2 / 2, 32),
                    title,
                    -17,
                    if on { c.p.accent } else { c.p.ink },
                    true,
                );
                c.text(R(x, 49, r.2 / 2, 24), sub, 12, c.p.dim, true);
            }
            return;
        }
        if let Some((label, width)) = &self.tooltip {
            let width = *width;
            if self.v.sample.as_ref() == Some(label) {
                c.rect(R(0, 0, width, 46), c.p.layer);
                inspect::readout(
                    c,
                    &self.session,
                    self.v.mouse,
                    self.v.viewport(),
                    R(8, 0, width - 16, 46),
                    label,
                );
                return;
            }
            c.rect(R(0, 0, width, 32), c.p.hot);
            c.raw_text(R(8, 0, width - 16, 32), label, 13, c.p.ink, true);
            return;
        }
        let width = self.thumb_width();
        let height = width * 9 / 16;
        c.rect(R(0, 0, width + 12, height + 38), c.p.layer);
        c.round(R(6, 6, width, height), 12, c.p.floor);
        let label = if let Some(img) = self.preview.image() {
            c.image(img, width, height);
            if self.preview.precise() {
                "定点预览"
            } else {
                "关键帧预览"
            }
        } else if self.preview.limited {
            "预览降载中"
        } else if self.preview.failed() {
            "无预览"
        } else {
            "读取中…"
        };
        if self.preview.image().is_none() {
            c.text(R(6, 6, width, height), label, 13, c.p.dim, true)
        }
        if width < 210 {
            c.mono(
                R(6, height + 6, width, 30),
                &self.session.st.label(self.v.tc_mode, self.preview.at),
                -13,
                c.p.ink,
                true,
            );
            return;
        }
        c.text(R(11, height + 6, 88, 30), label, 12, c.p.mint, false);
        c.mono(
            R(width - 123, height + 6, 128, 30),
            &self.session.st.label(self.v.tc_mode, self.preview.at),
            -14,
            c.p.ink,
            true,
        );
    }
    fn hide_preview(&mut self) {
        self.drop_fade.finish(self.popup_win);
        self.preview.leave();
        self.tooltip = None;
        if self.preview_pos.take().is_some() {
            unsafe {
                ShowWindow(self.popup_win, SW_HIDE);
            }
        }
    }
    fn scrub_pair(&mut self) {
        let s = &mut self.session;
        let miss = self.compare.as_ref().is_some_and(|b| {
            b.mode != compare::Mode::Side
                || b.target(s, s.st.snap(self.v.seek))
                    .and_then(|t| b.b.quick.at(t))
                    .is_none()
        });
        s.scrub(self.v.seek, self.fine.is_some() || miss);
    }
    fn show_bubble(&mut self, R(x, y, w, h): R) {
        unsafe {
            let px = |v: i32| (v as f32 * self.v.scale).round() as i32;
            let mut p = POINT { x: px(x), y: px(y) };
            ClientToScreen(self.win, &mut p);
            let key = (p.x, p.y, u64::MAX, px(w));
            if self.preview_pos == Some(key) {
                return;
            }
            self.preview_pos = Some(key);
            let region = CreateRoundRectRgn(0, 0, px(w) + 1, px(h) + 1, px(10), px(10));
            if SetWindowRgn(self.popup_win, region, 0) == 0 {
                DeleteObject(region);
            }
            SetWindowPos(
                self.popup_win,
                HWND_TOP,
                p.x,
                p.y,
                px(w),
                px(h),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.popup_win, null(), 0);
        }
    }
    fn update_preview(&mut self) {
        if self.dropping.is_some() {
            return;
        }
        let hint = if self.popup.is_none()
            && self.input.is_none()
            && self.v.drag == Blank
            && unsafe { GetForegroundWindow() == self.win && IsIconic(self.win) == 0 }
        {
            let center = R(0, 0, self.v.viewport().2, 0);
            if self.v.review.drag.is_some() {
                self.v
                    .review
                    .drag_hint()
                    .map(|text| (R(self.v.mouse.0, 0, 0, 0), text, true))
            } else if let Some(digits) = &self.v.entry {
                let t = &self.session.st;
                let mode = if self.v.tc_mode == 2 || !t.timeline().is_some_and(|tc| tc.sourced) {
                    "片内帧"
                } else {
                    "源时码"
                };
                Some((
                    center,
                    format!(
                        "{}    {:_<width$}    ·    Enter 跳转    Esc 取消",
                        locale::tr(mode),
                        digits,
                        width = if t.fps >= 100. { 9 } else { 8 }
                    ),
                    true,
                ))
            } else if let Some(sample) = &self.v.sample {
                Some((center, sample.clone(), true))
            } else if let Marker(f) = self.v.hit() {
                self.session
                    .notes
                    .items
                    .iter()
                    .find(|n| n.frame == f)
                    .and_then(|n| {
                        let marker = self.v.hits.iter().rev().find(|p| p.1 == Marker(f))?.0;
                        let text = if n.text.is_empty() && n.marks.iter().all(|m| m.text.is_empty())
                        {
                            locale::tr(n.summary()).into_owned()
                        } else {
                            n.summary().to_owned()
                        };
                        Some((marker, text, true))
                    })
            } else {
                self.v
                    .hint()
                    .map(|(r, label)| (r, locale::tr(label).into_owned(), false))
                    .or_else(|| {
                        self.session.preloading().map(|n| {
                            (
                                center,
                                format!(
                                    "{} {n}%   ·   {}",
                                    locale::tr("预载中"),
                                    locale::tr("点播放跳过")
                                ),
                                true,
                            )
                        })
                    })
                    .or_else(|| {
                        let (text, _) = self.v.toast.as_ref()?;
                        (!self.v.still && !matches!(self.v.hit(), Seek | Lane))
                            .then(|| (center, locale::tr(text).into_owned(), true))
                    })
            }
        } else {
            None
        };
        if let Some((r, label, marker)) = hint
            && let Some(c) = &self.back_buffer
        {
            let sample = self.v.sample.as_ref() == Some(&label);
            let w = if sample {
                (self.v.w - 36).clamp(36, 680)
            } else if let Some((prev, w)) = &self.tooltip
                && prev == &label
                && *w <= self.v.w - 16
            {
                *w
            } else {
                (c.text_width(&label, 13, false) + 20).clamp(36, (self.v.w - 16).clamp(36, 388))
            };
            let mut target = self.v.bubble_bounds(r, w, marker);
            if sample {
                target.3 = 46;
                target.1 = self.v.popup_top(46);
            }
            if self.v.popup_top(target.3) < 0 {
                self.hide_preview();
                return;
            }
            if !self
                .tooltip
                .as_ref()
                .is_some_and(|(s, width)| s == &label && *width == w)
            {
                self.preview.leave();
                self.preview_pos = None;
                self.tooltip = Some((label, w));
            }
            if !marker {
                self.v.recent_tip = Some((r.1 < self.v.h / 2, Instant::now()));
            }
            self.show_bubble(target);
            return;
        }
        if self.tooltip.is_some() {
            self.hide_preview();
        }
        let width = self.thumb_width();
        let height = width * 9 / 16;
        if self.v.hover.is_some_and(|t| {
            t.elapsed().as_millis() < [0, 120, 250][self.prefs[prefs::thumb_delay]]
        }) {
            self.hide_preview();
            return;
        }
        let s = &self.session;
        if self.popup.is_some()
            || s.quick.visible()
            || s.scrubbing
            || self.v.drag != Blank
            || self.v.review.drag.is_some()
            || self.v.popup_top(height + 38) < 0
            || self.v.suppress_thumb
            || s.limit_preview()
            || !self.prefs.flag(prefs::preview)
            || s.single_image()
            || !s.ready
            || s.st.w == 0
            || s.st.dur <= 0.
            || self.v.hidden
            || self.popup_win.is_null()
            || self.v.hit() != Seek
            || self.v.entry.is_some()
            || unsafe {
                IsWindowVisible(self.win) == 0
                    || IsIconic(self.win) != 0
                    || GetForegroundWindow() != self.win
            }
        {
            self.hide_preview();
            return;
        }
        let Some(path) = s.playback_path() else {
            return;
        };
        let t = self.v.fraction(Seek) * s.st.dur;
        self.preview.set_limited(s.limit_preview());
        if self.prefs.flag(prefs::thumb) {
            self.preview.preview_at(path, t, s.st.dur, true);
        } else {
            self.preview.request(path, t, s.st.dur);
        }
        if !self.preview.active {
            return;
        }
        let f = |x| (x as f32 * self.v.scale).round() as i32;
        let mut p = POINT {
            x: f((self.v.mouse.0 - width / 2 - 6).clamp(6, (self.v.w - width - 18).max(6))),
            y: f(self.v.popup_top(height + 38)),
        };
        unsafe {
            ClientToScreen(self.win, &mut p);
            let location = (p.x, p.y, self.preview.revision, self.v.mouse.0);
            if self.preview_pos == Some(location) {
                return;
            }
            {
                SetWindowRgn(self.popup_win, null_mut(), 0);
            }
            self.preview_pos = Some(location);
            SetWindowPos(
                self.popup_win,
                HWND_TOP,
                p.x,
                p.y,
                f(width + 12),
                f(height + 38),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.popup_win, null(), 0);
        }
    }
    fn tick(&mut self) {
        self.woken.store(false, Ordering::Relaxed);
        if let Some(t) = self.life.idle {
            self.session.poll();
            self.cool_renderer();
            if self.prefs[prefs::warm] == 1 && t.elapsed().as_secs() >= 300 {
                unsafe {
                    PostQuitMessage(0);
                }
            }
            return;
        }
        let mut dirty = self.session.poll();
        dirty |= self.update_arrow();
        // Keep the photo bar stable while a newly selected image is indexed.
        let still = self.session.single_image() || self.v.still && self.session.scan.is_some();
        dirty |= self.v.still != still;
        self.v.still = still;
        self.watch();
        dirty |= self.creator_tick();
        dirty |= self.qc_tick();
        dirty |= self.report_tick();
        dirty |= self.review_tick();
        dirty |= self.fit_note_input();
        dirty |= self.live_filter();
        dirty |= self.search_tick();
        if let Ok(msg) = self.jobs.1.try_recv() {
            self.session.notice = Some(msg);
            dirty = true;
        }
        if self.v.drag == Seek && !self.session.scrubbing {
            self.v.drag = Blank;
            unsafe {
                ReleaseCapture();
            }
        }
        let paired = self
            .compare
            .as_ref()
            .is_none_or(|b| b.mode == compare::Mode::Side);
        let dragging = self.session.scrubbing;
        let minimized = unsafe { IsIconic(self.win) != 0 };
        let s = &mut self.session;
        let view = displays::fit(self.v.picture(), &s.st);
        s.quick.view_width = (view.2 as f32 * self.v.scale).ceil() as i64;
        dirty |= s.video_rate.tick(
            self.v.panel == Panel::Media && !minimized && s.ready && s.seq.is_none(),
            s.queue
                .current()
                .filter(|_| s.ready && s.seq.is_none() && !minimized),
            &s.st,
            dragging,
            s.fast_drag() && s.mov.is_none(),
        );
        self.session
            .warm_neighbors(minimized || self.compare.is_some());
        let paired = paired
            && (!minimized || dragging)
            && self.creator.shader.is_none()
            && self.creator.actual.is_none();
        if let Some(b) = &mut self.compare {
            b.b.quick_tick(self.prefs, paired, true, dragging, true);
        }
        let secondary_ready = self
            .compare
            .as_ref()
            .is_none_or(|b| !b.overlap || b.b.settled() && !b.b.st.seeking);
        self.session.quick_tick(
            self.prefs,
            paired,
            secondary_ready,
            dragging,
            self.compare.is_some(),
        );
        if self.v.drag == Seek && (self.prefs.flag(prefs::live) || self.session.use_proxy) {
            self.scrub_pair();
        }
        let old_banner = self.v.banner.take();
        let old_sample = self.v.sample.take();
        self.compare_tick();
        let use_proxy = self.prefs[prefs::workload] < 2
            && self.creator.shader.is_none()
            && !self.prefs.flag(prefs::video_zoom)
            && self.session.studio.ready()
            && self.compare.as_ref().is_none_or(|b| {
                !b.overlap
                    || b.b.studio.ready()
                        && matches!(
                            b.mode,
                            compare::Mode::Side | compare::Mode::A | compare::Mode::B
                        )
            });
        self.session.use_proxy = use_proxy;
        dirty |= self.session.studio_tick(self.prefs, false);
        if let Some(b) = &mut self.compare {
            dirty |= b.b.studio_tick(self.prefs, true);
        }
        if let Some(q) = &self.session.seq
            && (!self.v.still || q.layers.is_some())
            && self.v.banner.is_none()
            && !self.v.full
            && !self.v.frameless
        {
            self.v.banner = Some([
                q.label(if self.v.drag == Seek {
                    self.v.seek
                } else {
                    self.session.st.time()
                }),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ]);
        }
        self.inspect_tick();
        dirty |= old_banner != self.v.banner || old_sample != self.v.sample;
        if self
            .input
            .as_ref()
            .is_some_and(|i| i.generation != self.session.generation)
        {
            self.end_input(false);
        }
        self.preview.reset(self.session.generation);
        let s = &mut self.session;
        let pace = if !s.ready
            || s.single_image()
            || s.seq.as_ref().is_some_and(|q| q.layers.is_some())
            || !s.strip_enabled
            || s.mov_busy()
            || self.prefs[prefs::workload] == 3
            || s.st.w == 0
            || s.scrubbing
            || !s.settled()
            || unsafe { IsIconic(self.win) != 0 }
        {
            254
        } else if s.st.pause || s.st.eof {
            0
        } else if s.limit_preview() {
            254
        } else if s.hdd {
            // Keep the color-strip reader off a starved playback spindle.
            if s.st.buffer.is_some_and(|t| t < 0.5) && s.st.dur - s.st.pos > 1. {
                254
            } else {
                120
            }
        } else if s.st.w >= 7000 {
            120
        } else if s.st.w >= 3840 || self.displays.scopes.open || self.compare.is_some() {
            42
        } else {
            4
        };
        let resolution = [384, 768, 1536][self.prefs[prefs::density]];
        if !s.strip_enabled && !s.strip.colors.is_empty() {
            s.strip = Default::default();
        }
        let failed = s.strip.failed;
        dirty |= s.strip.tick(
            s.generation,
            s.seq
                .as_ref()
                .map(|q| q.path.as_path())
                .or_else(|| s.queue.current()),
            s.st.dur,
            s.st.fps,
            resolution,
            pace,
        );
        if !failed && s.strip.failed {
            s.notice = Some("色带采样失败或超时 · 关闭后重开可重试".into());
            dirty = true;
        }
        self.v.opening(
            self.session.generation,
            self.session.loading,
            self.session.ready,
        );
        if self.session.browsing_photos() {
            self.v.entered = None;
            self.v.loading_since = None;
        }
        let playing = self.session.ready && !self.session.st.pause && !self.session.st.eof;
        let anim = (!self.v.hidden || self.v.topbar) && self.v.animate();
        dirty |= anim || self.v.motion && self.session.studio.growing();
        // WM_MOUSEMOVE invalidates the bar. A stationary drag needs no timer repaint.
        if self.v.hover.is_some_and(|i| i.elapsed().as_millis() >= 380) && !self.tooltip_shown {
            self.tooltip_shown = true;
            dirty = true;
        }
        if self.last_title != self.session.title {
            self.last_title.clone_from(&self.session.title);
            self.v.focus_row(&self.session);
            unsafe {
                SetWindowTextW(
                    self.win,
                    wide(if self.last_title.is_empty() {
                        "PvPlayer".to_string()
                    } else {
                        format!("{}  ·  PvPlayer", self.last_title)
                    })
                    .as_ptr(),
                );
            }
        }
        let inactive = self.last_move.elapsed()
            >= Duration::from_secs([2, 3, 5, 8][self.prefs[prefs::idle_delay]]);
        if self.v.full
            && inactive
            && self.v.drag == Blank
            && self.v.review.drag.is_none()
            && self.popup.is_none()
            && self.input.is_none()
            && self.v.entry.is_none()
            && self.v.panel == Panel::None
            && (self.v.topbar || self.v.bottom)
        {
            self.leave_pointer();
            dirty = true;
        }
        let hide = if self.v.full {
            !self.v.bottom
                && self.v.drag == Blank
                && self.v.entry.is_none()
                && self.v.input.is_none()
        } else {
            self.v.panel == Panel::None
                && self.input.is_none()
                && self.v.sample.is_none()
                && self.popup.is_none()
                && self.prefs.flag(prefs::hide)
                && (self.v.full || self.v.frameless)
                && self.session.ready
                && self.session.st.w > 0
                && self.v.drag == Blank
                && self.v.entry.is_none()
                && inactive
        };
        let sliding = self.v.controls(hide && self.v.review.drag.is_none());
        dirty |= sliding;
        if self.v.full && self.v.slide > 0. && self.v.slide < 1. {
            self.chrome.request(self.win);
        }
        let idle = self.v.hidden
            && !self.v.topbar
            && matches!(self.v.hit(), Screen | Blank)
            && self.session.ready
            && self.popup.is_none()
            && self.input.is_none()
            && self.v.drag == Blank
            && self.v.review.drag.is_none()
            && inactive;
        if idle != self.cursor_idle || idle && unsafe { !GetCursor().is_null() } {
            self.cursor_idle = idle;
            unsafe {
                let mut point = POINT::default();
                // Enter can open full screen without any WM_MOUSEMOVE. A child
                // renderer may also restore the arrow after a swapchain resize.
                if GetForegroundWindow() == self.win
                    && GetCursorPos(&mut point) != 0
                    && GetAncestor(WindowFromPoint(point), GA_ROOT) == self.win
                {
                    SetCursor(if idle {
                        null_mut()
                    } else {
                        LoadCursorW(null_mut(), IDC_ARROW)
                    });
                }
            }
        }
        if let Some(text) = self.session.notice.take() {
            self.v.toast = Some((text, Instant::now()));
            dirty = true;
        }
        if self
            .v
            .toast
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed() > Duration::from_millis(1600))
        {
            self.v.toast = None;
            dirty = true;
        }
        self.layout();
        if (self.v.edit_note.is_some() || self.v.search_active)
            && (sliding || old_banner != self.v.banner)
        {
            self.layout_input();
        }
        let chart_changed = self.scopes_tick();
        self.display_tick(dirty, chart_changed);
        self.update_preview();
        let drop_entering = self.drop_fade.step(self.popup_win, self.v.motion);
        let meters_entering = self.displays.animate_tools(self.v.motion);
        let marquee = self.marquee_region();
        if !dirty && let Some(r) = marquee {
            unsafe {
                InvalidateRect(self.win, &r, 0);
            }
        }
        let interval = if self.arrow.is_some()
            || self.coast.is_some()
            || marquee.is_some()
            || self.session.fading()
            || drop_entering
            || meters_entering
            || self.popup.is_some()
            || self.compare.is_some()
            || self.session.monitor.probing
            || anim
            || (self.v.slide > 0. && self.v.slide < 1.)
            || self.session.scan.is_some()
            || self.session.photo_pending()
            || self.session.quick.visible()
            || self.session.studio.busy()
            || self.v.motion && self.session.studio.growing()
            || self.prefs.flag(prefs::audio_meter) && playing
            || self.preview.active
            || self.v.hit() == Seek
            || self.v.drag != Blank
            || self.v.review.only && playing
        {
            16
        } else if self.v.search_active
            || self.v.edit_note.is_some()
            || self.session.preloading().is_some()
        {
            48
        } else if self.displays.scopes.open {
            if self.session.st.pause { 48 } else { 16 }
        } else if self.session.strip_enabled && self.session.strip.busy() {
            33
        } else if (self.v.full || self.v.frameless) && !hide
            || self.v.panel == Panel::Media && playing && !minimized
        {
            100
        } else {
            200
        };
        if self.timer != interval {
            self.timer = interval;
            unsafe {
                SetTimer(self.win, 1, interval, None);
            }
        }
        if dirty
            && (sliding || !hide || self.v.topbar || self.v.side() > 0)
            && unsafe { IsIconic(self.win) == 0 }
        {
            if self.displays.scopes.open && playing && !anim && !sliding && self.v.drag == Blank {
                if self
                    .last_monitor_paint
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(18))
                {
                    return;
                }
                self.last_monitor_paint = Some(Instant::now());
            }
            if sliding
                && self.v.full
                && self.v.side() == 0
                && self.v.banner.is_none()
                && !self.v.topbar
                && self.session.ready
                && self.session.st.w > 0
            {
                unsafe {
                    let mut r = RECT::default();
                    GetClientRect(self.win, &mut r);
                    r.top = (r.bottom
                        - ((2 + self.v.bottom_height()) as f32 * self.v.scale).ceil() as i32)
                        .max(0);
                    InvalidateRect(self.win, &r, 0);
                }
            } else {
                self.refresh()
            }
        }
    }
    pub(crate) fn expand_panel(&mut self, open: bool) {
        unsafe {
            let mut r = RECT::default();
            GetWindowRect(self.win, &mut r);
            let work = monitor(self.win).rcWork;
            let width = r.right - r.left;
            let scale = self.v.scale;
            if open {
                if self.v.full || IsZoomed(self.win) != 0 || self.panel_growth.is_some() {
                    return;
                }
                let available = (work.right - work.left - width).max(0);
                let extra = available.min((384. * scale).round() as i32);
                if extra < (256. * scale).round() as i32 {
                    return;
                }
                let left = r.left.min(work.right - width - extra).max(work.left);
                self.v.panel_width = ((width + extra) as f32 / scale).ceil() as i32
                    - (width as f32 / scale).ceil() as i32;
                if SetWindowPos(
                    self.win,
                    null_mut(),
                    left,
                    r.top,
                    width + extra,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                ) != 0
                {
                    self.panel_growth = Some((extra, r.left, left));
                } else {
                    self.v.panel_width = 0;
                }
            } else if let Some((extra, old_x, shifted)) = self.panel_growth.take() {
                self.v.panel_width = 0;
                if self.v.full {
                    self.restore.right -= extra;
                    if self.restore.left == shifted {
                        self.restore.left = old_x;
                        self.restore.right += old_x - shifted;
                    }
                } else if IsZoomed(self.win) != 0 {
                    let mut wp = WINDOWPLACEMENT {
                        length: size_of::<WINDOWPLACEMENT>() as u32,
                        ..Default::default()
                    };
                    if GetWindowPlacement(self.win, &mut wp) != 0 {
                        wp.rcNormalPosition.right -= extra;
                        SetWindowPlacement(self.win, &wp);
                    }
                } else {
                    let target = (width - extra).max((640. * scale) as i32);
                    let x = if r.left == shifted { old_x } else { r.left };
                    SetWindowPos(
                        self.win,
                        null_mut(),
                        x,
                        r.top,
                        target,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }
    fn fullscreen(&mut self) {
        unsafe {
            self.v.full = !self.v.full;
            self.pan.deselect();
            self.v.slide_at = None;
            self.v.slide = if self.v.full { 1. } else { 0. };
            self.v.hidden = self.v.full;
            self.v.topbar = false;
            self.v.bottom = false;
            self.v.mouse = (-1, -1);
            self.hide_preview();
            self.pointer = None;
            if self.cursor_idle && GetForegroundWindow() == self.win {
                SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
            }
            self.cursor_idle = false;

            self.last_move = Instant::now();
            let r = if self.v.full {
                self.saved_max = IsZoomed(self.win) != 0;
                let r = monitor(self.win).rcMonitor;
                if self.saved_max {
                    ShowWindow(self.win, SW_RESTORE);
                }
                GetWindowRect(self.win, &mut self.restore);
                SetWindowLongW(
                    self.win,
                    GWL_STYLE,
                    (WS_POPUP
                        | (GetWindowLongW(self.win, GWL_STYLE) as u32 & WS_VISIBLE)
                        | WS_CLIPCHILDREN) as i32,
                );
                r
            } else {
                SetWindowLongW(
                    self.win,
                    GWL_STYLE,
                    (STYLE | (GetWindowLongW(self.win, GWL_STYLE) as u32 & WS_VISIBLE)) as i32,
                );
                self.restore
            };
            SetWindowPos(
                self.win,
                HWND_TOP,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_FRAMECHANGED | SWP_NOCOPYBITS,
            );
            if !self.v.full && self.saved_max {
                ShowWindow(self.win, SW_MAXIMIZE);
            }
            self.layout();
            self.refresh();
        }
    }
    fn resize_video(&mut self, percent: i32) {
        if !self.session.ready || self.session.st.w == 0 {
            return;
        }
        if self.v.full {
            self.fullscreen();
        }
        unsafe {
            if IsZoomed(self.win) != 0 {
                ShowWindow(self.win, SW_RESTORE);
            }
            let work = monitor(self.win).rcWork;
            let (dw, dh) = (work.right - work.left, work.bottom - work.top);
            let px = |n: i32| (n as f32 * self.v.scale).round() as i32;
            // Cap explicit source-pixel presets as a pair so a large master
            // never opens an oversized or distorted floating window.
            let side = px(self.v.side());
            let chrome = (px(self.v.h) - px(self.v.viewport().3)).max(0);
            let aspect = if self.session.st.aspect > 0. {
                self.session.st.aspect
            } else {
                self.session.st.w as f64 / self.session.st.h.max(1) as f64
            };
            let (vw, vh) = if matches!(self.session.st.rotation, 90 | 270) {
                (self.session.st.h as f64, self.session.st.h as f64 * aspect)
            } else {
                (self.session.st.h as f64 * aspect, self.session.st.h as f64)
            };
            let factor = (percent as f64 / 100.)
                .min((dw * 9 / 10 - side).max(1) as f64 / vw)
                .min((dh * 9 / 10 - chrome).max(1) as f64 / vh);
            let w = ((vw * factor).round() as i32 + side).max(px(640)).min(dw);
            let h = ((vh * factor).round() as i32 + chrome).max(px(408)).min(dh);
            SetWindowPos(
                self.win,
                null_mut(),
                work.left + (dw - w) / 2,
                work.top + (dh - h) / 2,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
    fn show_menu(&mut self, mut items: Vec<menu::Item>) {
        let changes = self.prefs.changed_keys();
        if !changes.is_empty() {
            for item in &mut items {
                item.remap(&changes);
            }
        }
        self.hide_preview();
        self.popup = menu::Popup::open(self.win, items, self.v.motion);
        self.v.hover = None;
        self.tick();
    }
    fn begin_address(&mut self) {
        if self.session.ready && self.session.st.timeline().is_some() {
            self.v.entry = Some(String::new());
            if self.v.tc_mode == 0 {
                self.v.tc_mode = 1;
            }
            self.prefs[prefs::tc] = self.v.tc_mode;
            self.v.hidden = false;
            self.v.toast = None;
        } else {
            self.session.notice = Some("当前媒体没有有效帧率".into());
        }
        self.refresh();
    }
    fn select_panel(&mut self, panel: Panel) {
        if panel == self.v.panel {
            return;
        }
        let was_open = self.v.panel != Panel::None;
        self.v.panel = panel;
        if panel != Panel::Notes {
            self.v.pen = ink::Tool::Cursor;
            self.pan.deselect();
        }
        if !was_open || panel == Panel::None {
            if !was_open {
                self.v.info_scroll = 0;
                self.v.focus_row(&self.session);
            }
            self.expand_panel(!was_open);
        }
    }
    fn delete_note(&mut self, frame: u64, mark: Option<usize>) {
        self.pan.deselect();
        self.v.review.selected = None;
        let s = &mut self.session;
        let looping =
            s.st.timeline()
                .zip(s.st.a.zip(s.st.b))
                .is_some_and(|(tc, (a, b))| {
                    s.notes.items.iter().any(|n| {
                        n.frame == frame
                            && tc.frame(a) == frame.saturating_sub(self.v.review.padding(s.st.fps))
                            && tc.frame(b)
                                == n.end
                                    .saturating_add(1 + self.v.review.padding(s.st.fps))
                                    .min(tc.frame(s.st.dur))
                    })
                });
        s.notice = Some(match s.notes.remove(frame, mark) {
            Ok(true) => locale::tr(if mark.is_some() {
                "已删除标注 · Ctrl+Z 撤销"
            } else {
                "已删除批注 · Ctrl+Z 撤销"
            })
            .into_owned(),
            Ok(false) => return,
            Err(e) => format!("{} · {e}", locale::tr("保存失败")),
        });
        if looping && !s.notes.items.iter().any(|n| n.frame == frame) {
            self.action(Point(2));
        }
        self.display_tick(true, false);
        self.refresh();
    }
    fn prompt(&mut self, decision: prompt::Decision, body: String) {
        self.hide_preview();
        if !prompt::open(self.win, self.session.generation, decision, body) {
            self.session.notice = Some("无法打开确认窗口".into());
        }
    }
    fn confirmed(&mut self, decision: prompt::Decision) {
        let s = &mut self.session;
        self.pan.deselect();
        match decision {
            prompt::Decision::Leave(a) => {
                self.dispatch_action(a);
                return;
            }
            prompt::Decision::Photo(next) => {
                s.browse_photo(next);
                self.v.toast = None;
                self.tick();
            }
            prompt::Decision::Chart(i) => {
                let name = format!("{}.mkv", pvplayer::quality::MODES[i]);
                let mut file = std::env::current_exe()
                    .unwrap_or_default()
                    .with_file_name("charts")
                    .join(&name);
                if cfg!(any(test, debug_assertions)) && !file.exists() {
                    file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("samples/charts")
                        .join(name);
                }
                if file.is_file() {
                    s.open(vec![file]);
                    s.notice = Some("测试片 · 请核对色彩目标并旁路监看 LUT".into());
                    self.show_tool(Tool::Scopes, true);
                } else {
                    s.notice = Some("未找到 charts 测试片目录".into());
                }
            }

            prompt::Decision::Recover(index) if s.ready => {
                s.notice = Some(match s.notes.recover(index) {
                    Ok(()) => "批注已恢复".into(),
                    Err(e) => format!("{} · {e}", locale::tr("无法恢复该版本")),
                });
            }
            prompt::Decision::Clear => {
                if let Some(path) = s.queue.current() {
                    s.notice = Some(match s.notes.clear(path) {
                        Ok(()) => "已清空批注 · Ctrl+Z 撤销".into(),
                        Err(e) => e.to_string(),
                    });
                }
            }
            _ => return,
        }
        self.display_tick(true, false);
        self.refresh();
    }
    fn leaves_media(&self, a: Action) -> bool {
        match a {
            Prev => self.session.queue.previous_path().is_some(),
            Next => self.session.queue.next_path().is_some(),
            Pick(n) => self
                .session
                .queue
                .items()
                .get(n)
                .is_some_and(|p| Some(p.as_path()) != self.session.queue.current()),
            Open | Folder | Close | Quit | Stop => true,
            _ => false,
        }
    }
    fn action(&mut self, a: Action) {
        self.release_arrow(false);
        let replacing = self.leaves_media(a);
        if replacing || matches!(a, WriteNotes | ChartOpen(_) | Photo(_) | Reload | Pick(_)) {
            self.end_input(true);
        }
        if replacing && self.session.notes.dirty() {
            self.prompt(
                prompt::Decision::Leave(a),
                locale::tr("继续将放弃当前批注修改。点取消后可按 Ctrl+S 保存。").into_owned(),
            );
            return;
        }
        self.dispatch_action(a);
    }
    fn dispatch_action(&mut self, a: Action) {
        if matches!(a, ChannelView(_) | Interpret(_) | SetBackground(_)) {
            self.clear_plane();
        }
        self.hide_preview();
        self.v.entry = None;
        self.last_move = Instant::now();
        if !self.v.full {
            self.v.hidden = false;
        }
        if let Tab(p) = a
            && self.v.panel == p
        {
            return;
        }
        let s = &mut self.session;
        match a {
            ExportFrame => self.export_frame(),
            Create(op) => self.creator_action(op),
            AudioDock => self.show_tool(Tool::Audio, !self.displays.audio.open),
            LoudTarget => {
                let mut cfg = self.prefs;
                cfg[prefs::loud_target] = (cfg[prefs::loud_target] + 1) % 4;
                self.apply_prefs(cfg, false);
            }
            StudioToggle(i) => {
                let mut cfg = self.prefs;
                cfg[i] = if cfg.flag(i) { 0 } else { 1 };
                self.apply_prefs(cfg, false);
            }
            ChannelView(channel) => s.set_channel(channel, s.monitor.interpretation),
            Interpret(kind) => s.set_channel(inspect::Channel::Composite, kind),
            Pixel => {
                if s.ready && s.st.w > 0 {
                    if self.compare.is_some() {
                        s.notice = Some("请结束对比后取样".into());
                    } else if !s.st.pause {
                        s.m.set("pause", &Value::Flag(true));
                        s.notice = Some("已暂停 · 再按 X 取样".into());
                    } else {
                        s.monitor.probing = !s.monitor.probing;
                        s.monitor.probe = None;
                        self.tick();
                    }
                }
            }
            LutOpen => {
                if let Some(path) =
                    input::file_dialog(self.win, false, "Adobe CUBE LUT\0*.cube\0", "cube")
                {
                    s.notice = Some(match s.load_lut(path) {
                        Ok(()) => "已加载监看 LUT".into(),
                        Err(e) => e,
                    });
                }
            }
            LutSwitch => {
                if s.monitor.lut.is_some() {
                    s.monitor.enabled = !s.monitor.enabled;
                    s.monitor.apply(&s.m);
                    s.monitor.probe = None;
                    s.notice = Some(s.monitor.name());
                } else {
                    s.notice = Some("请先载入 .cube 文件".into());
                }
            }
            LutRemove => {
                s.monitor.enabled = false;
                s.monitor.lut = None;
                s.monitor.apply(&s.m);
                s.monitor.probe = None;
            }
            ChartOpen(i) => {
                if s.notes.dirty() {
                    self.prompt(
                        prompt::Decision::Chart(i),
                        locale::tr("切换素材将丢失未保存的批注。").into_owned(),
                    );
                } else {
                    self.confirmed(prompt::Decision::Chart(i));
                }
            }
            ScopeEngine => {
                if !s.scopes.frozen {
                    s.scopes.legacy = !s.scopes.legacy;
                    s.scopes.invalidate();
                }
            }
            ScopeDetails => s.scopes.details = !s.scopes.details,
            ScopeTarget => {
                if s.scopes.frozen {
                    s.notice = Some("请先恢复实时监看，再切换靶框".into());
                    return;
                }
                s.scopes.toggle_targets();
            }
            ScopeGain => {
                if s.scopes.frozen {
                    s.notice = Some("请先恢复实时监看，再调节轨迹亮度".into());
                    return;
                }
                s.scopes.gain = (s.scopes.gain + 1) % 3;
                s.scopes.invalidate();
            }
            ScopeHold => {
                s.scopes.frozen = !s.scopes.frozen;
                s.scopes.invalidate();
            }
            ScopeSelect(k) => {
                if s.scopes.single != k {
                    s.scopes.select(k);
                }
            }
            SequenceRate => {
                let items = menu::sequence_rates(s);
                self.show_menu(items)
            }
            SetSequenceRate(n) => self.sequence_rate(n),
            PassMenu => {
                let items = menu::passes(s);
                self.show_menu(items)
            }
            SelectPass(n) => s.select_pass(n),
            Review => self.show_menu(menu::review(self)),
            CompareOpen => {
                if let Some(file) = select_files(self.win).into_iter().next() {
                    self.compare_file(file);
                }
            }
            CompareMode(mode) => {
                if let Some(b) = self.compare.as_mut() {
                    b.mode = mode;
                    self.compare_tick();
                }
            }
            CompareFlip => {
                if let Some(b) = self.compare.as_mut() {
                    b.mode = if b.mode == compare::Mode::B {
                        compare::Mode::A
                    } else {
                        compare::Mode::B
                    };
                    self.compare_tick();
                }
            }
            Zoom(n) => {
                if self.creator.actual.take().is_some() {
                    self.session
                        .m
                        .set("video-zoom", &Value::Double(review_tools::ZOOMS[n].log2()));
                }
                let mut cfg = self.prefs;
                cfg[prefs::video_zoom] = n;
                self.apply_prefs(cfg, false);
                self.reset_pan();
                self.session.notice = Some(format!("{:.0}%", review_tools::ZOOMS[n] * 100.));
            }
            ScanQc | BatchQc => self.analyze_clip(a == BatchQc),
            StepQc(_) | CancelQc | PauseQc | ExportQc | GoQc(_) | CheckQc(_) => self.qc_action(a),
            SyncPeak => {
                let t = s.st.time();
                if let Some(peak) = s.studio.peak_near(t) {
                    let diff = peak - t;
                    s.notice = Some(format!(
                        "附近最强音峰  {}    {:+.0} ms   ·   {:+.2} 帧",
                        s.st.tc_label(peak),
                        diff * 1000.,
                        diff * s.st.fps
                    ));
                } else {
                    let mut cfg = self.prefs;
                    cfg[prefs::waveform] = 1;
                    self.apply_prefs(cfg, false);
                    self.session.notice = Some("请等待波形生成，在画面事件附近再次测量".into());
                }
            }
            CopyFrame => {
                self.v.review.copy = None;
                s.m.command(612, &["screenshot-raw", "video", "rgba"]);
            }
            TsRetry => s.retry_ts(),
            Program(index) => s.m.set("edition", &Value::Int(index as i64)),
            FilterQueue => {
                if self.v.panel != Panel::Queue {
                    self.action(List);
                }
                self.begin_input(input::Field::Search);
            }
            CompareItem(i) => {
                if let Some(path) = s.queue.items().get(i).cloned() {
                    self.compare_file(path);
                }
            }
            CompareStep(forward) => {
                if let Some(path) = self.adjacent_b(forward) {
                    self.compare_file(path);
                } else {
                    self.session.notice = Some("没有其他对比视频".into());
                }
            }
            CompareEnd => {
                self.session.quick.clear();
                self.compare = None;
                self.compare_tick();
            }
            Offset => {
                if self.compare.is_some() {
                    self.begin_input(input::Field::Offset);
                }
            }
            Pen(tool) => {
                self.pan.deselect();
                self.v.hide_ink = false;
                if self.compare.is_some() {
                    s.notice = Some("请先退出双片对比".into());
                } else {
                    self.v.pen = if self.v.pen == tool {
                        ink::Tool::Cursor
                    } else {
                        tool
                    };
                    if self.v.pen != ink::Tool::Cursor {
                        s.m.set("pause", &Value::Flag(true));
                    }
                }
            }
            PenColor(i) => self.recolor(i),
            History(redo) => {
                self.v.review.selected = None;
                self.pan.deselect();
                if let Some(tc) = s.st.timeline() {
                    let frame = tc.frame(s.st.clamp(s.st.time()));
                    if let Err(e) = s.notes.history(frame, redo) {
                        s.notice = Some(format!("批注仅保留在内存 · {e}"));
                    }
                    self.display_tick(false, false);
                }
            }
            DeleteNote(frame) => self.delete_note(frame, None),
            ReviewFile(export) => {
                if s.ready
                    && let Some(file) = s.queue.current()
                    && let Some(path) = input::file_dialog(
                        self.win,
                        export,
                        "PvPlayer Review\0*.pvreview\0",
                        "pvreview",
                    )
                {
                    s.notice = Some(
                        s.notes
                            .portable(file, &path, export)
                            .unwrap_or_else(|e| e.to_string()),
                    );
                }
            }
            NoteRange => {
                if s.ready
                    && let Some(tc) = s.st.timeline()
                {
                    let f = tc.frame(s.st.clamp(s.st.time()));
                    if let Some(a) = s.notes.start.take() {
                        self.begin_input(input::Field::Range(a.min(f), a.max(f)));
                    } else {
                        s.notes.start = Some(f);
                        s.notice = Some(format!("起点 #{f}   ·   移至结束帧再按 Shift+N"));
                    }
                }
            }
            EditNote(frame) => self.begin_input(input::Field::Note(frame)),
            WriteNotes if s.ready || s.notes.dirty() => {
                s.notice = Some(match s.notes.manual() {
                    Ok(()) => "批注已保存".into(),
                    Err(e) => format!("{} · {e}", locale::tr("保存失败")),
                });
            }
            WriteNotes => {}
            ShowInk => {
                self.v.hide_ink = !self.v.hide_ink;
                self.pan.deselect();
                self.display_tick(false, false);
            }
            RecoverNotes(n) => {
                if s.ready {
                    self.prompt(
                        prompt::Decision::Recover(n),
                        locale::tr("将用所选版本替换当前素材的批注。").into_owned(),
                    );
                }
            }
            StepNote(next) => {
                if let Some(tc) = s.st.timeline()
                    && let Some((i, frame)) = s.notes.step(tc.frame(s.st.time()), next)
                {
                    self.v.note_offset = i;
                    self.v.review.line = 0;
                    self.action(NoteAt(frame));
                }
            }
            LoopNote(f) => {
                self.v.review.only = false;
                if let Some(tc) = s.st.timeline()
                    && let Some(n) = s.notes.items.iter().find(|n| n.frame == f)
                {
                    let pad = self.v.review.padding(s.st.fps);
                    let f = f.saturating_sub(pad);
                    let end = n.end.saturating_add(1 + pad).min(tc.frame(s.st.dur));
                    if s.st
                        .a
                        .zip(s.st.b)
                        .is_some_and(|(a, b)| tc.frame(a) == f && tc.frame(b) == end)
                    {
                        self.action(Point(2));
                    } else {
                        let start = tc.seconds(f);
                        s.m.set("ab-loop-a", &Value::Double(start));
                        s.m.set("ab-loop-b", &Value::Double(tc.seconds(end)));
                        s.seek(start);
                        s.m.set("pause", &Value::Flag(false));
                    }
                }
            }
            AddNote => {
                if s.ready
                    && let Some(tc) = s.st.timeline()
                {
                    let frame = tc.frame(s.st.clamp(s.st.time()));
                    self.begin_input(input::Field::Note(frame));
                }
            }
            NoteAt(frame) | NoteRow(frame) | Marker(frame) => {
                self.v.ruler.follow();
                if let Some(tc) = s.st.timeline() {
                    s.m.set("pause", &Value::Flag(true));
                    s.seek(tc.seconds(frame));
                }
            }
            DeleteNotes => {
                if !s.notes.items.is_empty() && s.queue.current().is_some() {
                    let detail = format!(
                        "{}  {}      {}  {}\n{}",
                        locale::tr("批注"),
                        s.notes.items.len(),
                        locale::tr("标记"),
                        s.notes.items.iter().map(|n| n.marks.len()).sum::<usize>(),
                        locale::tr("可按 Ctrl+Z 撤销。原视频不会改变。")
                    );
                    self.prompt(prompt::Decision::Clear, detail);
                }
            }
            SaveReport => {
                if let Some(job) = &self.v.report {
                    job.cancel();
                } else if s.ready
                    && !s.notes.items.is_empty()
                    && let Some(path) = input::feedback(self.win, s, "HTML\0*.html\0", "html")
                    && let Some(report) = report::Report::new(s)
                {
                    match report.start(path) {
                        Ok(job) => {
                            self.v.report = Some(job);
                            s.notice = Some("正在导出图文报告".into());
                        }
                        Err(e) => s.notice = Some(e.to_string()),
                    }
                }
            }
            TimeScale(op) => {
                if s.st.dur > 0. {
                    self.v.ruler.change(
                        op,
                        (s.st.time() / s.st.dur).clamp(0., 1.),
                        s.st.dur * s.st.frame_rate().max(1.),
                    );
                }
            }
            Lane => {}
            ReviewOp(op) => self.review_action(op),
            ColorStrip => {
                s.strip_enabled = !s.strip_enabled;
                self.prefs[prefs::strip] = s.strip_enabled as usize;
                s.notice = Some(
                    if s.strip_enabled {
                        "色带已开启 · 后台渐进采样"
                    } else {
                        "色带已隐藏"
                    }
                    .into(),
                );
            }
            ClearCache => {
                preview::clear_strips();
                self.preview = Default::default();
                s.strip = Default::default();
                s.quick = Default::default();
                s.studio = Default::default();
                studio::clean(self.prefs);
                s.notice = Some("已清空预览、代理与色带缓存".into());
            }
            Open => s.open(select_files(self.win)),
            Folder => s.open(select_folder(self.win)),
            Reload => s.start(s.queue.cursor()),
            Stop => s.stop(),
            Options(page) => prefs::open(self.win, self.prefs, page),
            Menu => self.show_menu(menu::root(self)),
            Color | Speed | Alpha => self.show_menu(menu::choices(self, a)),
            SetRate(i) => {
                let v = RATES[i];
                self.prefs[prefs::speed] = i;
                s.configure_audio(self.prefs, Some(v));
            }
            SetColor(i) | SetBackground(i) | Aspect(i) => {
                let mut cfg = self.prefs;
                let k = match a {
                    SetColor(_) => prefs::color,
                    SetBackground(_) => prefs::alpha,
                    _ => prefs::ratio,
                };
                cfg[k] = i;
                self.apply_prefs(cfg, false);
            }
            Rotate | Hardware | SubToggle | Deband => {
                let mut cfg = self.prefs;
                let k = match a {
                    Rotate => prefs::rotate,
                    Hardware => prefs::hw,
                    SubToggle => prefs::sub,
                    _ => prefs::deband,
                };
                cfg[k] = (cfg[k] + 1) % if a == Rotate { 4 } else { 2 };
                self.apply_prefs(cfg, false);
            }
            Step(n) if s.ready => {
                s.jump(
                    self.prefs.step() * n as f64,
                    self.compare.is_none()
                        && self.creator.shader.is_none()
                        && self.creator.actual.is_none(),
                );
                self.display_tick(false, false);
            }
            Gain(n) => s.volume(s.st.vol + self.prefs.gain() * n as f64),
            Size(n) => self.resize_video(n),
            Jump if s.single_image() => {}
            Jump => self.begin_address(),
            Capture(display) if s.ready => {
                if let Some(file) = input::file_dialog(self.win, true, "PNG 图像\0*.png\0", "png")
                {
                    s.m.command(
                        702,
                        &[
                            "screenshot-to-file",
                            &file.to_string_lossy(),
                            if display { "window" } else { "video" },
                        ],
                    );
                }
            }
            Point(i) => {
                for (j, k) in ["ab-loop-a", "ab-loop-b"].iter().enumerate() {
                    if i == 2 {
                        s.m.set(k, &Value::Str("no".into()));
                    } else if j == i {
                        s.m.set(k, &Value::Double(s.st.time()));
                    }
                }
            }
            VideoTrack(id) => s.m.set("vid", &Value::Str(id.to_string())),
            Chapter(i) => s.m.set("chapter", &Value::Str(i.to_string())),
            LoopAB => s.m.command(1, &["ab-loop"]),
            SubShift(0) => s.m.set("sub-delay", &Value::Double(0.)),
            SubShift(n) => {
                s.m.command(1, &["add", "sub-delay", &(n as f64 * 0.5).to_string()])
            }
            SelectTrack(sub, id) => {
                s.m.set(
                    if sub { "sid" } else { "aid" },
                    &Value::Str(if id == 0 { "no".into() } else { id.to_string() }),
                );
                if sub && id > 0 {
                    s.m.set("sub-visibility", &Value::Flag(true));
                    self.prefs[prefs::sub] = 1;
                }
            }
            About => prefs::open(self.win, self.prefs, prefs::ABOUT),
            Frameless => {
                let mut cfg = self.prefs;
                cfg[prefs::frameless] = usize::from(!self.v.frameless);
                self.apply_prefs(cfg, false);
            }
            Time => {
                self.v.tc_mode = (self.v.tc_mode + 1) % 3;
                self.prefs[prefs::tc] = self.v.tc_mode;
                self.session.notice = Some(
                    [
                        "播放进度",
                        "源时码 · 无源标记时从零计算",
                        "片内帧时码 · 从零计算",
                    ][self.v.tc_mode]
                        .into(),
                );
            }
            Screen if !self.prefs.flag(prefs::click) && s.ready => {}
            Screen if s.queue.is_empty() => self.action(Open),
            Play if s.queue.is_empty() => self.action(Open),
            Screen | Play if s.single_image() => {}
            Screen | Play => s.toggle(),
            Pin => unsafe {
                self.v.pinned = !self.v.pinned;
                self.prefs[prefs::pin] = self.v.pinned as usize;
                SetWindowPos(
                    self.win,
                    if self.v.pinned {
                        HWND_TOPMOST
                    } else {
                        HWND_NOTOPMOST
                    },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            },
            Full => self.fullscreen(),
            Min => unsafe {
                ShowWindow(self.win, SW_MINIMIZE);
            },
            Max if !self.v.full => unsafe {
                ShowWindow(
                    self.win,
                    if self.v.maximized {
                        SW_RESTORE
                    } else {
                        SW_MAXIMIZE
                    },
                );
            },
            Close => self.close_window(),
            Quit => unsafe { PostQuitMessage(0) },
            Mute => s.toggle_mute(),
            Photo(next) => {
                let decision = prompt::Decision::Photo(next);
                if s.notes.dirty() {
                    self.prompt(
                        decision,
                        locale::tr("切换素材将丢失未保存的批注。").into_owned(),
                    );
                } else {
                    self.confirmed(decision);
                }
            }
            BackFrame | ForwardFrame => s.step(a == BackFrame),
            Prev if s.queue.previous_path().is_some() => s.start(s.queue.cursor() - 1),
            Next if s.queue.next_path().is_some() => s.start(s.queue.cursor() + 1),
            Prev | Next => s.notice = Some("已到列表边界".into()),
            Pick(n) => s.start(n),
            FloatScope => self.toggle_attached(Tool::Scopes),
            Scopes => self.show_tool(Tool::Scopes, !self.displays.scopes.open),
            Tab(panel) => self.select_panel(panel),
            List | Info | QualityPanel | NotesPanel | Hide => {
                let panel = match a {
                    List => Panel::Queue,
                    Info => Panel::Media,
                    NotesPanel => Panel::Notes,
                    QualityPanel => Panel::Quality,
                    _ => Panel::None,
                };
                self.select_panel(if self.v.panel == panel {
                    Panel::None
                } else {
                    panel
                });
            }
            Repeat => {
                s.repeat = !s.repeat;
                self.prefs[prefs::repeat] = s.repeat as usize;
                s.m.set(
                    "loop-file",
                    &Value::Str(if s.repeat { "inf" } else { "no" }.into()),
                );
                s.notice = Some(
                    if s.repeat {
                        "单曲循环开启"
                    } else {
                        "单曲循环关闭"
                    }
                    .into(),
                )
            }
            _ => {}
        }
        if matches!(
            a,
            ChannelView(_)
                | Interpret(_)
                | LutSwitch
                | LutOpen
                | LutRemove
                | SetBackground(_)
                | SetColor(_)
                | Deband
                | Rotate
                | Aspect(_)
                | SubToggle
        ) {
            self.session.scopes.invalidate();
        }
        self.last_move = Instant::now();
        self.layout();
        self.refresh();
    }
    fn key(&mut self, key: usize, repeat: bool) {
        if self.creator.preview && self.v.entry.is_none() && matches!(key, 27 | 32) {
            if !repeat {
                self.action(Quit);
            }
            return;
        }
        if let Some(digits) = self.v.entry.as_mut() {
            match key {
                27 => {
                    self.v.entry = None;
                }
                8 => {
                    digits.pop();
                }
                48..=57 | 96..=105
                    if digits.len() < 9 && (digits.len() < 8 || self.session.st.fps >= 100.) =>
                {
                    digits.push((b'0' + (key % 48) as u8) as char)
                }
                13 => {
                    let target = self
                        .session
                        .st
                        .timeline()
                        .and_then(|tc| {
                            if self.v.tc_mode == 2 {
                                tc.relative()
                            } else {
                                tc
                            }
                            .address(digits)
                        })
                        .filter(|t| *t < self.session.st.dur);
                    self.v.entry = None;
                    if let Some(t) = target {
                        self.session.seek(t)
                    } else {
                        self.session.notice = Some("时码无效或超出片段范围".into());
                    }
                }
                _ => {}
            }
            self.refresh();
            return;
        }
        if key == 46
            && !repeat
            && let Some((f, i, _)) = self.selected()
        {
            self.delete_note(f, Some(i));
            return;
        }
        let down = |v| !cfg!(test) && unsafe { GetKeyState(v) < 0 };
        self.shortcut(key, repeat, down(17), down(16), down(18));
    }
    fn shortcut(&mut self, key: usize, repeat: bool, ctrl: bool, shift: bool, alt: bool) {
        let physical = key;
        let (key, ctrl, shift, alt) = self.prefs.resolve(key, ctrl, shift, alt);
        if !ctrl
            && !shift
            && !alt
            && matches!(key, 37 | 39 | 100 | 102)
            && self.session.ready
            && self.session.st.w > 0
            && !self.session.single_image()
            && !self.session.scrubbing
            && self.input.is_none()
        {
            if !repeat {
                self.press_arrow(physical, matches!(key, 37 | 100));
            }
            return;
        }
        // Repetition belongs to the resolved action. R adjusts contrast,
        // but Shift+R toggles looping and must fire only once.
        let continuous = matches!(key, 37..=40 | 219 | 221)
            || (!ctrl
                && !alt
                && !shift
                && matches!(
                    key,
                    68 | 70 | 87 | 69 | 82 | 84 | 89 | 85 | 73 | 79 | 88 | 67 | 188 | 190
                ));
        if repeat && !continuous {
            return;
        }
        self.last_move = Instant::now();
        let s = &mut self.session;
        if self.prefs[prefs::control] == 1 && !shift && !ctrl && !alt && matches!(key, 74..=76) {
            if key != 75 {
                s.m.set(
                    "play-direction",
                    &Value::Str(if key == 74 { "backward" } else { "forward" }.into()),
                );
            }
            s.m.set("pause", &Value::Flag(key == 75));
            return;
        }
        let a = match key {
            67 if ctrl && shift && !alt => CopyFrame,
            67 if ctrl && !shift => Create(creator::Op::Copy(!alt)),
            192 if !ctrl && !shift && !alt && self.compare.is_some() => Create(creator::Op::Peek),
            73 | 79 if self.prefs[prefs::control] == 1 && !ctrl && !alt => {
                Point(if shift { 2 } else { usize::from(key == 79) })
            }
            32 if s.single_image() && !ctrl && !alt => return,
            70 if ctrl && !alt && !shift => FilterQueue,
            37 | 39 if ctrl || shift => {
                let delta = if key == 37 { -1 } else { 1 };
                let amount = if ctrl && shift {
                    1
                } else if ctrl && alt {
                    300
                } else if shift {
                    60
                } else {
                    30
                };
                s.m.command(
                    1,
                    &[
                        "seek",
                        &(delta * amount).to_string(),
                        if ctrl && shift {
                            "relative+keyframes"
                        } else {
                            "relative+exact"
                        },
                    ],
                );
                Blank
            }
            219 | 221 if s.ready => {
                let set = |name: &str, v: Option<f64>| match v {
                    Some(t) => s.m.set(name, &Value::Double(t.clamp(0., s.st.dur))),
                    None => s.m.set(name, &Value::Str("no".into())),
                };
                for (i, (name, value)) in [("ab-loop-a", s.st.a), ("ab-loop-b", s.st.b)]
                    .into_iter()
                    .enumerate()
                {
                    if (ctrl && alt) || i == usize::from(key == 221) {
                        let v = if ctrl || alt {
                            value.map(|t| {
                                t + if (alt && !ctrl) || (alt && key == 221) {
                                    0.1
                                } else {
                                    -0.1
                                }
                            })
                        } else if shift {
                            None
                        } else {
                            Some(s.st.time())
                        };
                        set(name, v);
                    }
                }
                Blank
            }
            8 if s.ready => {
                s.seek(if ctrl {
                    s.st.dur * 0.5
                } else if shift {
                    (s.st.dur - 30.).max(0.)
                } else {
                    0.
                });
                Blank
            }
            49..=52 if alt && !ctrl => SetBackground(key - 49),
            65 if shift && !ctrl && !alt => {
                ChannelView(if s.monitor.channel == inspect::Channel::AlphaOnly {
                    inspect::Channel::Composite
                } else {
                    inspect::Channel::AlphaOnly
                })
            }
            13 if alt => Full,
            72 if alt => SubToggle,
            75 if alt => Rotate,
            65 | 76 | 86 if alt => {
                s.m.command(
                    1,
                    &[
                        "cycle",
                        match key {
                            65 => "aid",
                            76 => "sid",
                            _ => "vid",
                        },
                    ],
                );
                Blank
            }
            79 if alt => Open,
            69 if ctrl && alt => Capture(true),
            _ if alt => return,
            83 if ctrl && !shift => WriteNotes,
            46 if !repeat && self.v.review.selected.is_some() => {
                DeleteNote(self.v.review.selected.take().unwrap())
            }
            90 | 89
                if ctrl && (self.v.panel == Panel::Notes || self.v.review.selected.is_some()) =>
            {
                History(shift || key == 89)
            }
            27 if self.v.full => Full,
            27 if self.prefs[prefs::esc_behavior] == 0 => Close,
            78 if ctrl => NotesPanel,
            38 | 40 if ctrl && !shift && self.v.panel == Panel::Notes => StepNote(key == 40),
            48 if ctrl && !shift => Zoom(0),
            38 | 40 if ctrl && !shift && self.v.panel == Panel::Quality => StepQc(key == 40),
            33 | 34 if ctrl && !shift && self.compare.is_some() => CompareStep(key == 34),
            33 | 34 if shift && !ctrl => {
                let Some(layers) = s.seq.as_ref().and_then(|q| q.layers.as_ref()) else {
                    return;
                };
                let count = layers.list.len();
                if count < 2 {
                    return;
                }
                let next = (layers.selected + if key == 34 { 1 } else { count - 1 }) % count;
                SelectPass(next)
            }
            88 if ctrl && shift => Pixel,
            69 if ctrl => Capture(false),
            71 if ctrl => {
                self.show_menu(menu::captures());
                return;
            }
            66 if ctrl => Frameless,
            112 if ctrl => Info,
            84 if ctrl => Pin,
            89 if ctrl => Reload,
            79 if ctrl => Open,
            73 if ctrl => {
                let mut cfg = self.prefs;
                cfg[prefs::deinterlace] = (cfg[prefs::deinterlace] + 1) % 3;
                self.apply_prefs(cfg, false);
                return;
            }
            13 if ctrl => Full,
            _ if ctrl => return,
            87 if shift && !ctrl && !alt => StudioToggle(prefs::waveform),
            77 if shift && !ctrl && !alt => AudioDock,
            121 if shift => Menu,
            66 if shift => CompareOpen,
            86 if shift => CompareFlip,
            71 if shift => SetBackground((s.back as usize + 1) % 4),
            84 if shift => Time,
            85 if shift => LutSwitch,
            75 if shift => ColorStrip,
            72 if shift => Color,
            82 if shift => Repeat,
            78 if shift => NoteRange,
            78 => AddNote,
            119 if shift => QualityPanel,
            119 => Review,
            120 if shift => FloatScope,
            120 => Scopes,

            113 => Folder,
            114 => Open,
            115 => Stop,
            116 => Options(0),
            117 => List,
            118 => Options(9),
            93 => Menu,
            71 => Jump,
            36 | 35 => {
                s.m.command(1, &["sub-seek", if key == 36 { "-1" } else { "1" }]);
                Blank
            }
            49..=52 => Size([50, 100, 150, 200][key - 49]),
            53..=55 => Max,
            90 | 88 | 67 | 187 | 189 => {
                let rate = match key {
                    90 if (s.requested_rate - 1.).abs() < 0.001 => {
                        self.before_rate.take().unwrap_or(1.)
                    }
                    90 => {
                        self.before_rate = Some(s.requested_rate);
                        1.
                    }
                    _ => {
                        ((s.requested_rate * 10.).round()
                            + if matches!(key, 67 | 187) { 1. } else { -1. })
                        .clamp(2., 40.)
                            / 10.
                    }
                };
                s.configure_audio(self.prefs, Some(rate));
                s.notice = Some(format!("播放速度    {rate:.1}×"));
                Blank
            }
            81 => {
                for k in ["brightness", "contrast", "saturation", "hue", "gamma"] {
                    s.m.set(k, &Value::Str("0".into()));
                }
                for k in [
                    prefs::brightness,
                    prefs::contrast,
                    prefs::saturation,
                    prefs::gamma,
                ] {
                    self.prefs[k] = 2;
                }
                s.scopes.invalidate();
                s.notice = Some("图像属性已复位".into());
                Blank
            }
            87 | 69 | 82 | 84 | 89 | 85 | 73 | 79 => {
                let (field, name) = match key {
                    87 | 69 => ("brightness", "亮度"),
                    82 | 84 => ("contrast", "对比度"),
                    89 | 85 => ("saturation", "饱和度"),
                    _ => ("hue", "色相"),
                };
                let d = if matches!(key, 87 | 82 | 89 | 73) {
                    "-1"
                } else {
                    "+1"
                };
                s.m.command(1, &["add", field, d]);
                s.scopes.invalidate();
                s.notice = Some(format!("{name}  {d}"));
                Blank
            }
            32 => Play,
            13 => Full,
            77 => Mute,
            9 => Info,
            68 => BackFrame,
            70 => ForwardFrame,
            188 => SubShift(1),
            190 => SubShift(-1),
            191 => SubShift(0),
            33 => Prev,
            34 => Next,
            27 if self.prefs[prefs::esc_behavior] == 1 => Close,
            27 if self.prefs[prefs::esc_behavior] == 2 => Stop,
            27 if self.prefs[prefs::esc_behavior] == 3 => Min,
            27 if self.v.panel != Panel::None => Hide,
            27 if self.displays.scopes.open || self.displays.audio.open => {
                self.displays.last_action()
            }
            27 if self.compare.is_some() => CompareEnd,
            27 if self.v.frameless => Frameless,

            37 => Step(-1),
            39 => Step(1),
            38 | 40 if !ctrl && !shift && !alt && s.single_image() => Photo(key == 40),
            38 => Gain(1),
            40 => Gain(-1),
            220 => LoopAB,
            66 => {
                self.show_menu(menu::loops());
                return;
            }
            72 => {
                let items = menu::bookmarks(s);
                self.show_menu(items);
                return;
            }
            75 => {
                self.show_menu(menu::captures());
                return;
            }
            83 => Options(5),
            86 => {
                self.show_menu(menu::videos(self));
                return;
            }
            76 | 65 => {
                self.show_menu(menu::tracks(self, key == 76));
                return;
            }
            _ => return,
        };
        self.action(a)
    }
    fn leave_pointer(&mut self) {
        self.v.bottom = false;
        self.v.topbar = false;
        self.pointer = None;
        self.v.mouse = (-1, -1);
        self.v.hover = None;
        self.hide_preview();
        self.refresh();
    }
    fn update_mouse_position(&mut self, pos: (i32, i32)) {
        self.v.mouse = (
            (pos.0 as f32 / self.v.scale) as i32,
            (pos.1 as f32 / self.v.scale) as i32,
        );
    }
    fn mouse(&mut self, l: isize, buttons: usize, releasing: bool) {
        let pos = xy(l);
        self.update_mouse_position(pos);
        self.last_move = Instant::now();
        if self.cursor_idle {
            self.cursor_idle = false;
            unsafe {
                SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
            }
        }
        if self.v.full
            && self.v.drag == Blank
            && self.v.edit_note.is_none()
            && !self.v.search_active
        {
            let y = self.v.mouse.1;
            let top = (0..if self.v.topbar { 46 } else { 6 }).contains(&y);
            let bottom = y
                >= self.v.h
                    - if self.v.bottom {
                        self.v.bottom_height()
                    } else {
                        6
                    }
                && y < self.v.h;
            if (top, bottom) != (self.v.topbar, self.v.bottom) {
                self.v.topbar = top;
                self.v.bottom = bottom;
                self.timer = 16;
                unsafe {
                    SetTimer(self.win, 1, 16, None);
                }
                self.v.controls(!bottom);
                if self.v.slide > 0. && self.v.slide < 1. {
                    self.chrome.request(self.win);
                }
                self.layout();
                self.refresh();
            }
        }
        if self.v.hidden && !self.v.full {
            self.v.hidden = false;
            self.timer = 16;
            unsafe {
                SetTimer(self.win, 1, 16, None);
                SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
            }
            self.refresh();
            self.layout();
        }
        match self.v.drag {
            Divider => {
                if let Some(b) = self.compare.as_mut() {
                    b.split = (self.v.mouse.0 as f64 / self.v.viewport().2.max(1) as f64)
                        .clamp(0.01, 0.99);
                    self.v.wipe = Some(b.split);
                    self.layout();
                    self.refresh();
                }
            }
            Seek => {
                let dur = self.session.st.dur;
                // Use the modifier snapshot carried by this mouse message.
                // A delayed event must not inherit Shift from a later keystroke.
                const MK_SHIFT: usize = 4;
                if buttons & MK_SHIFT != 0 || releasing && self.fine.is_some() {
                    let (x, t) = *self.fine.get_or_insert((self.v.mouse.0, self.v.seek));
                    let step = 1.
                        / (self.session.st.fps.max(1.)
                            * [1., 2., 4.][self.prefs[prefs::precision]]);
                    self.v.seek = self.session.st.snap(t + (self.v.mouse.0 - x) as f64 * step);
                } else {
                    self.fine = None;
                    let t = self.v.fraction(Seek) * dur;
                    self.v.seek =
                        self.session
                            .st
                            .snap(if buttons & 8 != 0 { self.magnet(t) } else { t });
                }
                if !releasing && self.prefs.flag(prefs::live) {
                    let was_preview = self.session.quick.visible();
                    self.scrub_pair();
                    if was_preview || self.session.quick.visible() {
                        self.display_tick(false, false);
                    }
                    if self.compare.is_some() {
                        self.compare_tick();
                    }
                }
            }
            Volume => self.session.volume(self.v.fraction(Volume) * 100.),
            _ => {}
        }
    }
    fn event(&mut self, msg: u32, w: usize, l: isize) -> Option<isize> {
        unsafe {
            if self.arrow.is_some() {
                // A rewind owns a scrub session. Its key repeats must never
                // fall through to the regular Step action during that scrub.
                if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN)
                    && l & (1 << 30) != 0
                    && self.arrow.is_some_and(|a| a.matches(w))
                {
                    return Some(0);
                }
                if matches!(msg, WM_KEYUP | WM_SYSKEYUP) && self.arrow.is_some_and(|a| a.matches(w))
                {
                    self.release_arrow(true);
                    return Some(0);
                }
                if matches!(
                    msg,
                    WM_KILLFOCUS | WM_CANCELMODE | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_DROPFILES
                ) || matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) && l & (1 << 30) == 0
                {
                    self.release_arrow(false);
                }
            }
            let msg = if matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
                let now = GetMessageTime() as u32;
                let last = self.press.replace(now);
                if msg == WM_LBUTTONDBLCLK
                    && (matches!(
                        self.v.hit(),
                        NoteRow(_) | DeleteNote(_) | EditNote(_) | Tab(_)
                    ) || (timeline::double(last, now, GetDoubleClickTime())
                        && self.tool() == ink::Tool::Cursor))
                {
                    msg
                } else {
                    WM_LBUTTONDOWN
                }
            } else {
                msg
            };

            match msg {
                lifecycle::TRAY => {
                    self.tray_action(l as u32);
                    return Some(0);
                }
                lifecycle::RETIRE => {
                    return Some(if self.retire_idle() { 1 } else { 2 });
                }
                lifecycle::RESTORE => {
                    if self.yield_cold_window() {
                        return Some(0);
                    }
                    if self.life.idle.is_some() {
                        self.wake_window();
                        return Some(1);
                    }
                    return Some(0);
                }
                WM_CLOSE => {
                    self.action(Close);
                    return Some(0);
                }
                _ => {}
            }
            // Wheel messages carry screen coordinates. Route using this event's
            // position even if no mouse-move was delivered after a layout change.
            let mut pos = xy(l);
            if msg == WM_MOUSEWHEEL {
                let mut p = POINT { x: pos.0, y: pos.1 };
                if ScreenToClient(self.win, &mut p) == 0 {
                    return Some(0);
                }
                pos = (p.x, p.y);
                self.update_mouse_position(pos);
                if w & 8 != 0
                    && (self.v.drag == Seek || matches!(self.v.hit(), Seek | Marker(_) | NoteAt(_)))
                {
                    return Some(0);
                }
            }
            if self.v.review.drag.is_none() && self.pan_event(msg, w, pos) {
                return Some(0);
            }
            if msg == WM_COPYDATA {
                return Some(integration::accept(l, self));
            }
            if let Some(popup) = self.popup.as_mut() {
                match popup.event(msg, w) {
                    menu::Response::Pass => {}
                    menu::Response::Eat => return Some(0),
                    menu::Response::End(action) => {
                        self.popup = None;
                        if GetCapture() == self.win {
                            ReleaseCapture();
                        }
                        if let Some(a) = action {
                            self.action(a);
                        }
                        self.v.mouse = (-1, -1);
                        self.refresh();
                        if matches!(
                            msg,
                            WM_KEYDOWN
                                | WM_LBUTTONDOWN
                                | WM_RBUTTONDOWN
                                | WM_LBUTTONUP
                                | WM_RBUTTONUP
                        ) {
                            return Some(0);
                        }
                    }
                }
            }
            match msg {
                WM_MOVE => self.sync_tools(false),
                WM_DISPLAYCHANGE => {
                    self.displays.reset_anchor();
                    self.sync_tools(false);
                }
                WM_SIZE => {
                    self.layout();
                    self.layout_input();
                    self.refresh();
                }
                CHROME_FRAME => {
                    self.chrome.pending = false;
                    if self.v.full && self.v.slide > 0. && self.v.slide < 1. {
                        self.tick();
                    }
                }
                WAKE | WM_TIMER => self.tick(),
                WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
                    skin::select(self.prefs[prefs::appearance]);
                    skin::frame(self.win, false);
                    skin::frame(self.popup_win, true);
                    self.displays.restyle();
                    self.hide_preview();
                    self.refresh();
                    self.v.motion = self.prefs.flag(prefs::motion) && motion_allowed()
                }
                MOUSE_LEAVE => {
                    if self.v.drag != Blank {
                        return Some(0);
                    }
                    self.leave_pointer();
                }
                WM_PAINT => self.paint(),
                WM_NCHITTEST => {
                    let (x, y) = xy(l);
                    let mut p = POINT { x, y };
                    ScreenToClient(self.win, &mut p);
                    let (x, y) = (
                        (p.x as f32 / self.v.scale) as i32,
                        (p.y as f32 / self.v.scale) as i32,
                    );
                    let v = &self.v;
                    let edge = if v.full || v.maximized { 0 } else { 6 };
                    let hit = match (x < edge, x >= v.w - edge, y < edge, y >= v.h - edge) {
                        (true, _, true, _) => HTTOPLEFT,
                        (_, true, true, _) => HTTOPRIGHT,
                        (true, _, _, true) => HTBOTTOMLEFT,
                        (_, true, _, true) => HTBOTTOMRIGHT,
                        (true, _, _, _) => HTLEFT,
                        (_, true, _, _) => HTRIGHT,
                        (_, _, true, _) => HTTOP,
                        (_, _, _, true) => HTBOTTOM,
                        _ if !v.full
                            && y < if v.frameless { 30 } else { 46 }
                            && !v.hits.iter().any(|(r, a)| *a != Screen && r.hit((x, y))) =>
                        {
                            HTCAPTION
                        }
                        _ => HTCLIENT,
                    };
                    return Some(hit as isize);
                }
                WM_SETCURSOR if l as u16 == HTCLIENT as u16 => {
                    let hand = !matches!(self.v.hit(), Blank | Screen);
                    SetCursor(if self.cursor_idle {
                        null_mut()
                    } else {
                        LoadCursorW(
                            null_mut(),
                            if self.v.hit() == Screen && self.tool() != ink::Tool::Cursor {
                                IDC_CROSS
                            } else if hand {
                                IDC_HAND
                            } else if self.v.hit() == Screen
                                && self.prefs.flag(prefs::video_zoom)
                                && self.compare.is_none()
                            {
                                IDC_SIZEALL
                            } else {
                                IDC_ARROW
                            },
                        )
                    });
                    return Some(1);
                }
                WM_SYSKEYDOWN
                    if self.v.review.drag.is_none()
                        && (matches!(
                            w,
                            49..=52
                                | 13
                                | 72
                                | 75
                                | 65
                                | 76
                                | 86
                                | 79
                                | 69
                                | 37
                                | 39
                                | 121
                                | 219
                                | 221
                        ) || self.prefs.custom_alt(
                            w,
                            GetKeyState(17) < 0,
                            GetKeyState(16) < 0,
                        )) =>
                {
                    self.key(w, l & (1 << 30) != 0)
                }
                WM_KEYUP if w == 192 => self.end_peek(),
                WM_XBUTTONDOWN if self.session.single_image() && self.input.is_none() => {
                    self.action(Photo((w >> 16) == 2));
                    return Some(1);
                }
                WM_KEYUP if w == 88 && self.session.monitor.probing => {
                    self.session.monitor.probing = false;
                    self.session.monitor.probe = None;
                    self.tick();
                    self.refresh();
                }
                WM_KEYDOWN | WM_SYSKEYDOWN if self.v.review.drag.is_some() => {
                    if w == 27 {
                        self.v.review.drag = None;
                        self.hide_preview();
                        ReleaseCapture();
                        self.refresh();
                    }
                }
                WM_KEYDOWN => self.key(w, l & (1 << 30) != 0),
                WM_DROPFILES => {
                    self.v.entry = None;
                    self.hide_preview();
                    let mut pt = POINT::default();
                    let client = DragQueryPoint(w as HDROP, &mut pt) != 0;
                    let paths = dropped(w as HDROP);
                    DragFinish(w as HDROP);
                    self.receive(paths, client, pt);
                    self.refresh();
                }
                WM_RBUTTONUP if matches!(self.v.hit(), Marker(_)) => {
                    if let Marker(f) = self.v.hit() {
                        self.v.review.selected = Some(f);
                        self.show_menu(menu::marker(self, f));
                    }
                }
                WM_RBUTTONUP if self.leave_annotation_tool() => (),
                WM_RBUTTONUP | WM_NCRBUTTONUP => self.action(Menu),
                WM_MOUSEMOVE => {
                    if self.v.review.drag.is_some() {
                        self.mouse(l, w, false);
                        self.move_marker(w & 4 != 0);
                        self.update_preview();
                        self.refresh();
                        return Some(0);
                    }
                    if let Some((i, (a, b))) = self.creator.pick {
                        let (x, y) = xy(l);
                        if w & 1 == 0
                            || (x - a).abs().max((y - b).abs())
                                >= GetSystemMetrics(SM_CXDRAG).max(4)
                        {
                            self.creator.pick = None;
                            ReleaseCapture();
                            if w & 1 != 0 {
                                self.creator.outgoing = self.session.queue.items().get(i).cloned();
                            }
                        }
                        return Some(0);
                    }
                    // Moving a child video HWND can synthesize WM_MOUSEMOVE at a stationary pointer.
                    if stationary(&mut self.pointer, xy(l), self.v.drag) {
                        return Some(0);
                    }
                    self.v.suppress_thumb = false;
                    let a = self.v.hit();
                    TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.win,
                        dwHoverTime: 0,
                    });
                    self.mouse(l, w, false);
                    if self.v.hit() != a {
                        self.v.hover_changed(a);
                        self.tooltip_shown = false;
                        if self.v.hit() != Seek && self.v.drag != Seek {
                            self.hide_preview();
                        }
                        self.tick()
                    }
                    if self.v.panel == Panel::Media && self.v.mouse.0 >= self.v.w - self.v.side() {
                        self.refresh();
                    }
                    if self.session.monitor.probing {
                        self.inspect_tick();
                        self.refresh();
                    }
                    if self.v.hit() != a
                        || (self.v.hit() == Seek && self.v.drag == Blank)
                        || matches!(self.v.drag, Volume | Seek)
                    {
                        self.refresh_drag()
                    }
                }
                WM_LBUTTONDBLCLK => {
                    self.mouse(l, w, false);
                    if let NoteRow(frame) | Marker(frame) = self.v.hit() {
                        self.action(EditNote(frame));
                    } else if self.v.hit() == Screen && self.prefs.flag(prefs::double) {
                        if let Some(pause) = self.before_click.take() {
                            self.session.m.set("pause", &Value::Flag(pause));
                        }
                        if self.session.single_image() && self.prefs[prefs::photo_double] == 0 {
                            self.action(Create(creator::Op::Actual))
                        } else {
                            self.action(Full)
                        }
                    }
                }
                WM_LBUTTONDOWN => {
                    if self.input.is_some() {
                        self.mouse(l, w, false);
                        let to = self.v.hit();
                        let search = self.v.search_active;
                        self.end_input(true);
                        // Never replay a destructive click after the edited list reflows.
                        if matches!(
                            to,
                            Tab(_)
                                | Hide
                                | Play
                                | EditNote(_)
                                | NoteRow(_)
                                | WriteNotes
                                | Pen(_)
                                | PenColor(_)
                        ) || (search
                            && matches!(to,Pick(i) if i<self.session.queue.len() && (self.v.query.is_empty() || self.v.matches.contains(&i))))
                        {
                            self.action(to);
                        }
                        return Some(0);
                    }
                    SetFocus(self.win);
                    self.mouse(l, w, false);
                    let a = self.v.hit();
                    if matches!(a, Marker(_) | Lane) || a == Seek && GetKeyState(18) < 0 {
                        if self.start_marker(a, GetKeyState(18) < 0) {
                            self.hide_preview();
                            SetCapture(self.win);
                        }
                        return Some(0);
                    }
                    self.v.review.selected = None;
                    if let Pick(i) = a {
                        self.creator.pick = Some((i, xy(l)));
                        SetCapture(self.win);
                        return Some(0);
                    }
                    self.before_click =
                        (a == Screen && self.session.ready).then_some(self.session.st.pause);
                    if a == Time && w & 8 != 0 {
                        self.copy_stamp(w & 4 != 0);
                        return Some(0);
                    }
                    if matches!(a, Seek | Volume | Divider) {
                        self.hide_preview();
                        self.v.drag = a;
                        if a == Seek {
                            self.v.seek = self
                                .session
                                .st
                                .snap(self.v.fraction(Seek) * self.session.st.dur);
                            self.fine = None;
                            self.timer = 16;
                            SetTimer(self.win, 1, self.timer, None);
                            self.session.begin_drag();
                            self.v.toast = None;
                        }
                        SetCapture(self.win);
                        self.mouse(l, w, false);
                        self.refresh()
                    } else {
                        if self.v.motion && !matches!(a, Blank | Screen) {
                            self.v.feedback = Some((a, Instant::now()));
                            self.timer = 16;
                            SetTimer(self.win, 1, self.timer, None);
                            self.refresh();
                        }
                        self.pointer_tool = matches!(a, Scopes | AudioDock);
                        self.action(a);
                        self.pointer_tool = false;
                    }
                }
                WM_LBUTTONUP => {
                    if self.v.review.drag.is_some() {
                        self.mouse(l, w, false);
                        self.move_marker(w & 4 != 0);
                        let d = self.v.review.drag.take().unwrap();
                        self.hide_preview();
                        ReleaseCapture();
                        self.end_marker(d);
                        self.refresh();
                        return Some(0);
                    }
                    if let Some((i, _)) = self.creator.pick.take() {
                        ReleaseCapture();
                        self.mouse(l, w, false);
                        if self.v.hit() == Pick(i) {
                            self.action(Pick(i))
                        }
                        return Some(0);
                    }
                    let touch = touch_message();
                    self.mouse(l, w, true);
                    if self.v.drag == Seek {
                        self.v.suppress_thumb = true;
                        self.session.finish_drag(Some(self.v.seek))
                    }
                    if self.v.drag != Blank {
                        self.v.drag = Blank;
                        ReleaseCapture();
                        self.refresh();
                    }
                    if touch {
                        self.leave_pointer();
                    }
                }
                WM_CAPTURECHANGED | WM_CANCELMODE | WM_KILLFOCUS => {
                    if self.v.review.drag.take().is_some() {
                        self.hide_preview();
                        self.refresh();
                    }
                    self.creator.pick = None;
                    if msg != WM_CAPTURECHANGED {
                        self.end_peek();
                        self.press = None;
                    }
                    // A system gesture may interrupt a drag without a button-up.
                    if self.v.drag == Seek {
                        self.v.suppress_thumb = true;
                        self.session.finish_drag(Some(self.v.seek));
                    }
                    self.v.drag = Blank;
                    self.fine = None;
                    if msg != WM_CAPTURECHANGED && GetCapture() == self.win {
                        ReleaseCapture();
                    }
                    self.leave_pointer();
                }
                WM_MOUSEWHEEL if self.v.edit_note.is_some() => return Some(0),
                WM_MOUSEWHEEL => {
                    let d = (w >> 16) as i16 as i32;
                    let over_sidebar = self.v.sidebar().hit(self.v.mouse);
                    if self.v.hit() == Seek {
                        self.action(if d > 0 { ForwardFrame } else { BackFrame })
                    } else if self.v.panel == Panel::Media && over_sidebar {
                        self.v.info_scroll =
                            (self.v.info_scroll as i32 - d.signum() * 2).max(0) as usize;
                        self.refresh()
                    } else if self.v.panel == Panel::Notes && over_sidebar {
                        if d < 0 && self.v.review.more {
                            self.v.review.line += 2;
                        } else if d > 0 && self.v.review.line > 0 {
                            self.v.review.line = self.v.review.line.saturating_sub(2)
                        } else {
                            self.v.note_offset = self
                                .v
                                .note_offset
                                .saturating_add_signed(-d.signum() as isize);
                            self.v.review.line = 0;
                        }
                        self.refresh()
                    } else if self.v.panel == Panel::Quality && over_sidebar {
                        self.qc.scroll(d > 0);
                        self.refresh()
                    } else if self.v.panel == Panel::Queue && over_sidebar {
                        self.v.reveal_current = false;
                        let step = self.v.rows().clamp(1, 3);
                        self.v.offset = if d > 0 {
                            self.v.offset.saturating_sub(step)
                        } else {
                            (self.v.offset + step).min(
                                self.v
                                    .queue_count(self.session.queue.len())
                                    .saturating_sub(self.v.rows())
                                    .max(self.v.offset),
                            )
                        };
                        self.refresh()
                    } else {
                        match self.prefs[prefs::wheel] {
                            0 => self.action(Gain(d.signum())),
                            1 => self.action(Step(d.signum())),
                            _ => {}
                        }
                    }
                }
                _ => return None,
            }
            Some(0)
        }
    }
}

fn touch_message() -> bool {
    use windows_sys::Win32::UI::Input::{
        GetCurrentInputMessageSource, IMDT_TOUCH, INPUT_MESSAGE_SOURCE,
    };
    let mut src = INPUT_MESSAGE_SOURCE::default();
    unsafe { GetCurrentInputMessageSource(&mut src) != 0 && src.deviceType == IMDT_TOUCH }
}

fn stationary(pointer: &mut Option<(i32, i32)>, pos: (i32, i32), drag: Action) -> bool {
    pointer.replace(pos) == Some(pos) && drag == Blank
}

// Suppress the non-client border even while a modal dialog owns focus.
// Handle this before borrowing the app or editor (messages can be reentrant).
unsafe fn frame_message(win: HWND, msg: u32, w: usize) -> Option<isize> {
    match msg {
        WM_NCACTIVATE => Some(unsafe { DefWindowProcW(win, msg, w, -1) }),
        WM_NCCALCSIZE | WM_NCPAINT | 0x00ae | 0x00af => Some(0),
        _ => None,
    }
}

unsafe extern "system" fn window(win: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        if let Some(result) = frame_message(win, msg, w) {
            return result;
        }
        match msg {
            WM_ERASEBKGND => return 1,
            WM_CTLCOLOREDIT => return input::colors(w as HDC),
            WM_GETMINMAXINFO => {
                let m = &mut *(l as *mut MINMAXINFO);
                let scale = GetDpiForWindow(win) as f32 / 96.;
                let info = monitor(win);
                let r = info.rcWork;
                m.ptMaxPosition = POINT {
                    x: r.left - info.rcMonitor.left,
                    y: r.top - info.rcMonitor.top,
                };
                m.ptMaxSize = POINT {
                    x: r.right - r.left,
                    y: r.bottom - r.top,
                };
                m.ptMinTrackSize = POINT {
                    x: (640. * scale) as i32,
                    y: (408. * scale) as i32,
                };
                return 0;
            }
            WM_DPICHANGED => {
                let r = *(l as *const RECT);
                SetWindowPos(
                    win,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                return 0;
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        // Win32 can synchronously dispatch messages while sizing or showing a menu.
        let handled = APP.with(|cell| cell.try_borrow_mut().ok()?.as_mut()?.event(msg, w, l));
        if msg == WM_MOUSEMOVE
            && let Some(path) = APP.with(|cell| {
                cell.try_borrow_mut()
                    .ok()?
                    .as_mut()?
                    .creator
                    .outgoing
                    .take()
            })
        {
            explorer::drag(win, &path);
        }
        handled.unwrap_or_else(|| DefWindowProcW(win, msg, w, l))
    }
}
fn app_icon(instance: HINSTANCE, metric: i32) -> HICON {
    unsafe {
        let size = GetSystemMetrics(metric);
        LoadImageW(
            instance,
            101usize as *const u16,
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        )
    }
}
fn launch_files(args: impl Iterator<Item = OsString>) -> Vec<PathBuf> {
    // Explorer can start us in the sequence folder. Windows holds that
    // directory open even after mpv stops, including while we live in the tray.
    // Resolve all relative arguments first, before starting any workers.
    let files = args
        .map(PathBuf::from)
        .filter_map(|p| std::path::absolute(p).ok())
        .collect();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let _ = std::env::set_current_dir(dir);
    }
    files
}
fn run(verify_startup: bool) -> Result<(), String> {
    unsafe {
        let mut args = std::env::args_os().skip(1).peekable();
        let background = args.next_if(|v| v == "--background").is_some();
        let resident = if background {
            let Some(slot) = lifecycle::Resident::reserve() else {
                return Ok(());
            };
            Some(slot)
        } else {
            None
        };
        // Test and portable launches can opt out of an older tray instance.
        let preview = !background && args.next_if(|v| v == "--preview").is_some();
        let independent = preview || !background && args.next_if(|v| v == "--new-window").is_some();
        let files = launch_files(args);
        if !verify_startup
            && !background
            && !independent
            && integration::reuse(&files, prefs::Prefs::read()[prefs::instances])
        {
            return Ok(());
        }
        let class = wide(integration::window_class(preview));
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window),
            hIcon: app_icon(instance, SM_CXICON),
            hIconSm: app_icon(instance, SM_CXSMICON),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let s = GetDpiForSystem() as f32 / 96.;
        let (screen_w, screen_h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let w = ((1100. * s) as i32).min(screen_w - 48);
        let h = ((710. * s) as i32).min(screen_h - 90);
        let win = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            class.as_ptr(),
            wide("PvPlayer").as_ptr(),
            STYLE,
            (screen_w - w) / 2,
            (screen_h - h) / 2,
            w,
            h,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if win.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        input::playback_keys(win);
        let mut a = App::create(win, files.is_empty() && !background)?;
        a.life.resident = resident;
        // Exercise the same release-only imports, window creation and libmpv
        // initialization as a real launch. Never reuse or wake another instance.
        if verify_startup {
            drop(a);
            DestroyWindow(win);
            UnregisterClassW(class.as_ptr(), instance);
            DestroyIcon(wc.hIcon);
            DestroyIcon(wc.hIconSm);
            return Ok(());
        }
        let target = drop_zone::register(win);
        if preview {
            a.creator.preview = true;
            a.v.frameless = true;
            a.session.pause_on_start = true;
        }
        a.session.open(files);
        if !preview && a.prefs.flag(prefs::updates) {
            let download = a.prefs[prefs::updates] == 2;
            a.background(move || integration::updates(download, false));
        }
        a.v.launch();
        SetTimer(win, 1, 16, None);
        if background {
            a.start_resident();
        } else {
            a.restore_layout();
        }
        APP.with(|cell| cell.replace(Some(a)));
        if !background {
            ShowWindow(win, SW_SHOW);
        }
        UpdateWindow(win);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            input::translate_playback(&mut msg, win);
            if input::key(&msg) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        drop(target);
        KillTimer(win, 1);
        ShowWindow(win, SW_HIDE);
        if let Some(mut app) = APP.with(|cell| cell.take()) {
            app.creator
                .checking
                .store(true, std::sync::atomic::Ordering::Release);
            app.shutdown();
        }
        DestroyWindow(win);
        UnregisterClassW(class.as_ptr(), instance);
        DestroyIcon(wc.hIcon);
        DestroyIcon(wc.hIconSm);
        Ok(())
    }
}
fn main() -> std::process::ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--pv-strip-child")
    {
        return if let Some(file) = std::env::args_os().nth(2)
            && preview::strip_child(std::path::Path::new(&file)).is_ok()
        {
            std::process::ExitCode::SUCCESS
        } else {
            std::process::ExitCode::FAILURE
        };
    }
    let verify = std::env::args_os().len() == 2
        && std::env::args_os()
            .nth(1)
            .is_some_and(|v| v == "--verify-startup");
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut token = 0;
        GdiplusStartup(
            &mut token,
            &GdiplusStartupInput {
                GdiplusVersion: 1,
                ..Default::default()
            },
            null_mut(),
        );
        let result = run(verify);
        if !verify && let Err(e) = &result {
            prompt::open(
                null_mut(),
                0,
                prompt::Decision::Failure,
                format!("{}\n{e}", locale::tr("请检查程序目录中的 libmpv-2.dll。")),
            );
        }
        GdiplusShutdown(token);
        if result.is_ok() {
            std::process::ExitCode::SUCCESS
        } else {
            std::process::ExitCode::FAILURE
        }
    }
}
#[cfg(test)]
mod ui_test;
