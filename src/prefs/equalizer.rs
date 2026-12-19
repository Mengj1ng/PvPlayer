//! A draft belongs to the parent options window. Applying a preview only
//! changes the filter chain, never the device, file or saved configuration.
use super::*;
use std::cell::Cell;
const W: i32 = 728;
const H: i32 = 482;
pub(super) const FREQ: [i32; 10] = [31, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
type Values = [i16; 11];
#[derive(Default, Debug, PartialEq, Eq, Copy, Clone)]
pub(super) struct Curve {
    live: Option<Values>,
    custom: Option<Values>,
}
impl Curve {
    pub fn read(&mut self, line: &str) {
        let Some((key, v)) = line.split_once('=') else {
            return;
        };
        let slot = match key {
            "equalizer_db10" => &mut self.live,
            "custom_db10" => &mut self.custom,
            _ => return,
        };
        let Ok(vals) = v
            .split(',')
            .map(str::parse::<i16>)
            .collect::<Result<Vec<_>, _>>()
        else {
            return;
        };
        if vals.iter().all(|v| (-120..=120).contains(v))
            && let Ok(a) = vals.try_into()
        {
            *slot = Some(a);
        }
    }
    pub fn write(self, s: &mut String) {
        for (name, values) in [("equalizer_db10", self.live), ("custom_db10", self.custom)] {
            if let Some(arr) = values {
                s.push_str(&format!(
                    "{name}={}\n",
                    arr.map(|v| v.to_string()).join(",")
                ));
            }
        }
    }
}
pub(super) fn values(cfg: Prefs) -> Values {
    cfg.4.live.unwrap_or_else(|| {
        let mut a = [0; 11];
        for (i, k) in [
            band0, band1, band2, band3, band4, band5, band6, band7, band8, band9,
        ]
        .into_iter()
        .enumerate()
        {
            a[i + 1] = cfg[k] as i16 * 30 - 120;
        }
        a
    })
}
const BANK: [Values; 4] = [
    [0; 11],
    [-40, -40, -30, -20, -10, 0, 15, 30, 20, 5, -5],
    [-45, 20, 30, 10, 0, -10, 0, 15, 20, 5, 0],
    [-40, 15, 20, 10, 0, -10, 0, 10, 15, 20, 10],
];
thread_local! {
 static PANEL:RefCell<Option<PanelState>>=const{RefCell::new(None)};
 static PREVIEW:Cell<bool>=const{Cell::new(false)};
}
fn audition(cfg: Prefs) {
    APP.with(|a| {
        if let Some(app) = a.borrow().as_ref() {
            let s = &app.session;
            if s.audio_cfg[bitstream] == 0 && cfg[bitstream] == 0 {
                s.m.set(
                    "af",
                    &Value::Str(cfg.playback_filters(&s.layout, s.requested_rate)),
                );
                PREVIEW.set(true);
            }
        }
    });
}
pub(super) fn end_preview(app: &App) {
    if PREVIEW.replace(false) {
        let s = &app.session;
        s.m.set(
            "af",
            &Value::Str(s.audio_cfg.playback_filters(&s.layout, s.requested_rate)),
        );
    }
}
pub(super) fn restore() {
    APP.with(|a| {
        if let Some(app) = a.borrow().as_ref() {
            end_preview(app);
        }
    });
}
#[derive(Copy, Clone, Eq, PartialEq)]
enum Button {
    Preset(usize),
    Store,
    Power,
    Cancel,
    Accept,
    Band(usize),
    Number(usize),
}
use Button::*;
struct PanelState {
    cfg: Prefs,
    original: Prefs,
    scale: f32,
    focus: usize,
    mouse: (i32, i32),
    drag: Option<usize>,
    input: Option<String>,
    dirty: bool,
    hits: Vec<(R, Button)>,
    pressed: Option<Button>,
}
impl PanelState {
    fn new(cfg: Prefs, scale: f32) -> Self {
        Self {
            cfg,
            original: cfg,
            scale,
            focus: 1,
            mouse: (-1, -1),
            drag: None,
            input: None,
            dirty: false,
            hits: Vec::new(),
            pressed: None,
        }
    }
    fn hit(&self) -> Option<Button> {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.hit(self.mouse))
            .map(|h| h.1)
    }
    fn button(&mut self, c: &Canvas, r: R, b: Button, label: &str, on: bool) {
        let disabled = b == Preset(4) && self.cfg.4.custom.is_none();
        if !disabled {
            self.hits.push((r, b));
        }
        let bg = if self.pressed == Some(b) {
            c.p.selected
        } else if on {
            c.p.active
        } else if !disabled && r.hit(self.mouse) {
            c.p.hot
        } else {
            c.p.chip
        };
        c.round(r, 6, bg);
        c.text(
            r,
            label,
            13,
            if disabled {
                c.p.faint
            } else if on {
                c.p.accent
            } else {
                c.p.ink
            },
            true,
        );
    }
    fn paint(&mut self, c: &Canvas) {
        self.hits.clear();
        let vals = values(self.cfg);
        c.rect(R(0, 0, W, H), c.p.floor);
        c.text(R(23, 10, 380, 34), "图示均衡器", -18, c.p.ink, false);
        let on = self.cfg.flag(eq);
        self.button(
            c,
            R(W - 146, 11, 122, 30),
            Power,
            if on { "试听中" } else { "已旁通" },
            on,
        );
        for (i, label) in ["平直", "人声", "电影", "音乐", "自定义", "保存预设"]
            .iter()
            .enumerate()
        {
            self.button(
                c,
                R(24 + 114 * i as i32, 55, 108, 30),
                if i == 5 { Store } else { Preset(i) },
                label,
                if i == 4 {
                    self.cfg.4.custom == Some(vals) && !BANK.contains(&vals)
                } else {
                    i < 4 && vals == BANK[i]
                },
            );
        }
        let track = R(24, 97, W - 48, 288);
        c.round(track, 8, c.p.layer);
        let cx = |i: usize| 52 + 62 * i as i32;
        let y = |v: i16| 161 - v as i32 * 42 / 120;
        for i in [-120, 0, 120] {
            c.rect(
                R(102, y(i), W - 149, 1),
                if i == 0 { c.p.track } else { c.p.hot },
            );
        }
        c.rect(R(84, 115, 1, 250), c.p.track);
        for (v, tag) in [(120, "+12"), (0, "dB"), (-120, "−12")] {
            c.mono(R(30, y(v) - 10, 45, 20), tag, 12, c.p.dim, true);
        }
        let mut pts = Vec::new();
        // Smooth interpolation between control values, not a measured FFT.
        for i in 1..10 {
            for j in 0..=31 {
                let u = j as f32 / 31.;
                let t = u * u * (3. - 2. * u);
                pts.push((
                    (cx(i) + j * 2) as f32,
                    161. - (vals[i] as f32 + (vals[i + 1] - vals[i]) as f32 * t) * 42. / 120.,
                ));
            }
        }
        c.smooth_line(&pts, 1.7, if on { c.p.accent } else { c.p.dim });
        for (i, &v) in vals.iter().enumerate() {
            let x = cx(i);
            let col = if i == self.focus { c.p.accent } else { c.p.ink };
            if i != 0 {
                c.circle(x, y(v), 3, col);
            }
            let r = R(x - 23, 211, 46, 112);
            self.hits.push((r, Band(i)));
            let center = 267;
            let knob_y = center - v as i32 * 48 / 120;
            c.pill(R(x - 2, 219, 4, 96), c.p.track);
            c.pill(
                R(x - 2, center.min(knob_y), 4, (knob_y - center).abs()),
                c.p.accent,
            );
            c.circle(
                x,
                knob_y,
                if r.hit(self.mouse) || self.drag == Some(i) {
                    8
                } else {
                    6
                },
                col,
            );
            let r = R(x - 27, 326, 54, 26);
            self.hits.push((r, Number(i)));
            c.round(
                r,
                5,
                if r.hit(self.mouse) || self.focus == i {
                    c.p.hot
                } else {
                    c.p.chip
                },
            );
            let text = if i == self.focus
                && let Some(s) = &self.input
            {
                format!("{s}│")
            } else {
                format!("{:+.1}", v as f32 / 10.)
            };
            c.mono(r, &text, 12, col, true);
            c.text(
                R(x - 30, 354, 60, 24),
                [
                    "前级", "31", "63", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
                ][i],
                12,
                c.p.dim,
                true,
            );
        }
        let risk = vals[0] + vals[1..].iter().max().copied().unwrap_or(0) > 0;
        let bypass = self.cfg.flag(bitstream);
        c.text(
            R(24, 390, W - 48, 26),
            if bypass {
                "音频直通时无法试听"
            } else if risk {
                "增益可能导致削波，请降低前级"
            } else {
                "双击归零 · 单击数值输入 · 方向键微调"
            },
            13,
            if risk || bypass { 0xe89842 } else { c.p.dim },
            false,
        );
        self.button(c, R(W - 252, 431, 108, 32), Cancel, "取消", false);
        self.button(c, R(W - 132, 431, 108, 32), Accept, "确定", true);
    }
    fn change(&mut self, val: i16) {
        let mut arr = values(self.cfg);
        arr[self.focus] = val.clamp(-120, 120);
        self.cfg.4.live = Some(arr);
        self.cfg[eq] = 1;
        self.dirty = true;
    }
    fn commit(&mut self) {
        if let Some(text) = self.input.take()
            && let Ok(v) = text.parse::<f32>()
            && v.is_finite()
        {
            self.change((v * 10.).round() as i16);
        }
    }
    fn slider(&mut self) {
        self.change(((267 - self.mouse.1).clamp(-48, 48) as f32 * 2.5).round() as i16);
    }
    fn click(&mut self, b: Button) -> Option<bool> {
        match b {
            Cancel => return Some(false),
            Accept => {
                self.commit();
                return Some(true);
            }
            Preset(i) => {
                self.cfg.4.live = BANK.get(i).copied().or(self.cfg.4.custom);
                self.cfg[eq] = 1;
            }
            Store => self.cfg.4.custom = Some(values(self.cfg)),
            Power => self.cfg[eq] ^= 1,
            Number(i) => {
                self.focus = i;
                self.input = Some(String::new());
                return None;
            }
            Band(_) => return None,
        }
        self.dirty = true;
        None
    }
    fn key(&mut self, k: usize) -> Option<bool> {
        match k {
            27 if self.input.take().is_none() => return Some(false),
            13 if self.input.is_none() => return Some(true),
            13 => self.commit(),
            37 | 39 | 9 => {
                self.commit();
                self.focus = (self.focus
                    + if k == 37 || k == 9 && unsafe { GetKeyState(16) < 0 } {
                        10
                    } else {
                        1
                    })
                    % 11;
            }
            38 | 40 => {
                self.commit();
                self.change(values(self.cfg)[self.focus] + if k == 38 { 1 } else { -1 });
            }
            36 => self.change(0),
            32 => return self.click(Power),
            8 => {
                self.input.get_or_insert_default().pop();
            }
            49..=53 if unsafe { GetKeyState(17) < 0 } => {
                let i = k - 49;
                if i < 4 || self.cfg.4.custom.is_some() {
                    return self.click(Preset(i));
                }
            }
            83 if unsafe { GetKeyState(17) < 0 } => return self.click(Store),
            _ => {}
        }
        None
    }
}
pub fn open(owner: HWND, cfg: Prefs) {
    unsafe {
        let name = wide("PvPlayer.Eq");
        let module = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            lpszClassName: name.as_ptr(),
            hInstance: module,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        });
        let work = monitor(owner).rcWork;
        let scale = (GetDpiForWindow(owner) as f32 / 96.)
            .min((work.right - work.left - 8) as f32 / W as f32)
            .min((work.bottom - work.top - 8) as f32 / H as f32);
        let mut r = RECT::default();
        GetWindowRect(owner, &mut r);
        let (w, h) = (
            (W as f32 * scale).round() as i32,
            (H as f32 * scale).round() as i32,
        );
        PANEL.with(|p| p.replace(Some(PanelState::new(cfg, scale))));
        let win = CreateWindowExW(
            0,
            name.as_ptr(),
            wide(locale::tr("图示均衡器").as_ref()).as_ptr(),
            WS_POPUP,
            ((r.left + r.right - w) / 2).clamp(work.left, work.right - w),
            ((r.top + r.bottom - h) / 2).clamp(work.top, work.bottom - h),
            w,
            h,
            owner,
            null_mut(),
            module,
            null(),
        );
        if !win.is_null() {
            skin::frame(win, false);
            EnableWindow(owner, 0);
            if !cfg!(test) {
                ShowWindow(win, SW_SHOW);
                SetFocus(win);
            }
            SetTimer(win, 1, 48, None);
        }
    }
}
unsafe extern "system" fn proc(win: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        if let Some(v) = crate::frame_message(win, msg, w) {
            return v;
        }
        let mut close = None;
        let reply = PANEL.with(|p| {
            let mut guard = p.try_borrow_mut().ok()?;
            let e = guard.as_mut()?;
            let point = |l| {
                let (x, y) = xy(l);
                ((x as f32 / e.scale) as i32, (y as f32 / e.scale) as i32)
            };
            match msg {
                WM_CLOSE => close = Some(false),
                WM_ERASEBKGND => return Some(1),
                WM_NCHITTEST => {
                    let (x, y) = xy(l);
                    let mut pos = POINT { x, y };
                    ScreenToClient(win, &mut pos);
                    if pos.y < (45. * e.scale) as i32 && pos.x < ((W - 155) as f32 * e.scale) as i32
                    {
                        return Some(HTCAPTION as isize);
                    }
                    return Some(HTCLIENT as isize);
                }
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(win, &mut ps);
                    let mut r = RECT::default();
                    GetClientRect(win, &mut r);
                    let c = Canvas::new(dc, (r.right, r.bottom), e.scale);
                    e.paint(&c);
                    c.present(dc);
                    EndPaint(win, &ps);
                    return Some(0);
                }
                WM_TIMER => {
                    if std::mem::take(&mut e.dirty) {
                        audition(e.cfg);
                    }
                    return Some(0);
                }
                WM_MOUSEMOVE => {
                    e.mouse = point(l);
                    if e.drag.is_some() {
                        e.slider();
                    }
                }
                WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                    e.mouse = point(l);
                    e.commit();
                    let hit = e.hit();
                    match hit {
                        Some(Band(i) | Number(i)) if msg == WM_LBUTTONDBLCLK => {
                            e.focus = i;
                            e.change(0);
                        }
                        Some(Band(i)) => {
                            e.focus = i;
                            e.drag = Some(i);
                            SetCapture(win);
                            e.slider();
                        }
                        _ => {
                            e.pressed = hit;
                            SetCapture(win);
                        }
                    }
                }
                WM_LBUTTONUP => {
                    e.mouse = point(l);
                    if e.drag.take().is_some() {
                        e.slider();
                    } else if let Some(b) = e.pressed.take()
                        && e.hit() == Some(b)
                    {
                        close = e.click(b);
                    }
                    ReleaseCapture();
                }
                WM_CANCELMODE | WM_CAPTURECHANGED => {
                    e.drag = None;
                    e.pressed = None;
                }
                WM_KEYDOWN => close = e.key(w),
                WM_CHAR => {
                    if let Some(ch) = char::from_u32(w as u32)
                        && (ch.is_ascii_digit() || matches!(ch, '-' | '.' | '+' | ','))
                    {
                        let s = e.input.get_or_insert_default();
                        if s.len() < 5 {
                            s.push(if ch == ',' { '.' } else { ch });
                        }
                    }
                }
                _ => return None,
            }
            InvalidateRect(win, null(), 0);
            Some(0)
        });
        if let Some(accept) = close {
            let owner = GetWindow(win, GW_OWNER);
            if let Some(e) = PANEL.with(|p| p.take()) {
                if accept {
                    EDITOR.with(|v| {
                        if let Some(editor) = v.borrow_mut().as_mut() {
                            editor.draft = e.cfg;
                        }
                    });
                }
                audition(if accept { e.cfg } else { e.original });
            }
            EnableWindow(owner, 1);
            DestroyWindow(win);
            SetActiveWindow(owner);
            SetFocus(owner);
            InvalidateRect(owner, null(), 0);
            return 0;
        }
        reply.unwrap_or_else(|| DefWindowProcW(win, msg, w, l))
    }
}

#[test]
fn precision_legacy_and_cancel() {
    let old = Prefs::parse("eq=1\nband0=8\nband1=0");
    assert_eq!(values(old)[1..3], [120, -120]);
    let mut e = PanelState::new(old, 1.);
    e.input = Some("3.7".into());
    e.commit();
    e.click(Store);
    assert_eq!(e.cfg.filters("").matches("g=3.7").count(), 1);
    assert_eq!(Prefs::parse(&e.cfg.encode()), e.cfg);
    e.focus = 0;
    e.change(-45);
    assert!(e.cfg.filters("").contains("volume=-4.5dB"));
    e.key(32);
    assert!(!e.cfg.filters("").contains("equalizer="));
    assert_eq!(e.key(27), Some(false));
    assert_eq!(e.original, old);
}

#[cfg(test)]
pub(super) fn snapshot(dc: HDC, folder: PathBuf) {
    let mut e = PanelState::new(Prefs::default(), 1.);
    e.click(Preset(1));
    for n in 0..4 {
        locale::select(n);
        let c = Canvas::new(dc, (W, H), 1.);
        e.paint(&c);
        assert_eq!(e.hits.len(), 30);
        c.save_frame(folder.join(format!("eq-{n}-{W}x{H}.bgr")));
    }
    locale::select(0);
}
