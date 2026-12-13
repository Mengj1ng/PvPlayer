use crate::argus::{
    icon_motion::{Motion, Pose},
    theme,
};
use crate::{draw::*, session::Session};
use lumaplayer::engine::clock;
use std::time::Instant;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Action {
    #[default]
    Blank,
    Open,
    Menu,
    Pin,
    Min,
    Max,
    Close,
    Screen,
    Play,
    Prev,
    Next,
    List,
    Info,
    Seek,
    Volume,
    Mute,
    Speed,
    Alpha,
    Full,
    Color,
    Time,
    Pick(usize),
    Hide,
    BackFrame,
    ForwardFrame,
    Repeat,
    Stop,
    Options(usize),
    Folder,
    Reload,
    Hardware,
    Deband,
    About,
    Step(i32),
    Jump,
    LoopAB,
    SelectTrack(bool, i64),
    SetRate(usize),
    SetColor(usize),
    SetBackground(usize),
    Aspect(usize),
    Rotate,
    SubToggle,
    SubShift(i32),
    Gain(i32),
    Size(i32),
}
use Action::*;
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Panel {
    #[default]
    None,
    Queue,
    Media,
}
#[derive(Default)]
pub struct View {
    pub w: i32,
    pub tc_mode: bool,
    pub entry: Option<String>,
    pub info_scroll: usize,
    pub tab: f32,
    pub seek_hover: f32,
    pub motion: bool,
    pub tips: bool,
    pub hover: Option<Instant>,
    pub reveal: f32,
    pub motion_at: Option<Instant>,
    pub tab_start: f32,
    pub switched: Option<Instant>,
    pub playing: bool,
    pub h: i32,
    pub scale: f32,
    pub full: bool,
    pub hidden: bool,
    pub pinned: bool,
    pub maximized: bool,
    pub panel: Panel,
    pub offset: usize,
    pub mouse: (i32, i32),
    pub drag: Action,
    pub seek: f64,
    pub hits: Vec<(R, Action)>,
    pub toast: Option<(String, Instant)>,
}
pub fn blend(a: u32, b: u32, t: f32) -> u32 {
    let channel = |shift: u32| {
        let start = ((a >> shift) & 255) as f32;
        let end = ((b >> shift) & 255) as f32;
        ((start + (end - start) * t).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}
impl View {
    pub fn side(&self) -> i32 {
        if self.panel == Panel::None || self.hidden {
            0
        } else {
            304.min(self.w / 2)
        }
    }
    pub fn viewport(&self) -> R {
        let top = if self.full { 0 } else { 46 };
        R(
            0,
            top,
            self.w - self.side(),
            self.h - top - if self.hidden { 0 } else { 96 },
        )
    }
    pub fn rows(&self) -> usize {
        ((self.viewport().3 - 59) / 42).max(1) as usize
    }
    pub fn focus_row(&mut self, s: &Session) {
        self.offset = s
            .queue
            .cursor()
            .saturating_sub(self.rows() / 2)
            .min(s.queue.len().saturating_sub(self.rows()));
    }
    pub fn hit(&self) -> Action {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.hit(self.mouse))
            .map_or(Blank, |p| p.1)
    }
    pub fn fraction(&self, a: Action) -> f64 {
        self.hits
            .iter()
            .find(|(_, op)| *op == a)
            .map(|(r, _)| ((self.mouse.0 - r.0) as f64 / r.2 as f64).clamp(0., 1.))
            .unwrap_or_default()
    }
    fn button(&mut self, c: &Canvas, r: R, a: Action, active: bool) -> u32 {
        self.hits.push((r, a));
        let hover = r.hit(self.mouse);
        if hover || active {
            c.round(
                r,
                7,
                if a == Close {
                    blend(BAR, 0xc84459, self.reveal)
                } else if active {
                    ACTIVE
                } else {
                    blend(BAR, HOT, self.reveal)
                },
            );
        }
        if active {
            ACCENT
        } else if hover {
            INK
        } else {
            0xc1c8d9
        }
    }
    fn pose(&self, a: Action) -> Option<Pose> {
        if !self.motion {
            return None;
        }
        let now = Instant::now();
        if a == Play
            && let Some(t) = Motion::Enter.played(self.switched, now)
        {
            return Some(Motion::Enter.pose(t));
        }
        if self.hit() != a {
            return None;
        }
        let motion = match a {
            Options(_) => Motion::of("SettingsIcon"),
            Pin => Motion::of("PinIcon"),
            Prev | BackFrame => Motion::Nudge(-2., 0.),
            Next | ForwardFrame => Motion::of("ArrowRightIcon"),
            Repeat => Motion::of("RefreshIcon"),
            Menu => Motion::of("ChevronDown"),
            _ => Motion::Pop,
        };
        motion.played(self.hover, now).map(|t| motion.pose(t))
    }
    pub fn animate(&mut self) -> bool {
        let target = if self.panel == Panel::Media { 1. } else { 0. };
        let k = self
            .motion_at
            .map_or(1., |at| (at.elapsed().as_secs_f32() * 1000. / SLOW).min(1.));
        let hot = self.hit() == Seek || self.drag == Seek;
        let progress = self
            .hover
            .map_or(1., |at| (at.elapsed().as_secs_f32() * 1000. / MED).min(1.));
        let (tab, seek, reveal) = if self.motion {
            (
                self.tab_start + (target - self.tab_start) * theme::ease_move(k),
                if hot { theme::ease_out(progress) } else { 0. },
                theme::ease_out(progress),
            )
        } else {
            (target, if hot { 1. } else { 0. }, 1.)
        };
        let dirty = (self.motion
            && self
                .toast
                .as_ref()
                .is_some_and(|(_, at)| at.elapsed().as_millis() > 1400))
            || self.tab != tab
            || self.seek_hover != seek
            || self.reveal != reveal
            || (self.motion
                && (self.hover.is_some_and(|t| t.elapsed().as_millis() < 660)
                    || self.switched.is_some_and(|t| t.elapsed().as_millis() < 300)));
        self.tab = tab;
        self.seek_hover = seek;
        self.reveal = reveal;
        dirty
    }
    pub fn paint(&mut self, c: &Canvas, s: &Session) {
        self.hits.clear();
        let (w, h) = (self.w, self.h);
        let area = self.viewport();
        let R(_, top, vw, vh) = area;
        let (cx, cy) = area.mid();
        self.hits.push((area, Screen));
        if !s.ready || s.st.w == 0 {
            c.welcome(area);
            let compact = vh < 330;
            let y = cy - if compact { 70 } else { 91 };
            if s.loading {
                c.circle(cx, cy - 22, 23, ACTIVE);
                c.logo(cx + 2, cy - 22, 23);
                c.text(R(20, cy + 14, vw - 40, 26), &s.title, 14, INK, true);
            } else {
                let r = if compact { 28 } else { 40 };
                c.round(R(cx - r - 6, y - r + 7, r * 2, r * 2), r / 3, 0x203647);
                c.round(R(cx - r + 2, y - r, r * 2, r * 2), r / 3, 0x315267);
                c.round(
                    R(cx - r + 3, y - r + 1, r * 2 - 2, r * 2 - 2),
                    r / 3,
                    0x243540,
                );
                c.logo(cx + 5, y, r * 5 / 4);
                let label = if s.ready { &s.title } else { "Luma Player" };
                c.text(R(18, y + r + 12, vw - 36, 35), label, -24, INK, true);
                if !s.ready {
                    let btn = R(cx - 89, cy + 22, 178, 42);
                    self.hits.push((btn, Open));
                    c.round(
                        btn,
                        10,
                        if btn.hit(self.mouse) {
                            blend(ACCENT, 0x86d6ff, self.reveal)
                        } else {
                            ACCENT
                        },
                    );
                    folder(c, cx - 62, cy + 43, ON);
                    c.text(R(cx - 49, cy + 22, 78, 42), "打开文件", -15, ON, true);
                    c.round(R(cx + 31, cy + 32, 46, 22), 5, 0x39a6e0);
                    c.text(R(cx + 31, cy + 32, 46, 22), "F3", -12, ON, true);
                    c.text(
                        R(12, cy + 75, vw - 24, 24),
                        if s.error.is_empty() {
                            "也可以将视频、音频或文件夹拖到这里"
                        } else {
                            &s.error
                        },
                        13,
                        if s.error.is_empty() { DIM } else { DANGER },
                        true,
                    );
                } else {
                    c.text(
                        R(20, cy + 32, vw - 40, 26),
                        &format!("{}    ·    {} Hz", s.st.audio.to_uppercase(), s.st.hz),
                        14,
                        MINT,
                        true,
                    );
                }
            }
        }
        if self.hidden {
            return;
        }
        if !self.full {
            c.rect(R(0, 0, w, 46), BAR);
            let color = self.button(c, R(7, 6, 146, 34), Menu, false);
            c.logo(26, 23, 20);
            c.text(R(44, 0, 86, 46), "Luma Player", -14, INK, false);
            c.icon(138, 23, self.pose(Menu), |_| {
                c.stroke(&[(134, 21), (138, 25), (142, 21)], 1.6, color)
            });
            c.rect(R(0, 45, w, 1), EDGE);
            let mut end = w - 225;
            if w >= 810 {
                let tag = if s.ready {
                    format!("{}  ·  {}", s.st.hdr(), s.profile.label())
                } else {
                    "色彩管理".into()
                };
                let cw = if s.ready { 178 } else { 98 };
                let r = R(end - cw, 8, cw, 30);
                self.hits.push((r, Color));
                c.round(r, 7, if r.hit(self.mouse) { 0x334d5b } else { ACTIVE });
                c.circle(r.0 + 14, 23, 3, ACCENT);
                c.text(R(r.0 + 23, 8, cw - 27, 30), &tag, 12, ACCENT, false);
                end -= cw + 10;
            }
            c.text(R(166, 0, end - 172, 46), &s.title, 13, DIM, false);
            for (i, a) in [Close, Full, Max, Min, Pin].into_iter().enumerate() {
                let x = w - 25 - 43 * i as i32;
                let color = self.button(c, R(x - 20, 6, 40, 34), a, a == Pin && self.pinned);
                let line = |p: &[(i32, i32)]| c.stroke(p, 1.35, color);
                c.icon(x, 23, self.pose(a), |_| match a {
                    Full => corners(c, x, 23, color),
                    Min => line(&[(x - 5, 23), (x + 5, 23)]),
                    Max => {
                        let n = if self.maximized { 3 } else { 0 };
                        line(&[
                            (x - 5, 18 + n),
                            (x + 5 - n, 18 + n),
                            (x + 5 - n, 28),
                            (x - 5, 28),
                            (x - 5, 18 + n),
                        ]);
                        if self.maximized {
                            line(&[(x - 2, 18), (x + 5, 18), (x + 5, 25)])
                        }
                    }
                    Close => {
                        line(&[(x - 5, 18), (x + 5, 28)]);
                        line(&[(x + 5, 18), (x - 5, 28)])
                    }
                    Pin => {
                        line(&[(x - 5, 17), (x + 5, 17)]);
                        line(&[
                            (x - 3, 17),
                            (x - 3, 22),
                            (x - 6, 25),
                            (x + 6, 25),
                            (x + 3, 22),
                            (x + 3, 17),
                        ]);
                        line(&[(x, 25), (x, 30)])
                    }
                    _ => {}
                });
            }
        }
        if self.side() > 0 {
            let sw = self.side();
            c.rect(R(vw, top, sw, vh), LAYER);
            c.rect(R(vw, top, 1, vh), 0x2d3036);
            let tw = (sw - 62) / 2;
            for (i, act) in [List, Info].into_iter().enumerate() {
                let r = R(vw + 10 + tw * i as i32, top + 4, tw, 40);
                self.hits.push((r, act));
                let sel = (i == 0) == (self.panel == Panel::Queue);
                c.text(
                    r,
                    &if i == 0 {
                        format!("播放列表  {}", s.queue.len())
                    } else {
                        "媒体信息".into()
                    },
                    -13,
                    if sel || r.hit(self.mouse) { INK } else { DIM },
                    true,
                );
            }
            c.rect(R(vw + 13, top + 46, sw - 26, 1), EDGE);
            c.round(
                R(
                    vw + 22 + (self.tab * tw as f32) as i32,
                    top + 44,
                    tw - 24,
                    3,
                ),
                2,
                MINT,
            );
            let color = self.button(c, R(w - 42, top + 9, 32, 32), Hide, false);
            c.stroke(&[(w - 31, top + 20), (w - 21, top + 30)], 1.5, color);
            c.stroke(&[(w - 31, top + 30), (w - 21, top + 20)], 1.5, color);
            if self.panel == Panel::Queue {
                if s.queue.is_empty() {
                    c.text(R(vw, cy - 20, sw, 40), "拖入文件或文件夹", 14, DIM, true);
                }
                self.offset = self.offset.min(s.queue.len().saturating_sub(self.rows()));
                for (i, p) in s
                    .queue
                    .items()
                    .iter()
                    .enumerate()
                    .skip(self.offset)
                    .take(self.rows())
                {
                    let y = top + 50 + (i - self.offset) as i32 * 42;
                    let active = i == s.queue.cursor();
                    let col = self.button(c, R(vw + 9, y, sw - 18, 38), Pick(i), active);
                    c.text(
                        R(vw + 11, y, 39, 38),
                        &format!("{:02}", i + 1),
                        12,
                        if active { MINT } else { DIM },
                        true,
                    );
                    c.text(
                        R(vw + 54, y, sw - 74, 38),
                        &p.file_name().unwrap_or_default().to_string_lossy(),
                        13,
                        col,
                        false,
                    );
                }
            } else {
                let t = &s.st;
                if s.ready {
                    let ext = s
                        .queue
                        .current()
                        .and_then(|p| p.extension())
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_ascii_uppercase();
                    let tc = t.timeline();
                    let timebase = tc.map_or_else(
                        || "—".into(),
                        |tc| {
                            format!(
                                "{} · {}",
                                if tc.sourced { "源时码" } else { "相对" },
                                if tc.drop_frame() { "DF" } else { "NDF" }
                            )
                        },
                    );
                    let lines = [
                        (
                            "文件",
                            format!("{}  ·  {:.1} MB", ext, t.bytes as f64 / 1e6),
                        ),
                        (
                            "画面",
                            format!("{} × {}   {}", t.w, t.h, t.codec.to_uppercase()),
                        ),
                        (
                            "解码",
                            format!(
                                "{}   {}",
                                if t.hw == "no" { "CPU" } else { &t.hw },
                                if t.surface.is_empty() {
                                    &t.pix
                                } else {
                                    &t.surface
                                }
                            ),
                        ),
                        ("帧率", format!("{:.3} fps", t.fps)),
                        ("时间码", timebase),
                        (
                            "帧序号",
                            tc.map_or_else(
                                || "—".into(),
                                |tc| format!("#{}   /   {}", tc.frame(t.time()), tc.frame(t.dur)),
                            ),
                        ),
                        (
                            "丢帧",
                            format!("显示 {}    解码 {}", t.drops, t.decoder_drops),
                        ),
                        (
                            "Alpha",
                            if t.has_alpha() {
                                format!("有   ·   {}背景", s.back.label())
                            } else {
                                "未检测到".into()
                            },
                        ),
                        (
                            "音频",
                            if t.hz > 0 {
                                format!("{}   ·   {} Hz", t.audio.to_uppercase(), t.hz)
                            } else {
                                "—".into()
                            },
                        ),
                        ("源信号", format!("{}   {}", t.prim, t.gamma)),
                        ("矩阵", format!("{}   {}", t.matrix, t.range)),
                        (
                            "亮度",
                            if t.peak > 0. {
                                format!(
                                    "{:.0} nit   ·   CLL {}",
                                    t.peak,
                                    if t.cll > 0. {
                                        format!("{:.0}", t.cll)
                                    } else {
                                        "—".into()
                                    }
                                )
                            } else {
                                "—".into()
                            },
                        ),
                        ("渲染目标", format!("{}   {}", t.out_prim, t.out_gamma)),
                    ];
                    let step = ((vh - 112) / 13).clamp(19, 34);
                    let page = ((vh - 108) / step).clamp(1, 13) as usize;
                    self.info_scroll = self.info_scroll.min(lines.len() - page);
                    for (i, (label, value)) in
                        lines.iter().skip(self.info_scroll).take(page).enumerate()
                    {
                        let y = top + 54 + i as i32 * step;
                        c.text(R(vw + 18, y, 73, step), label, 13, DIM, false);
                        c.text(
                            R(vw + 96, y, sw - 107, step),
                            value,
                            13,
                            if *label == "源信号"
                                || *label == "渲染目标"
                                || (*label == "Alpha" && t.has_alpha())
                            {
                                MINT
                            } else {
                                INK
                            },
                            false,
                        )
                    }
                    if page < lines.len() {
                        c.round(
                            R(
                                w - 6,
                                top + 54 + self.info_scroll as i32 * (vh - 115) / 13,
                                3,
                                page as i32 * (vh - 115) / 13,
                            ),
                            2,
                            DIM,
                        );
                    }
                    let r = R(vw + 14, top + vh - 46, sw - 28, 34);
                    self.hits.push((r, Color));
                    c.round(r, 7, if r.hit(self.mouse) { 0x334d5b } else { ACTIVE });
                    c.text(
                        r,
                        &format!("色彩管理    ·    {}     ›", s.profile.label()),
                        -13,
                        MINT,
                        true,
                    );
                } else {
                    c.text(R(vw, cy - 20, sw, 40), "请先打开文件", 14, DIM, true)
                }
            }
        }
        c.rect(R(0, h - 96, w, 96), BAR);
        let y = h - 75;
        let mid = w / 2;
        let t = &s.st;
        let time = if self.drag == Seek {
            self.seek
        } else {
            t.time()
        };
        let pct = if t.dur > 0. {
            (time / t.dur).clamp(0., 1.)
        } else {
            0.
        };
        let show_tc = self.tc_mode && t.timeline().is_some();
        let pad = 18;
        let len = w - 2 * pad;
        let dx = (pct * len as f64) as i32;
        let seek_area = R(pad, y - 11, len, 22);
        self.hits.push((seek_area, Seek));
        let half = 2 + (self.seek_hover * 2.).round() as i32;
        c.round(R(pad, y - half, len, 2 * half), half, 0x383d47);
        c.round(R(pad, y - half, dx, 2 * half), half, ACCENT);
        if seek_area.hit(self.mouse) {
            c.rect(R(self.mouse.0 - 1, y - 6, 2, 12), INK);
        }
        for p in [t.a, t.b].into_iter().flatten() {
            if t.dur > 0. {
                c.rect(R(pad + (p / t.dur * len as f64) as i32, y - 5, 2, 10), MINT)
            }
        }
        c.circle(
            pad + dx,
            y,
            5 + (self.seek_hover * 3.).round() as i32,
            ACCENT,
        );
        let y = h - 34;
        let wide = w >= 875;
        let r = R(10, y - 20, 42, 40);
        self.hits.push((r, Play));
        let bg = if r.hit(self.mouse) {
            blend(ACCENT, 0x85d8ff, self.reveal)
        } else {
            ACCENT
        };
        c.round(r, 9, bg);
        c.icon(31, y, self.pose(Play), |alpha| {
            let col = blend(bg, ON, alpha);
            if s.ready && !t.pause && !t.eof {
                for off in [-6, 2] {
                    c.round(R(31 + off, y - 8, 4, 16), 1, col);
                }
            } else {
                c.poly(&[(26, y - 9), (41, y), (26, y + 9)], col);
            }
        });
        for (i, a) in [Stop, Prev, Next, BackFrame, ForwardFrame, Repeat]
            .into_iter()
            .enumerate()
        {
            if !wide && i >= 3 {
                break;
            }
            let x = 73 + i as i32 * 36;
            let col = self.button(c, R(x - 17, y - 17, 34, 34), a, a == Repeat && s.repeat);
            c.icon(x, y, self.pose(a), |_| {
                let sign = if matches!(a, Prev | BackFrame) { -1 } else { 1 };
                match a {
                    Stop => c.round(R(x - 6, y - 6, 12, 12), 2, col),
                    Prev | Next => {
                        c.poly(
                            &[
                                (x - 6 * sign, y - 7),
                                (x + 4 * sign, y),
                                (x - 6 * sign, y + 7),
                            ],
                            col,
                        );
                        c.stroke(&[(x + 6 * sign, y - 6), (x + 6 * sign, y + 6)], 1.8, col);
                    }
                    BackFrame | ForwardFrame => {
                        c.stroke(
                            &[
                                (x - 4 * sign, y - 6),
                                (x + 2 * sign, y),
                                (x - 4 * sign, y + 6),
                            ],
                            1.7,
                            col,
                        );
                        c.stroke(&[(x + 6 * sign, y - 6), (x + 6 * sign, y + 6)], 1.6, col);
                    }
                    _ => {
                        c.stroke(
                            &[(x - 8, y), (x - 8, y - 5), (x + 7, y - 5), (x + 4, y - 8)],
                            1.6,
                            col,
                        );
                        c.stroke(
                            &[(x + 8, y), (x + 8, y + 5), (x - 7, y + 5), (x - 4, y + 8)],
                            1.6,
                            col,
                        );
                    }
                }
            });
        }
        let tx = if wide { 280 } else { 164 };
        let vx = w - if wide { 375 } else { 335 };
        let counter = R(tx, y - 17, vx - tx - 20, 34);
        self.hits.push((counter, Time));
        let label = if show_tc {
            t.tc_label(time)
        } else {
            clock(time)
        };
        if counter.hit(self.mouse) {
            c.round(counter, 6, HOT);
        }
        c.text(
            R(tx + 5, y - 17, counter.2 - 6, 34),
            &label,
            -13,
            if show_tc { ACCENT } else { INK },
            false,
        );
        let off = if show_tc {
            105
        } else if t.dur >= 3600. {
            75
        } else {
            54
        };
        if counter.2 >= off + 70 {
            let mut end = format!("/   {}", clock(t.dur));
            if show_tc && counter.2 >= off + 164 {
                end.push_str(&format!(
                    "     ·     #{}",
                    t.timeline().unwrap().frame(time)
                ));
            }
            c.text(
                R(tx + off, y - 17, counter.2 - off, 34),
                &end,
                13,
                DIM,
                false,
            );
        }
        let col = self.button(c, R(vx - 16, y - 17, 32, 34), Mute, t.mute);
        c.icon(vx, y, self.pose(Mute), |_| {
            c.poly(
                &[
                    (vx - 9, y - 3),
                    (vx - 5, y - 3),
                    (vx, y - 8),
                    (vx, y + 8),
                    (vx - 5, y + 3),
                    (vx - 9, y + 3),
                ],
                col,
            );
            if t.mute || t.vol == 0. {
                c.stroke(&[(vx + 4, y - 3), (vx + 10, y + 3)], 1.6, col);
                c.stroke(&[(vx + 10, y - 3), (vx + 4, y + 3)], 1.6, col);
            } else {
                c.stroke(&[(vx + 4, y - 4), (vx + 6, y), (vx + 4, y + 4)], 1.5, col);
                c.stroke(&[(vx + 8, y - 7), (vx + 11, y), (vx + 8, y + 7)], 1.5, col);
            }
        });
        let len = if wide { 88 } else { 56 };
        let x = vx + 24;
        self.hits.push((R(x, y - 12, len, 24), Volume));
        let vol = (len as f64 * t.vol / 100.) as i32;
        c.round(R(x, y - 2, len, 4), 2, FAINT);
        c.round(R(x, y - 2, vol, 4), 2, if t.mute { DIM } else { ACCENT });
        c.circle(x + vol, y, 5, INK);
        if w >= 1010 {
            let x = w - 418;
            let col = self.button(c, R(x - 18, y - 17, 36, 34), Open, false);
            c.icon(x, y, self.pose(Open), |_| folder(c, x, y, col));
        }
        for (i, a) in [List, Options(0), Full, Info, Alpha, Speed]
            .into_iter()
            .enumerate()
        {
            let x = w - 28 - 38 * i as i32 - if a == Speed { 6 } else { 0 };
            let active = match a {
                List => self.panel == Panel::Queue,
                Info => self.panel == Panel::Media,
                Alpha => t.has_alpha(),
                _ => false,
            };
            let wid = if a == Speed { 46 } else { 34 };
            let r = R(x - wid / 2, y - 17, wid, 34);
            let col = self.button(c, r, a, active);
            c.icon(x, y, self.pose(a), |_| match a {
                Speed => c.text(r, &format!("{}×", t.rate), -13, col, true),
                Alpha => {
                    for i in 0..3 {
                        for j in 0..3 {
                            c.rect(
                                R(x - 8 + i * 5, y - 8 + j * 5, 5, 5),
                                if (i + j) % 2 == 0 { col } else { FAINT },
                            );
                        }
                    }
                }
                List => {
                    for n in [-6, 0, 6] {
                        c.circle(x - 8, y + n, 1, col);
                        c.stroke(&[(x - 3, y + n), (x + 8, y + n)], 1.6, col);
                    }
                }
                Info => {
                    c.circle(x, y, 9, col);
                    c.circle(x, y, 7, BAR);
                    c.circle(x, y - 4, 1, col);
                    c.round(R(x - 1, y, 2, 5), 1, col);
                }
                Options(_) => c.gear(x, y, col, BAR),
                Full => corners(c, x, y, col),
                _ => {}
            });
        }
        let tip = match self.hit() {
            Stop => "关闭播放  F4",
            Options(_) => "选项  F5",
            Open => "打开文件  F3",
            Time => "切换时间码  C",
            Alpha => "透明背景  G",
            Speed => "播放速度",
            List => "播放列表  F6",
            Info => "播放信息  Tab",
            Full => "全屏  Enter",
            Mute => "静音  M",
            Prev => "上一个",
            Next => "下一个",
            BackFrame => "上一帧  ,",
            ForwardFrame => "下一帧  .",
            Repeat => "单曲循环",
            Play => "播放 / 暂停  Space",
            _ => "",
        };
        if let Some(digits) = &self.entry {
            c.round(R(mid - 206, h - 93, 412, 34), 8, ACTIVE);
            c.text(
                R(mid - 201, h - 93, 402, 34),
                &format!("输入时码    {:_<8}    ·    Enter 跳转    Esc 取消", digits),
                13,
                MINT,
                true,
            );
        } else if let Some((s, at)) = &self.toast {
            let exit = if self.motion {
                theme::ease_in((at.elapsed().as_secs_f32() - 1.43) / 0.17)
            } else {
                0.
            };
            c.round(R(mid - 185, h - 93, 370, 34), 8, blend(HOT, BAR, exit));
            c.text(
                R(mid - 179, h - 93, 358, 34),
                s,
                13,
                blend(INK, BAR, exit),
                true,
            );
        } else if self.tips
            && !tip.is_empty()
            && self.drag == Blank
            && self.hover.is_some_and(|at| at.elapsed().as_millis() > 380)
        {
            let x = (self.mouse.0 - 68).clamp(pad, (w - 136 - pad).max(pad));
            c.round(R(x, h - 93, 136, 30), 7, HOT);
            c.text(R(x, h - 93, 136, 30), tip, 12, INK, true)
        }
    }
}
fn folder(c: &Canvas, x: i32, y: i32, color: u32) {
    c.stroke(
        &[
            (x - 8, y + 6),
            (x - 8, y - 7),
            (x - 2, y - 7),
            (x + 1, y - 4),
            (x + 8, y - 4),
            (x + 8, y + 6),
            (x - 8, y + 6),
        ],
        1.6,
        color,
    );
    c.stroke(&[(x - 8, y - 1), (x + 8, y - 1)], 1.5, color)
}

fn corners(c: &Canvas, x: i32, y: i32, col: u32) {
    for a in [-1, 1] {
        for b in [-1, 1] {
            c.stroke(
                &[
                    (x + a * 3, y + b * 8),
                    (x + a * 8, y + b * 8),
                    (x + a * 8, y + b * 3),
                ],
                1.6,
                col,
            );
        }
    }
}
