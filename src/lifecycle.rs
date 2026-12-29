//! Window lifetime, opt-in local history, and idle-time work.
use super::*;
use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    path::Path,
    time::SystemTime,
};
pub const TRAY: u32 = WM_APP + 66;
pub const RESTORE: u32 = WM_APP + 67;
pub const RETIRE: u32 = WM_APP + 68;
pub const SLEEPING: &str = "PvPlayer.Sleeping.1";

// Use only the object's lifetime. No thread owns the mutex or waits on it.
pub struct Resident(HANDLE);
impl Resident {
    pub fn reserve() -> Option<Self> {
        Self::named(if cfg!(test) {
            r"Local\PvPlayer.Tray.UiTest"
        } else {
            r"Local\PvPlayer.Tray.1"
        })
    }
    fn named(name: &str) -> Option<Self> {
        unsafe {
            let h =
                windows_sys::Win32::System::Threading::CreateMutexW(null(), 0, wide(name).as_ptr());
            if h.is_null() {
                return None;
            }
            let lease = Self(h);
            (GetLastError() != ERROR_ALREADY_EXISTS).then_some(lease)
        }
    }
}
impl Drop for Resident {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
#[test]
fn one_resident_releases_on_wake_or_exit() {
    let name = format!(r"Local\PvPlayer.Test.{}", std::process::id());
    let first = Resident::named(&name).unwrap();
    assert!(Resident::named(&name).is_none());
    drop(first);
    assert!(Resident::named(&name).is_some());
}
#[derive(Default)]
pub struct Lifetime {
    pub resident: Option<Resident>,
    cooling: bool,
    cooled: bool,
    renderer_releases: u8,
    pub idle: Option<Instant>,
    generation: u64,
    tick: Option<Instant>,
    playing: Option<(u64, f64)>,
    pending: Option<(u64, f64, bool)>,
    stamp: Option<(u64, SystemTime)>,
    change: Option<(u64, SystemTime)>,
}
impl Lifetime {
    fn resume_position(
        &mut self,
        hash: u64,
        explicit_frame: bool,
        saved: impl FnOnce() -> Option<(f64, bool)>,
    ) -> Option<(f64, bool)> {
        let pending = self.pending.take();
        if explicit_frame {
            return None;
        }
        if let Some((id, t, paused)) = pending
            && id == hash
        {
            return Some((t, paused));
        }
        if self.tick.is_none() { saved() } else { None }
    }
}
#[test]
fn explicit_sequence_frame_beats_resume_seconds() {
    let mut life = Lifetime {
        pending: Some((7, 3., true)),
        ..Default::default()
    };
    assert_eq!(life.resume_position(7, true, || panic!()), None);
    assert_eq!(
        life.resume_position(7, false, || Some((1., false))),
        Some((1., false))
    );
    life.pending = Some((7, 4., true));
    assert_eq!(
        life.resume_position(7, false, || panic!()),
        Some((4., true))
    );
    life.tick = Some(Instant::now());
    assert_eq!(life.resume_position(7, false, || panic!()), None);
}
fn path(name: &str) -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name(name))
}
fn user_layout() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("PvPlayer")
            .join("pv-layout.ini"),
    )
}
fn key(p: &Path) -> u64 {
    let mut h = DefaultHasher::new();
    p.hash(&mut h);
    h.finish()
}
pub fn startup(on: bool) -> std::io::Result<()> {
    use windows_sys::Win32::System::Registry::*;
    let exe = std::env::current_exe()?;
    unsafe {
        let mut k = null_mut();
        let err = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            wide(r"Software\Microsoft\Windows\CurrentVersion\Run").as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut k,
        );
        if err != 0 {
            return Err(std::io::Error::from_raw_os_error(err as i32));
        }
        let name = wide("PvPlayer");
        let line = wide(format!("\"{}\" --background", exe.display()));
        let err = if on {
            RegSetValueExW(
                k,
                name.as_ptr(),
                0,
                REG_SZ,
                line.as_ptr().cast(),
                (line.len() * 2) as u32,
            )
        } else {
            RegDeleteValueW(k, name.as_ptr())
        };
        RegCloseKey(k);
        if err != 0 && (on || err != 2) {
            return Err(std::io::Error::from_raw_os_error(err as i32));
        }
    }
    Ok(())
}
impl App {
    fn tray(&self, on: bool) -> bool {
        if cfg!(test) {
            return true;
        }
        unsafe {
            let mut n = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.win,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: TRAY,
                hIcon: GetClassLongPtrW(self.win, GCLP_HICONSM) as HICON,
                ..Default::default()
            };
            for (a, b) in n
                .szTip
                .iter_mut()
                .zip(wide("PvPlayer   ·   点击打开，右键退出"))
            {
                *a = b;
            }
            Shell_NotifyIconW(if on { NIM_ADD } else { NIM_DELETE }, &n) != 0
        }
    }
    pub fn close_window(&mut self) {
        if self.creator.preview || self.prefs[prefs::warm] == 0 {
            unsafe {
                PostQuitMessage(0);
            }
        } else {
            self.sleep_window();
        }
    }
    pub fn sleep_window(&mut self) {
        self.enter_resident(true);
    }
    pub fn start_resident(&mut self) {
        // The hidden startup window hasn't restored a workspace yet.
        self.enter_resident(false);
    }
    fn enter_resident(&mut self, save: bool) {
        if self.life.idle.is_some() {
            return;
        }
        if self.life.resident.is_none() {
            self.life.resident = Resident::reserve();
        }
        if self.life.resident.is_none() || !self.tray(true) {
            unsafe { PostQuitMessage(0) };
            return;
        }
        if save {
            self.save_layout();
        }
        self.record();
        self.end_input(false);
        if self.v.full {
            self.fullscreen();
        }
        if self.v.panel != Panel::None {
            self.expand_panel(false);
        }
        self.qc = Default::default();
        self.search = Default::default();
        self.v.query.clear();
        self.v.review.job = None;
        self.v.review.drag = None;
        self.v.review.only = false;
        self.v.matches = vec![];
        self.v.marquee = None;
        self.reset_pan();
        self.hide_preview();
        self.popup = None;
        self.compare = None;
        // Keep just the renderer for a short burst of file opens. Rebuilding
        // its GPU context on every close costs hundreds of milliseconds.
        self.life.cooling = self.session.ready || self.session.loading;
        self.life.cooled = false;
        if self.life.cooling {
            self.session
                .m
                .set("force-window", &Value::Str("yes".into()));
        } else if self.life.renderer_releases < 2 {
            self.session.m.set("force-window", &Value::Str("no".into()));
        }
        self.session.stop();
        self.creator.scan = None;
        self.session.delta = None;
        self.session.delta_at = None;
        self.session.monitor.probe = None;
        self.session.queue = pvplayer::app::play_queue::PlayQueue::from_paths([]);
        self.session.studio = Default::default();
        self.session.scopes = Default::default();
        self.session.strip = Default::default();
        self.preview = Default::default();
        self.v.panel = Panel::None;
        self.show_tool(Tool::Scopes, false);
        self.show_tool(Tool::Audio, false);
        self.displays = Default::default();
        self.back_buffer = None;
        self.v.banner = None;
        self.v.hidden = false;
        self.v.drag = Blank;
        self.life.idle = Some(Instant::now());
        unsafe {
            ReleaseCapture();
            ShowWindow(self.win, SW_HIDE);
            SetPropW(self.win, wide(SLEEPING).as_ptr(), self.win);
            SetTimer(self.win, 1, 1000, None);
        }
    }
    pub fn cool_renderer(&mut self) {
        if self.life.cooling
            && self
                .life
                .idle
                .is_some_and(|t| t.elapsed() >= Duration::from_secs(15))
        {
            self.life.cooling = false;
            self.life.cooled = true;
            // Some drivers retain handles on every device rebuild. Bound
            // rebuilds even for repeated direct clicks on the same tray icon.
            if self.life.renderer_releases < 2 {
                self.life.renderer_releases += 1;
                self.session.m.set("force-window", &Value::Str("no".into()));
            }
        }
    }
    // A regular launch already has a fresh process. Once the renderer has
    // cooled there is no fast path left to reuse. Never interrupt an export
    // or a download and never retire an active playback window.
    pub fn yield_cold_window(&mut self) -> bool {
        self.life.cooled && self.retire_idle()
    }
    pub fn retire_idle(&mut self) -> bool {
        if self.life.idle.is_none()
            || self.session.notes.dirty()
            || self.v.report.is_some()
            || self.v.review.job.is_some()
            || Arc::strong_count(&self.jobs.0) != 1
        {
            return false;
        }
        unsafe {
            RemovePropW(self.win, wide(SLEEPING).as_ptr());
            PostQuitMessage(0);
        }
        self.life.resident = None;
        true
    }
    pub fn wake_window(&mut self) {
        if self.life.idle.take().is_some() {
            unsafe {
                RemovePropW(self.win, wide(SLEEPING).as_ptr());
            }
            self.tray(false);
            self.life.resident = None;
            unsafe {
                self.timer = 16;
                SetTimer(self.win, 1, 16, None);
                if !cfg!(test) {
                    ShowWindow(self.win, SW_SHOW);
                    SetForegroundWindow(self.win);
                }
            }
            self.restore_layout();
            self.last_move = Instant::now();
            self.layout();
            self.refresh();
        }
    }
    pub fn tray_action(&mut self, msg: u32) {
        if msg == WM_LBUTTONUP {
            self.wake_window();
        }
        if msg == WM_RBUTTONUP {
            unsafe {
                let menu = CreatePopupMenu();
                AppendMenuW(menu, MF_STRING, 1, wide("打开 PvPlayer").as_ptr());
                AppendMenuW(menu, MF_STRING, 2, wide("完全退出").as_ptr());
                let mut p = POINT::default();
                GetCursorPos(&mut p);
                SetForegroundWindow(self.win);
                let choice = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    p.x,
                    p.y,
                    0,
                    self.win,
                    null(),
                );
                DestroyMenu(menu);
                match choice {
                    1 => self.wake_window(),
                    2 => self.action(Quit),
                    _ => {}
                }
            }
        }
    }
    pub fn shutdown(&mut self) {
        if self.life.idle.is_some() {
            self.tray(false);
        } else {
            self.save_layout();
            self.record();
        }
    }
    fn save_layout(&self) {
        if cfg!(test) || self.creator.preview || !self.prefs.flag(prefs::remember_layout) {
            return;
        }
        let Some(lines) = self.layout_text() else {
            return;
        };
        let write = |file: &Path| notes::atomic_file(file, |f| f.write_all(lines.as_bytes()));
        if let Some(file) = user_layout()
            && fs::create_dir_all(file.parent().unwrap()).is_ok()
            && write(&file).is_ok()
        {
            return;
        }
        if let Some(file) = path("pv-layout.ini") {
            let _ = write(&file);
        }
    }
    pub(super) fn layout_text(&self) -> Option<String> {
        let mut lines = String::new();
        for (win, mode) in [
            (self.win, 1),
            self.displays.scopes.layout_record(),
            self.displays.audio.layout_record(),
        ] {
            let mut r = RECT::default();
            unsafe {
                if win == self.win && self.v.full {
                    r = self.restore;
                } else if !win.is_null() && (IsIconic(win) != 0 || IsZoomed(win) != 0) {
                    let mut wp = WINDOWPLACEMENT {
                        length: size_of::<WINDOWPLACEMENT>() as u32,
                        ..Default::default()
                    };
                    if GetWindowPlacement(win, &mut wp) != 0 {
                        r = wp.rcNormalPosition;
                        if GetWindowLongW(win, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0 {
                            let m = monitor(win);
                            OffsetRect(
                                &mut r,
                                m.rcWork.left - m.rcMonitor.left,
                                m.rcWork.top - m.rcMonitor.top,
                            );
                        }
                    }
                } else if !win.is_null() {
                    GetWindowRect(win, &mut r);
                }
                if win == self.win {
                    // The dock borrows width while open. The waveform, by
                    // contrast, is restored inside the saved height at startup.
                    if let Some((extra, old_x, shifted)) = self.panel_growth {
                        r.right -= extra;
                        if r.left == shifted {
                            OffsetRect(&mut r, old_x - shifted, 0);
                        }
                    }
                    if r.right <= r.left || r.bottom <= r.top {
                        return None;
                    }
                }
            }
            lines += &format!(
                "{mode} {} {} {} {}\n",
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top
            );
        }
        lines.push_str(&self.session.scopes.workspace());
        Some(lines)
    }
    pub fn restore_layout(&mut self) {
        if cfg!(test) || self.creator.preview || !self.prefs.flag(prefs::remember_layout) {
            return;
        }
        let Some(txt) = user_layout()
            .and_then(|p| fs::read_to_string(p).ok())
            .or_else(|| path("pv-layout.ini").and_then(|p| fs::read_to_string(p).ok()))
        else {
            return;
        };
        self.apply_saved_layout(&txt);
    }
    pub(crate) fn apply_saved_layout(&mut self, txt: &str) {
        if let Some(saved) = txt.lines().nth(3) {
            self.session.scopes.restore(saved);
        }
        for (i, line) in txt.lines().take(3).enumerate() {
            let v: Vec<i32> = line
                .split_whitespace()
                .filter_map(|v| v.parse().ok())
                .collect();
            let &[mode, x, y, w, h] = v.as_slice() else {
                continue;
            };
            let win = if i == 0 {
                self.win
            } else {
                let kind = if i == 1 { Tool::Scopes } else { Tool::Audio };
                self.show_tool(kind, mode != 0);
                if mode != 2 {
                    continue;
                }
                self.toggle_attached(kind);
                if i == 1 {
                    self.displays.scopes.hwnd
                } else {
                    self.displays.audio.hwnd
                }
            };
            unsafe {
                if (300..=16384).contains(&w) && (200..=16384).contains(&h) {
                    let center = POINT {
                        x: x.saturating_add(w / 2),
                        y: y.saturating_add(h / 2),
                    };
                    let id = MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST);
                    let mut mi = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if GetMonitorInfoW(id, &mut mi) == 0 {
                        continue;
                    }
                    let area = mi.rcWork;
                    let w = w.min(area.right - area.left);
                    let h = h.min(area.bottom - area.top);
                    let x = x.clamp(area.left, area.right - w);
                    let y = y.clamp(area.top, area.bottom - h);
                    SetWindowPos(win, null_mut(), x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
                }
            }
        }
        self.layout();
    }
    fn record(&mut self) {
        // A sleeping window must not publish its old position again on wake.
        let Some((hash, t)) = self.life.playing.take() else {
            return;
        };
        if cfg!(test) || self.creator.preview || !self.prefs.flag(prefs::resume_file) {
            return;
        }
        if let Some(file) = path("pv-progress.ini") {
            let old = fs::read_to_string(&file).unwrap_or_default();
            let id = format!("{hash:x} ");
            let mut rows = if t > 0.5 {
                format!("{id}{t:.6}\n")
            } else {
                String::new()
            };
            for row in old.lines().filter(|v| !v.starts_with(&id)).take(99) {
                rows += row;
                rows.push('\n');
            }
            let _ = fs::write(file, rows);
        }
    }
    pub fn watch(&mut self) {
        if cfg!(test) || self.creator.preview || self.life.idle.is_some() {
            return;
        }
        let resume = self.prefs.flag(prefs::resume_file);
        let follow = self.prefs.flag(prefs::follow_file);
        if !(resume || follow) {
            self.life.playing = None;
            return;
        }
        if self.life.generation != self.session.generation {
            self.record();
            self.life.stamp = None;
            self.life.change = None;
            self.life.generation = self.session.generation;
            self.life.tick = None;
        }
        let s = &self.session;
        let Some(p) = s.queue.current() else { return };
        if !s.ready || s.single_image() || s.scrubbing || !s.settled() || s.st.dur <= 0. {
            return;
        }
        let hash = key(p);
        let explicit = s.seq.as_ref().is_some_and(|seq| seq.explicit_frame);
        let position = self.life.resume_position(hash, explicit, || {
            if !resume {
                return None;
            }
            let id = format!("{hash:x} ");
            path("pv-progress.ini")
                .and_then(|p| fs::read_to_string(p).ok())
                .and_then(|txt| {
                    txt.lines()
                        .find_map(|r| r.strip_prefix(&id)?.parse::<f64>().ok())
                })
                .map(|t| (t, s.st.pause))
        });
        if let Some((t, paused)) = position
            && t.is_finite()
            && t >= 0.
        {
            let t = t.min((s.st.dur - 1. / s.st.fps.max(1.)).max(0.));
            self.session.seek(t);
            self.session.m.set("pause", &Value::Flag(paused));
            self.life.tick = Some(Instant::now());
            return;
        }
        self.life.playing = Some((
            hash,
            if s.st.eof || s.st.dur - s.st.time() < 0.25 {
                0.
            } else {
                s.st.time()
            },
        ));
        if self
            .life
            .tick
            .is_some_and(|t| t.elapsed().as_millis() < 950)
        {
            return;
        }
        self.life.tick = Some(Instant::now());
        if !follow
            || s.seq.is_some()
            || self.input.is_some()
            || s.notes.dirty()
            || self.compare.is_some()
            || p.to_string_lossy().starts_with('\\')
        {
            return;
        }
        if let Ok(m) = fs::metadata(p)
            && let Ok(time) = m.modified()
            && m.len() > 0
        {
            let stamp = (m.len(), time);
            if *self.life.stamp.get_or_insert(stamp) == stamp {
                self.life.change = None;
            } else if self.life.change == Some(stamp) {
                self.life.pending = Some((hash, s.st.time(), s.st.pause));
                let index = s.queue.cursor();
                self.session.start(index);
                self.session.notice = Some("检测到重新渲染，正在恢复播放位置".into());
            } else {
                self.life.change = Some(stamp);
            }
        }
    }
}
impl displays::tools::Auxiliary {
    fn layout_record(&self) -> (HWND, i32) {
        (
            self.hwnd,
            if self.floating() {
                2
            } else {
                i32::from(self.open)
            },
        )
    }
}
