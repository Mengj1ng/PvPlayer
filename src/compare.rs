//! Two native video surfaces, audio always follows A. B has its own clock and
//! is aligned on seek, on pause and when drift exceeds the running tolerance.
use super::*;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Side,
    Diff,
    Wipe,
    A,
    B,
}
struct Host(HWND);
impl Drop for Host {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
type LayoutKey = (R, Mode, i32, bool, (i32, i32));
pub struct Compare {
    pub b: Session,
    host: Host,
    generation: u64,
    pub mode: Mode,
    pub offset: i32,
    pub split: f64,
    last_rect: Option<LayoutKey>,
    pub overlap: bool,
    pub matched: bool,
    pub synced: bool,
    last_seek: Option<Instant>,
    pub last_target: Option<f64>,
    running: bool,
    dragging: bool,
    speed: f64,
}
impl Compare {
    pub fn new(owner: HWND, a: &Session, file: PathBuf) -> Result<Self, String> {
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                null(),
                WS_CHILD | WS_DISABLED | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                0,
                0,
                1,
                1,
                owner,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        if hwnd.is_null() {
            return Err("无法创建第二画面".into());
        }
        let host = Host(hwnd);
        let m = engine::player(hwnd as isize, false)?;
        m.set("aid", &Value::Str("no".into()));
        m.set("mute", &Value::Flag(true));
        m.set("sub-visibility", &Value::Flag(false));
        let mut b = Session::new(m);
        b.audio_cfg = a.audio_cfg;
        b.pause_on_start = true;
        b.continue_playing = false;
        b.back = a.back;
        b.profile = a.profile;
        b.profile.apply(&b.m);
        b.open(vec![file]);
        Ok(Self {
            b,
            host,
            generation: a.generation,
            mode: Mode::Side,
            offset: 0,
            split: 0.5,
            last_rect: None,
            overlap: false,
            matched: false,
            synced: false,
            last_seek: None,
            last_target: None,
            running: false,
            dragging: false,
            speed: 1.,
        })
    }
    pub fn target(&self, a: &Session, t: f64) -> Option<f64> {
        let u = &self.b.st;
        let delta =
            a.st.timeline()
                .zip(u.timeline())
                .and_then(|(x, y)| x.offset_to(y))
                .unwrap_or_default();
        let at = t + delta + self.offset as f64 / u.fps;
        (self.b.ready && u.fps > 0. && at >= -0.00001 && at < u.dur - 0.00001).then(|| u.snap(at))
    }
    fn sync(&mut self, a: &Session) {
        self.b.poll();
        if self.b.monitor.lut != a.monitor.lut || self.b.monitor.enabled != a.monitor.enabled {
            self.b.monitor.lut.clone_from(&a.monitor.lut);
            self.b.monitor.enabled = a.monitor.enabled;
            self.b.monitor.apply(&self.b.m);
        }
        if self.b.profile != a.profile {
            self.b.profile = a.profile;
            a.profile.apply(&self.b.m);
        }
        if self.b.back != a.back {
            self.b.backdrop(a.back);
        }
        let (t, u) = (&a.st, &self.b.st);
        if !self.b.ready || u.dur <= 0. || u.fps <= 0. {
            self.overlap = false;
            return;
        }
        let offset = t
            .timeline()
            .zip(u.timeline())
            .and_then(|(tc, other)| tc.offset_to(other));
        self.matched = offset.is_some();
        let released = self.dragging && !a.scrubbing;
        self.dragging = a.scrubbing;
        let aiming = a.scrubbing || released || !a.settled();
        let base = if a.scrubbing || released {
            a.drag_target().unwrap_or_else(|| t.time())
        } else {
            t.time()
        };
        let target = base + offset.unwrap_or_default() + self.offset as f64 / u.fps;
        if a.scrubbing || released {
            self.overlap = target >= -0.00001 && target < u.dur - 0.00001;
            if self.running {
                self.b.m.set("pause", &Value::Flag(true));
                self.running = false;
            }
            if self.overlap && !released && a.quick.visible() && a.dragging_preview() {
                self.last_target = Some(target);
                self.last_seek = None;
            } else if self.overlap
                && (released
                    || self.last_seek.is_none()
                    || self
                        .last_target
                        .is_none_or(|v| (v - target).abs() * u.fps > 0.4))
            {
                let pos = u.snap(target);
                if released {
                    self.b.release_at(pos);
                } else if !a.use_proxy {
                    if !self.b.settled()
                        && self
                            .last_seek
                            .is_some_and(|x| x.elapsed() < Duration::from_millis(80))
                    {
                        return;
                    }
                    self.b.drag_seek(pos);
                }
                self.last_target = Some(target);
                self.last_seek = Some(Instant::now());
            }
            self.synced = false;
            return;
        }
        if !a.settled() && self.last_target.is_some() {
            return;
        }
        self.overlap = target >= -0.00001 && target < u.dur - 0.00001;
        let run = self.overlap && a.ready && !t.pause && !t.eof && !a.scrubbing;
        let drift = (target - u.time()).abs() * u.fps;
        let changed = self
            .last_target
            .is_none_or(|v| (v - target).abs() * u.fps > 0.4);
        let can_seek = !aiming
            && self.b.settled()
            && self
                .last_seek
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(if run { 450 } else { 55 }));
        let should_seek = self.overlap
            && can_seek
            && (self.last_target.is_none()
                || (if run {
                    drift > 2.5
                } else {
                    drift >= 0.5 || changed && drift > 0.4
                }));
        self.synced = self.overlap && self.b.settled() && drift < 0.5;
        if self.speed != t.rate && t.rate > 0. {
            self.speed = t.rate;
            self.b.m.set("speed", &Value::Double(t.rate));
        }
        if should_seek {
            self.b.seek(target.max(0.));
            self.last_seek = Some(Instant::now());
            self.last_target = Some(target);
            self.synced = false;
        }
        if run != self.running {
            self.running = run;
            self.b.m.set("pause", &Value::Flag(!run));
        }
    }
    pub fn layout(&mut self, mut r: R, visible: bool, trims: (i32, i32)) -> R {
        let mode = self.mode;
        let width = r.2;
        let show = visible && self.overlap && mode != Mode::A;
        let clip = if mode == Mode::Wipe {
            (self.split * width as f64) as i32
        } else {
            0
        };
        let key = (r, mode, clip, show, trims);
        let x = if mode == Mode::Side && show {
            width / 2
        } else {
            0
        };
        if self.last_rect != Some(key) && r.2 > 0 && r.3 > 0 {
            self.last_rect = Some(key);
            unsafe {
                let hwnd = self.host.0;
                let region = if mode == Mode::Wipe || trims != (0, 0) {
                    CreateRectRgn(clip, trims.0, width - x, r.3 - trims.1)
                } else {
                    null_mut()
                };
                if SetWindowRgn(hwnd, region, 1) == 0 && !region.is_null() {
                    DeleteObject(region);
                }
                SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    x,
                    r.1,
                    width - x,
                    r.3,
                    SWP_NOACTIVATE | if show { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW },
                );
            }
        }
        if x > 0 {
            r.2 = x;
        }
        r
    }
}
fn adjacent(
    items: &[PathBuf],
    a: &std::path::Path,
    b: &std::path::Path,
    forward: bool,
) -> Option<PathBuf> {
    let n = items.len();
    let start =
        items
            .iter()
            .position(|p| p == b)
            .unwrap_or(if forward { n.saturating_sub(1) } else { 0 });
    (1..=n)
        .map(|k| &items[(start + if forward { k } else { n - k }) % n])
        .find(|p| p.as_path() != a && p.as_path() != b && crate::library::video(p))
        .cloned()
}
#[test]
fn version_cycle_excludes_reference_and_audio() {
    let list = ["a.mp4", "b.mov", "c.mp4", "a.mp4", "d.mov", "sound.wav"].map(PathBuf::from);
    for (i, f, j) in [(1, true, 2), (1, false, 4), (4, true, 1), (4, false, 2)] {
        assert_eq!(
            adjacent(&list, &list[0], &list[i], f).as_ref(),
            Some(&list[j])
        );
    }
    assert!(adjacent(&list[..2], &list[0], &list[1], true).is_none());
    assert!(adjacent(&[], &list[0], &list[1], true).is_none());
}
impl App {
    pub fn adjacent_b(&self, forward: bool) -> Option<PathBuf> {
        let q = &self.session.queue;
        adjacent(
            q.items(),
            q.current()?,
            self.compare.as_ref()?.b.queue.current()?,
            forward,
        )
    }
    pub fn compare_file(&mut self, file: PathBuf) {
        if !self.session.ready || self.session.st.w <= 0 {
            self.session.notice = Some("请先打开主视频 A".into());
            return;
        }
        match Compare::new(self.win, &self.session, file) {
            Ok(mut c) => {
                if let Some(old) = &self.compare {
                    c.mode = old.mode;
                    c.split = old.split;
                    c.offset = old.offset;
                }
                c.b.m.set(
                    "video-zoom",
                    &Value::Double(
                        self.creator
                            .actual
                            .unwrap_or(review_tools::ZOOMS[self.prefs[prefs::video_zoom]])
                            .log2(),
                    ),
                );
                for (k, v) in ["video-pan-x", "video-pan-y"].into_iter().zip(self.pan.xy) {
                    c.b.m.set(k, &Value::Double(v));
                }
                self.compare = Some(c);
                self.v.hidden = false;
                self.tick();
            }
            Err(e) => self.session.notice = Some(e),
        }
    }
    pub fn compare_tick(&mut self) {
        let s = &self.session;
        if self
            .compare
            .as_ref()
            .is_some_and(|b| b.generation != s.generation)
        {
            self.compare = None;
        }
        self.v.wipe = None;
        self.v.banner = None;
        if let Some(b) = &mut self.compare {
            b.sync(s);
            let mode = match b.mode {
                Mode::Side => "左右",
                Mode::Diff => "差值 |A − B|",
                Mode::Wipe => "划像",
                Mode::A => "仅 A",
                Mode::B => "仅 B",
            };
            if b.mode == Mode::Wipe && b.overlap {
                self.v.wipe = Some(b.split);
            }
            let u = &b.b.st;
            let status = if !b.b.error.is_empty() {
                "B 加载失败"
            } else if !b.b.ready {
                "加载 B…"
            } else if !b.overlap {
                "无重合 · 仅 A"
            } else if s.scrubbing {
                "逐帧定位"
            } else if !b.synced && (s.st.pause || s.st.eof) {
                "对齐中"
            } else if b.matched {
                "源时码对齐"
            } else {
                "按片内时间"
            };
            let ta = if s.scrubbing {
                s.drag_target().unwrap_or(self.v.seek)
            } else {
                s.st.time()
            };
            let tb = if s.scrubbing {
                b.last_target.unwrap_or_else(|| u.time())
            } else {
                u.time()
            };
            self.v.banner = Some([
                format!("A  {}", s.st.tc_label(ta)),
                s.title.clone(),
                format!("B  {}", u.tc_label(tb)),
                b.b.title.clone(),
                format!(
                    "{mode}   {:+} 帧   {status}{}",
                    b.offset,
                    if (s.st.fps - u.fps).abs() > 0.001 {
                        " · 异帧率"
                    } else {
                        ""
                    }
                ),
            ]);
        }
    }
}
