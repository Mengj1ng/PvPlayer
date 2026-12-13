#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod draw;
mod session;
mod view;
use draw::{Canvas, R};
use lumaplayer::{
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

struct App {
    win: HWND,
    video: HWND,
    session: Session,
    v: View,
    last_move: Instant,
    restore: RECT,
    host: Option<(R, bool)>,
    last_title: String,
    saved_max: bool,
    before_click: Option<bool>,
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
            "媒体文件与字幕\0{}\0所有文件\0*.*\0",
            media_dialog_filter_spec()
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
        let paths = (0..DragQueryFileW(h, u32::MAX, null_mut(), 0))
            .map(|i| {
                let n = DragQueryFileW(h, i, null_mut(), 0);
                let mut data = vec![0u16; n as usize + 1];
                DragQueryFileW(h, i, data.as_mut_ptr(), n + 1);
                PathBuf::from(OsString::from_wide(&data[..n as usize]))
            })
            .collect();
        DragFinish(h);
        paths
    }
}
fn popup(hwnd: HWND, items: &[(String, bool)]) -> Option<usize> {
    unsafe {
        let menu = CreatePopupMenu();
        for (i, (label, on)) in items.iter().enumerate() {
            let flag = if label.is_empty() {
                MF_SEPARATOR
            } else if *on {
                MF_CHECKED
            } else {
                MF_STRING
            };
            AppendMenuW(menu, flag, i + 1, wide(label.replace('&', "&&")).as_ptr());
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            hwnd,
            null(),
        );
        DestroyMenu(menu);
        (id as usize).checked_sub(1)
    }
}

impl App {
    fn create(win: HWND) -> Result<Self, String> {
        let video = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_CHILD | WS_DISABLED | WS_CLIPCHILDREN,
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
        let m = engine::player(video as isize, false)?;
        let mut app = Self {
            win,
            video,
            session: Session::new(m),
            v: View::default(),
            last_move: Instant::now(),
            restore: RECT::default(),
            host: None,
            last_title: String::new(),
            saved_max: false,
            before_click: None,
        };
        app.layout();
        Ok(app)
    }
    fn layout(&mut self) {
        unsafe {
            if IsIconic(self.win) != 0 {
                return;
            }
            let mut rect = RECT::default();
            GetClientRect(self.win, &mut rect);
            let s = GetDpiForWindow(self.win) as f32 / 96.;
            self.v.scale = s;
            self.v.w = (rect.right as f32 / s).ceil() as i32;
            self.v.h = (rect.bottom as f32 / s).ceil() as i32;
            self.v.maximized = IsZoomed(self.win) != 0;
            let R(_, y, w, h) = self.v.viewport();
            let px = |x| (x as f32 * s).round() as i32;
            let r = R(
                0,
                px(y),
                px(w).min(rect.right),
                px(y + h).min(rect.bottom) - px(y),
            );
            let visible = self.session.ready && self.session.st.w > 0;
            if self.host != Some((r, visible)) {
                self.host = Some((r, visible));
                SetWindowPos(
                    self.video,
                    null_mut(),
                    0,
                    r.1,
                    r.2,
                    r.3,
                    SWP_NOZORDER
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
    fn paint(&mut self) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let target = BeginPaint(self.win, &mut ps);
            let mut r = RECT::default();
            GetClientRect(self.win, &mut r);
            if r.right > 0 && r.bottom > 0 {
                let c = Canvas::new(target, (r.right, r.bottom), self.v.scale);
                self.v.paint(&c, &self.session);
                c.present(target);
            }
            EndPaint(self.win, &ps);
        }
    }
    fn tick(&mut self) {
        let mut dirty = self.session.poll();
        if self.last_title != self.session.title {
            self.last_title.clone_from(&self.session.title);
            self.v.focus_row(&self.session);
            unsafe {
                SetWindowTextW(
                    self.win,
                    wide(format!("{}  ·  Luma Player", self.last_title)).as_ptr(),
                );
            }
        }
        let hide = self.v.full
            && self.session.ready
            && self.session.st.w > 0
            && self.v.panel == Panel::None
            && self.v.drag == Blank
            && self.last_move.elapsed() > Duration::from_millis(2200);
        if hide != self.v.hidden {
            self.v.hidden = hide;
            dirty = true;
            if hide {
                unsafe {
                    SetCursor(null_mut());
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
        if dirty && !hide {
            self.refresh()
        }
    }
    fn fullscreen(&mut self) {
        unsafe {
            self.v.full = !self.v.full;
            self.v.hidden = false;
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
                SWP_FRAMECHANGED,
            );
            if !self.v.full && self.saved_max {
                ShowWindow(self.win, SW_MAXIMIZE);
            }
        }
    }
    fn menu(&mut self) {
        let labels = [
            "打开文件或字幕…\tCtrl+O",
            "",
            "播放 / 暂停\tSpace",
            "上一帧\t,",
            "下一帧\t.",
            "单曲循环\tR",
            "设置 A / B 点或清除\tB",
            "",
            "播放速度",
            "透明背景\tG",
            "选择音轨",
            "选择字幕",
            "",
            "播放列表\tL",
            "媒体信息\tI",
            "窗口置顶\tT",
            "全屏\tF",
            "快捷键说明\tF1",
            "",
            "退出\tAlt+F4",
        ];
        let entries = labels
            .iter()
            .enumerate()
            .map(|(i, s)| {
                (
                    s.to_string(),
                    match i {
                        5 => self.session.repeat,
                        15 => self.v.pinned,
                        _ => false,
                    },
                )
            })
            .collect::<Vec<_>>();
        if let Some(n) = popup(self.win, &entries) {
            match n {
                6 => self.session.m.command(1, &["ab-loop"]),
                10 | 11 => self.tracks(n == 11),
                17 => self.help(),
                _ => self.action(
                    [
                        Open,
                        Blank,
                        Play,
                        BackFrame,
                        ForwardFrame,
                        Repeat,
                        Blank,
                        Blank,
                        Speed,
                        Alpha,
                        Blank,
                        Blank,
                        Blank,
                        List,
                        Info,
                        Pin,
                        Full,
                        Blank,
                        Blank,
                        Close,
                    ][n],
                ),
            }
        }
    }
    fn tracks(&mut self, sub: bool) {
        let mut entries = vec![];
        let mut ids = vec![];
        for t in &self.session.st.tracks {
            let text = |key| t.get(key).and_then(Value::string).unwrap_or_default();
            if text("type") != if sub { "sub" } else { "audio" } {
                continue;
            }
            let id = t.get("id").and_then(Value::int).unwrap_or(0);
            entries.push((
                format!(
                    "#{id}    {}    {}    {}",
                    text("lang"),
                    text("title"),
                    text("codec")
                ),
                t.get("selected").is_some_and(Value::flag),
            ));
            ids.push(id.to_string())
        }
        if sub {
            entries.push(("关闭字幕".into(), !entries.iter().any(|x| x.1)));
            ids.push("no".into());
            entries.push(("加载字幕文件…".into(), false));
        }
        if entries.is_empty() {
            self.session.notice = Some("未检测到音轨".into())
        } else if let Some(i) = popup(self.win, &entries) {
            if let Some(id) = ids.get(i) {
                self.session
                    .m
                    .set(if sub { "sid" } else { "aid" }, &Value::Str(id.clone()));
            } else {
                self.action(Open)
            }
        }
    }
    fn help(&self) {
        unsafe {
            MessageBoxW(self.win,wide("Ctrl+O   打开媒体或字幕，支持多选和拖入文件夹\nSpace   播放 / 暂停     ← →   跳转 5 秒\n↑ ↓ 或滚轮   调节音量     M   静音\n, / .   逐帧后退 / 前进     [ / ]   上一项 / 下一项\nG   循环切换透明背景     I   媒体信息\nB   设 A 点、设 B 点、清除循环     R   单曲循环\nL   播放列表     S   字幕     A   音轨\nF 或双击画面   全屏     Esc   收起面板或退出全屏\nT   置顶     右键   更多功能").as_ptr(),wide("Luma Player  ·  快捷键").as_ptr(),MB_OK);
        }
    }
    fn action(&mut self, a: Action) {
        let s = &mut self.session;
        match a {
            Open => s.open(select_files(self.win)),
            Menu => self.menu(),
            Screen if s.queue.is_empty() => self.action(Open),
            Play if s.queue.is_empty() => self.action(Open),
            Screen | Play => s.toggle(),
            Pin => unsafe {
                self.v.pinned = !self.v.pinned;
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
            Close => unsafe {
                PostQuitMessage(0);
            },
            Mute => s.m.command(1, &["cycle", "mute"]),
            BackFrame | ForwardFrame if s.ready => s.m.command(
                1,
                &[if a == BackFrame {
                    "frame-back-step"
                } else {
                    "frame-step"
                }],
            ),
            Prev if s.queue.previous_path().is_some() => s.start(s.queue.cursor() - 1),
            Next if s.queue.next_path().is_some() => s.start(s.queue.cursor() + 1),
            Prev | Next => s.notice = Some("已到列表边界".into()),
            Pick(n) => s.start(n),
            List | Info | Hide => {
                let panel = match a {
                    List => Panel::Queue,
                    Info => Panel::Media,
                    _ => Panel::None,
                };
                self.v.panel = if self.v.panel == panel {
                    Panel::None
                } else {
                    panel
                };
                self.v.focus_row(s);
            }
            Repeat => {
                s.repeat = !s.repeat;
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
            Speed => {
                let items = RATES.map(|v| (format!("{v}×"), (s.st.rate - v).abs() < 0.001));
                if let Some(i) = popup(self.win, &items) {
                    s.m.set("speed", &Value::Double(RATES[i]))
                }
            }
            Alpha => {
                let options =
                    Backdrop::ALL.map(|b| (format!("透明背景 · {}", b.label()), b == s.back));
                if let Some(i) = popup(self.win, &options) {
                    s.backdrop(Backdrop::ALL[i])
                }
            }
            _ => {}
        }
        self.last_move = Instant::now();
        self.layout();
        self.refresh();
    }
    fn key(&mut self, key: usize, repeat: bool) {
        if repeat && !matches!(key, 37..=40 | 188 | 190) {
            return;
        }
        let s = &mut self.session;
        let a = match key {
            79 if unsafe { GetKeyState(17) } < 0 => Open,
            32 => Play,
            70 | 122 => Full,
            77 => Mute,
            73 => Info,
            76 => List,
            84 => Pin,
            82 => Repeat,
            188 => BackFrame,
            190 => ForwardFrame,
            219 => Prev,
            221 => Next,
            27 if self.v.panel != Panel::None => Hide,
            27 if self.v.full => Full,
            37 | 39 => {
                if s.ready {
                    s.m.command(
                        1,
                        &["seek", if key == 37 { "-5" } else { "5" }, "relative+exact"],
                    )
                }
                Blank
            }
            38 | 40 => {
                s.volume(s.st.vol + if key == 38 { 5. } else { -5. });
                Blank
            }
            71 => {
                s.backdrop(Backdrop::ALL[(s.back as usize + 1) % 4]);
                Blank
            }
            66 => {
                s.m.command(1, &["ab-loop"]);
                Blank
            }
            83 | 65 => {
                self.tracks(key == 83);
                Blank
            }
            112 => {
                self.help();
                Blank
            }
            _ => return,
        };
        self.action(a)
    }
    fn mouse(&mut self, l: isize) {
        let pos = xy(l);
        self.v.mouse = (
            (pos.0 as f32 / self.v.scale) as i32,
            (pos.1 as f32 / self.v.scale) as i32,
        );
        self.last_move = Instant::now();
        if self.v.hidden {
            self.v.hidden = false;
            self.refresh();
            self.layout();
        }
        match self.v.drag {
            Seek => self.v.seek = self.v.fraction(Seek) * self.session.st.dur,
            Volume => self.session.volume(self.v.fraction(Volume) * 100.),
            _ => {}
        }
    }
    fn event(&mut self, msg: u32, w: usize, l: isize) -> Option<isize> {
        unsafe {
            match msg {
                WM_SIZE => {
                    self.layout();
                    self.refresh();
                }
                WM_TIMER => self.tick(),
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
                        _ if !v.full && y < 46 && !v.hits.iter().any(|(r, _)| r.hit((x, y))) => {
                            HTCAPTION
                        }
                        _ => HTCLIENT,
                    };
                    return Some(hit as isize);
                }
                WM_SETCURSOR if l as u16 == HTCLIENT as u16 => {
                    let hand = !matches!(self.v.hit(), Blank | Screen);
                    SetCursor(if self.v.hidden {
                        null_mut()
                    } else {
                        LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW })
                    });
                    return Some(1);
                }
                WM_KEYDOWN => self.key(w, l & (1 << 30) != 0),
                WM_DROPFILES => {
                    self.session.open(dropped(w as HDROP));
                    self.refresh();
                }
                WM_RBUTTONUP => self.action(Menu),
                WM_MOUSEMOVE => {
                    let a = self.v.hit();
                    self.mouse(l);
                    if self.v.hit() != a || self.v.hit() == Seek || self.v.drag != Blank {
                        self.refresh()
                    }
                }
                WM_LBUTTONDBLCLK => {
                    self.mouse(l);
                    if self.v.hit() == Screen {
                        if let Some(pause) = self.before_click.take() {
                            self.session.m.set("pause", &Value::Flag(pause));
                        }
                        self.action(Full)
                    }
                }
                WM_LBUTTONDOWN => {
                    SetFocus(self.win);
                    self.mouse(l);
                    let a = self.v.hit();
                    self.before_click =
                        (a == Screen && self.session.ready).then_some(self.session.st.pause);
                    if matches!(a, Seek | Volume) {
                        self.v.drag = a;
                        SetCapture(self.win);
                        self.mouse(l);
                        self.refresh()
                    } else {
                        self.action(a)
                    }
                }
                WM_LBUTTONUP => {
                    self.mouse(l);
                    if self.v.drag == Seek {
                        self.session.seek(self.v.seek)
                    }
                    if self.v.drag != Blank {
                        self.v.drag = Blank;
                        ReleaseCapture();
                        self.refresh();
                    }
                }
                WM_CAPTURECHANGED => self.v.drag = Blank,
                WM_MOUSEWHEEL => {
                    let d = (w >> 16) as i16 as i32;
                    if self.v.panel == Panel::Queue && self.v.mouse.0 >= self.v.w - self.v.side() {
                        self.v.offset = (self.v.offset as i32 - d.signum() * 3).max(0) as usize;
                        self.refresh()
                    } else {
                        self.session
                            .volume(self.session.st.vol + 5. * d.signum() as f64)
                    }
                }
                _ => return None,
            }
            Some(0)
        }
    }
}

unsafe extern "system" fn window(win: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        match msg {
            WM_ERASEBKGND => return 1,
            WM_NCCALCSIZE => return 0,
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
            WM_CLOSE | WM_DESTROY => {
                PostQuitMessage(0);
                return 0;
            }
            _ => {}
        }
        // Win32 can synchronously dispatch messages while sizing or showing a menu.
        let handled = APP.with(|cell| cell.try_borrow_mut().ok()?.as_mut()?.event(msg, w, l));
        handled.unwrap_or_else(|| DefWindowProcW(win, msg, w, l))
    }
}
/// Small application mark for the taskbar and Alt+Tab.
fn app_icon(instance: HINSTANCE) -> HICON {
    let mut pixels = [0u32; 32 * 32];
    for y in 0..32i32 {
        for x in 0..32i32 {
            let d = (y - 16).abs();
            if x >= 6 && x + d * 7 / 4 <= 28 {
                let color = if y * 7 + x * 4 > 112 + 16 * 4 {
                    0xb29aff
                } else if x < 13 {
                    0x889dff
                } else {
                    0x70e5d3
                };
                pixels[((31 - y) * 32 + x) as usize] = 0xff000000 | color;
            }
        }
    }
    unsafe {
        CreateIcon(
            instance,
            32,
            32,
            1,
            32,
            [0u8; 128].as_ptr(),
            pixels.as_ptr().cast(),
        )
    }
}
fn run() -> Result<(), String> {
    unsafe {
        let class = wide("LumaPlayer.Main.1");
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            style: CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(window),
            hIcon: app_icon(instance),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let s = GetDpiForSystem() as f32 / 96.;
        let (screen_w, screen_h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let w = ((1100. * s) as i32).min(screen_w - 48);
        let h = ((710. * s) as i32).min(screen_h - 90);
        let win = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            class.as_ptr(),
            wide("Luma Player").as_ptr(),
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
        let mut a = App::create(win)?;
        a.session.open(
            std::env::args_os()
                .skip(1)
                .map(PathBuf::from)
                .filter_map(|p| std::path::absolute(p).ok())
                .collect(),
        );
        APP.with(|cell| cell.replace(Some(a)));
        SetTimer(win, 1, 80, None);
        ShowWindow(win, SW_SHOW);
        UpdateWindow(win);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        KillTimer(win, 1);
        ShowWindow(win, SW_HIDE);
        drop(APP.with(|cell| cell.take()));
        DestroyWindow(win);
        UnregisterClassW(class.as_ptr(), instance);
        DestroyIcon(wc.hIcon);
        Ok(())
    }
}
fn main() {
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
        if let Err(e) = run() {
            MessageBoxW(
                null_mut(),
                wide(format!(
                    "播放器启动失败，请检查同目录的 libmpv-2.dll。\n{e}"
                ))
                .as_ptr(),
                wide("Luma Player").as_ptr(),
                MB_ICONERROR,
            );
        }
        GdiplusShutdown(token);
    }
}
#[cfg(test)]
mod ui_test;
