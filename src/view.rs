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
    Pick(usize),
    Hide,
    BackFrame,
    ForwardFrame,
    Repeat,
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
impl View {
    pub fn side(&self) -> i32 {
        if self.panel == Panel::None || self.hidden {
            0
        } else {
            280.min(self.w / 2)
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
                    0xc84459
                } else if active {
                    0x313753
                } else {
                    HOT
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
    pub fn paint(&mut self, c: &Canvas, s: &Session) {
        self.hits.clear();
        let (w, h) = (self.w, self.h);
        let area = self.viewport();
        let R(_, top, vw, vh) = area;
        let (cx, cy) = area.mid();
        self.hits.push((area, Screen));
        if !s.ready || s.st.w == 0 {
            c.waves(area);
            let small = vh < 340;
            let logo_y = cy - if small { 47 } else { 64 };
            c.logo(cx + 3, logo_y, if small { 55 } else { 84 });
            if s.ready || s.loading {
                c.text(R(20, cy, vw - 40, 36), &s.title, -18, INK, true);
                c.text(
                    R(20, cy + 37, vw - 40, 26),
                    if s.ready {
                        "音频播放"
                    } else {
                        "正在打开…"
                    },
                    13,
                    DIM,
                    true,
                );
            } else {
                let r = R(cx - 88, cy + 9, 176, 44);
                self.hits.push((r, Open));
                c.round(
                    r,
                    11,
                    if r.hit(self.mouse) {
                        0xc3c9ff
                    } else {
                        0xa7b1ff
                    },
                );
                folder(c, cx - 53, cy + 31, 0x171936);
                c.text(
                    R(cx - 34, cy + 9, 112, 44),
                    "打开媒体文件",
                    -15,
                    0x151936,
                    true,
                );
                c.text(
                    R(12, cy + 64, vw - 24, 25),
                    if s.error.is_empty() {
                        "拖入视频、音频或文件夹     ·     Ctrl + O"
                    } else {
                        &s.error
                    },
                    13,
                    if s.error.is_empty() { DIM } else { 0xff989d },
                    true,
                );
            }
        }
        if self.hidden {
            return;
        }
        if !self.full {
            c.rect(R(0, 0, w, 46), BAR);
            c.logo(27, 23, 23);
            c.text(R(48, 0, 76, 46), "Luma", -18, INK, false);
            let color = self.button(c, R(111, 7, 34, 32), Menu, false);
            for i in [-5, 0, 5] {
                c.stroke(&[(121, 23 + i), (135, 23 + i)], 1.6, color)
            }
            let color = self.button(c, R(150, 7, 34, 32), Open, false);
            folder(c, 167, 23, color);
            c.text(R(194, 0, w - 388, 46), &s.title, 13, 0xb8bfd3, true);
            for (i, a) in [Close, Max, Min, Pin].into_iter().enumerate() {
                let x = w - 25 - 43 * i as i32;
                let color = self.button(c, R(x - 20, 6, 40, 34), a, a == Pin && self.pinned);
                let line = |p: &[(i32, i32)]| c.stroke(p, 1.35, color);
                match a {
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
                }
            }
        }
        if self.side() > 0 {
            let sw = self.side();
            c.rect(R(vw, top, sw, vh), 0x191c27);
            c.rect(R(vw, top, 1, vh), 0x303444);
            c.text(
                R(vw + 18, top, sw - 72, 50),
                &if self.panel == Panel::Media {
                    "媒体信息".into()
                } else {
                    format!("播放列表   {}", s.queue.len())
                },
                -15,
                INK,
                false,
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
                let lines = [
                    (
                        "容器",
                        s.queue
                            .current()
                            .and_then(|p| p.extension())
                            .map(|e| e.to_string_lossy().to_ascii_uppercase())
                            .unwrap_or_else(|| t.container.clone()),
                    ),
                    ("画面尺寸", format!("{} × {}", t.w, t.h)),
                    ("视频编码", t.codec.clone()),
                    ("像素格式", t.pix.clone()),
                    (
                        "Alpha",
                        if t.has_alpha() {
                            "含 Alpha 分量".into()
                        } else {
                            "未检测到".into()
                        },
                    ),
                    ("帧率", format!("{:.3} fps", t.fps)),
                    (
                        "视频解码",
                        if t.hw == "no" {
                            "软件解码".into()
                        } else {
                            t.hw.clone()
                        },
                    ),
                    ("丢帧", t.drops.to_string()),
                    ("音频编码", t.audio.clone()),
                    (
                        "采样率",
                        if t.hz == 0 {
                            String::new()
                        } else {
                            format!("{} Hz", t.hz)
                        },
                    ),
                    ("透明背景", s.back.label().to_string()),
                ];
                let step = ((vh - 58) / 11).clamp(17, 39);
                if s.ready {
                    for (i, (label, value)) in lines.iter().enumerate() {
                        let y = top + 50 + i as i32 * step;
                        c.text(R(vw + 18, y, 78, step), label, 13, DIM, false);
                        c.text(
                            R(vw + 98, y, sw - 110, step),
                            if value.is_empty() { "—" } else { value },
                            13,
                            if i == 4 && t.has_alpha() { MINT } else { INK },
                            false,
                        );
                    }
                } else {
                    c.text(R(vw, cy - 20, sw, 40), "请先打开文件", 14, DIM, true)
                }
            }
        }
        c.rect(R(0, h - 96, w, 96), BAR);
        let y = h - 75;
        let mid = w / 2;
        let t = &s.st;
        let time = if self.drag == Seek { self.seek } else { t.pos };
        let pct = if t.dur > 0. {
            (time / t.dur).clamp(0., 1.)
        } else {
            0.
        };
        let pad = if t.dur >= 3600. { 92 } else { 76 };
        let len = w - 2 * pad;
        let dx = (pct * len as f64) as i32;
        c.text(R(0, y - 13, pad, 26), &clock(time), -13, INK, true);
        c.text(R(w - pad, y - 13, pad, 26), &clock(t.dur), 13, DIM, true);
        let seek_area = R(pad, y - 11, len, 22);
        self.hits.push((seek_area, Seek));
        c.round(R(pad, y - 2, len, 4), 2, 0x3a4051);
        c.round(R(pad, y - 2, dx, 4), 2, ACCENT);
        for p in [t.a, t.b].into_iter().flatten() {
            if t.dur > 0. {
                c.rect(R(pad + (p / t.dur * len as f64) as i32, y - 5, 2, 10), MINT)
            }
        }
        c.circle(
            pad + dx,
            y,
            if self.drag == Seek || seek_area.hit(self.mouse) {
                7
            } else {
                5
            },
            ACCENT,
        );
        let y = h - 33;
        let col = self.button(c, R(15, y - 17, 34, 34), Mute, false);
        c.poly(
            &[
                (23, y - 3),
                (27, y - 3),
                (32, y - 8),
                (32, y + 8),
                (27, y + 3),
                (23, y + 3),
            ],
            col,
        );
        if t.mute || t.vol == 0. {
            c.stroke(&[(36, y - 3), (42, y + 3)], 1.5, col);
            c.stroke(&[(42, y - 3), (36, y + 3)], 1.5, col)
        } else {
            c.stroke(&[(36, y - 4), (38, y), (36, y + 4)], 1.6, col);
            c.stroke(&[(40, y - 7), (43, y), (40, y + 7)], 1.6, col)
        }
        let len = if w < 800 { 65 } else { 88 };
        self.hits.push((R(56, y - 11, len, 22), Volume));
        let vol = (len as f64 * t.vol / 100.) as i32;
        c.round(R(56, y - 2, len, 4), 2, 0x42485b);
        c.round(R(56, y - 2, vol, 4), 2, if t.mute { DIM } else { INK });
        c.circle(56 + vol, y, 5, INK);
        if w >= 800 {
            c.text(
                R(68 + len, y - 13, 45, 26),
                &format!("{:.0}%", t.vol),
                12,
                DIM,
                false,
            );
        }
        if w >= 925 {
            let x = 229;
            let col = self.button(c, R(x - 19, y - 17, 38, 34), Repeat, s.repeat);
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
        let r = R(mid - 23, y - 23, 46, 46);
        self.hits.push((r, Play));
        c.circle(
            mid,
            y,
            22,
            if r.hit(self.mouse) { 0xcbd1ff } else { ACCENT },
        );
        if s.ready && !t.pause && !t.eof {
            for off in [-6, 2] {
                c.round(R(mid + off, y - 8, 4, 16), 2, 0x11172b)
            }
        } else {
            c.poly(
                &[(mid - 5, y - 9), (mid + 10, y), (mid - 5, y + 9)],
                0x151b32,
            )
        }
        for sign in [-1, 1] {
            let x = mid + sign * 50;
            let col = self.button(
                c,
                R(x - 18, y - 17, 36, 34),
                if sign < 0 { Prev } else { Next },
                false,
            );
            c.poly(
                &[
                    (x - 6 * sign, y - 7),
                    (x + 4 * sign, y),
                    (x - 6 * sign, y + 7),
                ],
                col,
            );
            c.stroke(&[(x + 6 * sign, y - 6), (x + 6 * sign, y + 6)], 2., col);
            if w >= 820 {
                let x = mid + sign * 91;
                let col = self.button(
                    c,
                    R(x - 18, y - 17, 36, 34),
                    if sign < 0 { BackFrame } else { ForwardFrame },
                    false,
                );
                c.stroke(
                    &[
                        (x - 4 * sign, y - 6),
                        (x + 2 * sign, y),
                        (x - 4 * sign, y + 6),
                    ],
                    1.8,
                    col,
                );
                c.stroke(&[(x + 6 * sign, y - 6), (x + 6 * sign, y + 6)], 1.6, col);
            }
        }
        for (i, a) in [Full, List, Info, Alpha, Speed].into_iter().enumerate() {
            let x = w - 31 - 41 * i as i32 - if a == Speed { 7 } else { 0 };
            let active = match a {
                List => self.panel == Panel::Queue,
                Info => self.panel == Panel::Media,
                Alpha => t.has_alpha(),
                _ => false,
            };
            let wid = if a == Speed { 54 } else { 36 };
            let r = R(x - wid / 2, y - 17, wid, 34);
            let col = self.button(c, r, a, active);
            match a {
                Speed => c.text(r, &format!("{}×", t.rate), -13, col, true),
                Alpha => {
                    let col = if active { MINT } else { col };
                    for i in 0..3 {
                        for j in 0..3 {
                            c.rect(
                                R(x - 8 + i * 5, y - 8 + j * 5, 5, 5),
                                if (i + j) % 2 == 0 { col } else { 0x52586d },
                            )
                        }
                    }
                }
                List => {
                    for n in [-6, 0, 6] {
                        c.circle(x - 8, y + n, 1, col);
                        c.stroke(&[(x - 3, y + n), (x + 8, y + n)], 1.6, col)
                    }
                }
                Info => {
                    c.circle(x, y, 9, col);
                    c.circle(x, y, 7, BAR);
                    c.text(r, "i", -13, col, true);
                }
                Full => {
                    for a in [-1, 1] {
                        for b in [-1, 1] {
                            c.stroke(
                                &[
                                    (x + a * 3, y + b * 8),
                                    (x + a * 8, y + b * 8),
                                    (x + a * 8, y + b * 3),
                                ],
                                1.8,
                                col,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        let tip = match self.hit() {
            Alpha => "透明背景  G",
            Speed => "播放速度",
            List => "播放列表  L",
            Info => "媒体信息  I",
            Full => "全屏  F",
            Mute => "静音  M",
            Prev => "上一个",
            Next => "下一个",
            BackFrame => "上一帧  ,",
            ForwardFrame => "下一帧  .",
            Repeat => "单曲循环",
            Play => "播放 / 暂停  Space",
            _ => "",
        };
        if let Some((s, _)) = &self.toast {
            c.round(R(mid - 185, h - 93, 370, 34), 8, HOT);
            c.text(R(mid - 179, h - 93, 358, 34), s, 13, INK, true);
        } else if !tip.is_empty() {
            let x = (self.mouse.0 - 69).clamp(pad, (w - 138 - pad).max(pad));
            c.round(R(x, h - 93, 138, 30), 7, HOT);
            c.text(R(x, h - 93, 138, 30), tip, 12, INK, true);
        } else if seek_area.hit(self.mouse) && t.dur > 0. {
            c.text(
                R(self.mouse.0 - 40, h - 96, 80, 16),
                &clock(self.fraction(Seek) * t.dur),
                12,
                MINT,
                true,
            );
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
