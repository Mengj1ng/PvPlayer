use crate::argus::{
    icon_motion::{Motion, Pose},
    theme,
};
use crate::{draw::*, session::Session};
use pvplayer::engine::clock;
use std::time::Instant;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Action {
    #[default]
    Blank,
    ChannelView(crate::inspect::Channel),
    Interpret(crate::inspect::Interpretation),
    Pixel,
    StudioToggle(crate::prefs::Key),
    LutOpen,
    LutSwitch,
    LutRemove,
    Review,
    Scopes,
    ExportFrame,
    FloatScope,
    ScopeHold,
    ScopeGain,
    ScopeEngine,
    ScopeExpand,
    ChartOpen(usize),
    ScopeSelect(usize),
    CompareOpen,
    CompareMode(crate::compare::Mode),
    CompareFlip,
    CompareEnd,
    Offset,
    AddNote,
    NoteAt(u64),
    DeleteNotes,
    SaveNotes,
    ColorStrip,
    ClearCache,
    Divider,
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
    Point(usize),
    VideoTrack(i64),
    Chapter(usize),
    Capture(bool),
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
    Scopes,
}
#[derive(Default)]
pub struct View {
    pub deck: i32,
    pub detached: bool,
    pub scope_expand: bool,
    pub banner: Option<[String; 5]>,
    pub sample: Option<String>,
    pub wipe: Option<f64>,
    pub input: Option<String>,
    pub w: i32,
    pub tc_mode: usize,
    pub launch_at: Option<Instant>,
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
    pub epoch: u64,
    pub entered: Option<Instant>,
    pub loading_since: Option<Instant>,
    pub first_frame: bool,
    pub h: i32,
    pub scale: f32,
    pub full: bool,
    pub hidden: bool,
    pub slide: f32,
    pub slide_at: Option<Instant>,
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
// 0 ms mark rises, 75 ms wordmark arrives, 120 ms actions settle. Controls stay live.
const LAUNCH_MS: f32 = 480.;
impl View {
    pub fn launch(&mut self) {
        self.launch_at = self.motion.then(Instant::now);
    }
    fn launch_stage(&self, delay: f32) -> f32 {
        if !self.motion {
            return 1.;
        }
        self.launch_at.map_or(1., |at| {
            let t =
                ((at.elapsed().as_secs_f32() * 1000. - delay) / (LAUNCH_MS - delay)).clamp(0., 1.);
            theme::ease_enter(t)
        })
    }
    pub fn side(&self) -> i32 {
        if self.panel == Panel::None || self.hidden {
            0
        } else {
            if self.panel == Panel::Scopes {
                if self.scope_expand {
                    (self.w * 72 / 100).min(1720)
                } else {
                    (self.w / 2).min(1280)
                }
            } else {
                304.min(self.w / 2)
            }
        }
    }
    pub fn controls(&mut self, hide: bool) -> bool {
        let target = if hide { 1. } else { 0. };
        let prev = self.slide;
        if !self.motion || !self.full {
            self.slide = target;
        } else if prev != target {
            let now = Instant::now();
            let dt = self
                .slide_at
                .replace(now)
                .map_or(0.016, |t| now.duration_since(t).as_secs_f32().min(0.05));
            self.slide = (prev + (target - prev).signum() * dt / if hide { 0.18 } else { 0.135 })
                .clamp(0., 1.);
        }
        if self.slide == target {
            self.slide_at = None;
        }
        self.hidden = self.slide == 1.;
        prev != self.slide
    }
    fn offset(&self) -> i32 {
        let t = self.slide;
        ((96 + self.deck) as f32 * theme::ease_move(t)).round() as i32
    }
    pub fn viewport(&self) -> R {
        let top = if self.full { 0 } else { 46 } + if self.banner.is_some() { 32 } else { 0 };
        R(
            0,
            top,
            self.w - self.side(),
            self.h - top - 96 - self.deck + self.offset(),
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
    pub(crate) fn button(&mut self, c: &Canvas, r: R, a: Action, active: bool) -> u32 {
        self.hits.push((r, a));
        let hover = r.hit(self.mouse);
        if hover || active {
            c.round(
                r,
                10,
                if a == Close {
                    blend(c.p.bar, 0xc84459, self.reveal)
                } else if active {
                    c.p.active
                } else {
                    blend(c.p.bar, c.p.hot, self.reveal)
                },
            );
        }
        if hover && a == Close && self.reveal > 0.55 {
            0xffffff
        } else if active {
            c.p.accent
        } else if hover {
            c.p.ink
        } else {
            c.p.icon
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
    pub fn opening(&mut self, epoch: u64, loading: bool, ready: bool) {
        if self.epoch != epoch {
            self.epoch = epoch;
            self.loading_since = (loading && self.motion).then(Instant::now);
            self.entered = None;
            self.first_frame = false;
        }
        if ready && !self.first_frame {
            self.first_frame = true;
            self.entered = self.motion.then(Instant::now);
            self.loading_since = None;
        }
        if !self.motion || (!loading && !ready) {
            self.loading_since = None;
            self.entered = None;
        }
    }
    fn load_progress(&self) -> f32 {
        self.loading_since
            .map_or(1., |at| (at.elapsed().as_secs_f32() * 1000. / MED).min(1.))
    }
    fn entry_progress(&self) -> f32 {
        self.entered
            .map_or(1., |at| (at.elapsed().as_secs_f32() * 1000. / SLOW).min(1.))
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
        let launching = self.launch_at.is_some();
        if self.launch_stage(0.) >= 0.99999 {
            self.launch_at = None;
        }
        let dirty = launching
            || (self.motion
                && self
                    .motion_at
                    .is_some_and(|at| at.elapsed().as_millis() <= 175))
            || self.load_progress() < 1.
            || self.entry_progress() < 1.
            || (self.motion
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
        let finish = self.entry_progress() >= 1. && self.entered.take().is_some();
        self.tab = tab;
        self.seek_hover = seek;
        self.reveal = reveal;
        dirty || finish
    }
    pub fn paint(&mut self, c: &Canvas, s: &Session) {
        self.hits.clear();
        let (w, h) = (self.w, self.h);
        let area = self.viewport();
        let R(_, top, vw, vh) = area;
        let (cx, cy) = area.mid();
        self.hits.push((area, Screen));
        if let Some(line) = &self.banner {
            c.rect(R(0, top - 32, w, 32), c.p.layer);
            if line[2].is_empty() {
                c.text(R(18, top - 32, w - 36, 32), &line[0], 13, c.p.ink, false);
            } else {
                let center = (w / 4).clamp(130, 250);
                let side = (w - center) / 2;
                for (x, k) in [(12, 0), (w - side + 8, 2)] {
                    c.mono(R(x, top - 32, 124, 32), &line[k], 13, c.p.accent, false);
                    if side > 155 {
                        c.text(
                            R(x + 125, top - 32, side - 145, 32),
                            &line[k + 1],
                            12,
                            c.p.ink,
                            false,
                        );
                    }
                }
                c.text(R(side, top - 32, center, 32), &line[4], 12, c.p.dim, true);
            }
            if let Some(f) = self.wipe {
                let x = (f * vw as f64) as i32;
                c.round(R(x - 10, top - 6, 20, 6), 3, c.p.accent);
                self.hits.push((R(x - 10, top - 10, 20, vh + 10), Divider));
            }
        }
        if !s.ready || s.st.w == 0 {
            c.rect(area, c.p.floor);
            let compact = vh < 340 || vw < 455;
            let y = cy - if compact { 74 } else { 94 };
            if s.loading {
                let t = self.load_progress();
                let offset = ((1. - theme::ease_out(t)) * 6.) as i32;
                c.logo(
                    cx,
                    cy - 20 + offset,
                    (100. - 12. * theme::ease_move(t)) as i32,
                );
                c.text(R(20, cy + 20, vw - 40, 24), &s.title, 13, c.p.dim, true);
            } else {
                let mark = 1. - self.launch_stage(0.);
                let word = 1. - self.launch_stage(75.);
                let actions = 1. - self.launch_stage(120.);
                let size = if compact { 78 } else { 122 };
                let word_y = y + size / 2 - 2 + (word * 14.) as i32;
                c.logo(
                    cx,
                    y - 5 + (mark * 23.) as i32,
                    (size as f32 * (1. - 0.28 * mark)).round() as i32,
                );
                if !s.ready {
                    c.text(
                        R(12, word_y, vw - 24, 46),
                        "PvPlayer",
                        if compact { -26 } else { -32 },
                        blend(c.p.ink, c.p.floor, word),
                        true,
                    );
                    let by = cy + if compact { 22 } else { 46 } + (actions * 12.) as i32;
                    let bx = cx - 111;
                    let btn = R(bx, by, 166, 46);
                    let dir = R(bx + 176, by, 46, 46);
                    self.hits.push((btn, Open));
                    self.hits.push((dir, Folder));
                    let over = btn.hit(self.mouse);
                    let bg = if over {
                        blend(c.p.accent, c.p.ink, self.reveal * 0.13)
                    } else {
                        c.p.accent
                    };
                    let bg = blend(bg, c.p.floor, actions);
                    let fg = blend(c.p.on, c.p.floor, actions);
                    c.round(btn, 13, bg);
                    c.icon(bx + 25, by + 23, self.pose(Open), |_| {
                        c.glyph(ant::PLAY_CIRCLE, bx + 25, by + 23, 19, fg)
                    });
                    c.text(R(bx + 37, by, 74, 46), "打开文件", -15, fg, true);
                    c.round(R(bx + 118, by + 11, 33, 24), 8, blend(bg, fg, 0.12));
                    c.text(R(bx + 118, by + 11, 33, 24), "F3", -12, fg, true);
                    c.round(
                        dir,
                        15,
                        if dir.hit(self.mouse) {
                            c.p.active
                        } else {
                            blend(c.p.bar, c.p.floor, actions)
                        },
                    );
                    c.icon(bx + 199, by + 23, self.pose(Folder), |_| {
                        c.glyph(
                            ant::FOLDER,
                            bx + 199,
                            by + 23,
                            19,
                            blend(c.p.icon, c.p.floor, actions),
                        )
                    });
                    let hint = if dir.hit(self.mouse) {
                        "打开文件夹   F2"
                    } else if s.error.is_empty() {
                        "或将视频、音频、文件夹拖到这里"
                    } else {
                        &s.error
                    };
                    c.text(
                        R(12, by + 57, vw - 24, 25),
                        hint,
                        13,
                        if s.error.is_empty() {
                            blend(c.p.dim, c.p.floor, actions)
                        } else {
                            c.p.danger
                        },
                        true,
                    );
                } else {
                    c.text(R(20, word_y, vw - 40, 42), &s.title, -22, c.p.ink, true);
                    c.mono(
                        R(16, word_y + 48, vw - 32, 26),
                        &format!("{}    /    {} Hz", s.st.audio.to_uppercase(), s.st.hz),
                        14,
                        c.p.dim,
                        true,
                    );
                }
            }
        }
        if self.hidden {
            return;
        }
        if !self.full {
            c.rect(R(0, 0, w, 46), c.p.bar);
            let color = self.button(c, R(7, 6, 144, 34), Menu, false);
            c.logo(28, 23, 26);
            c.text(R(48, 0, 78, 46), "PvPlayer", -15, c.p.ink, false);
            c.icon(136, 23, self.pose(Menu), |_| {
                c.glyph(ant::DOWN, 136, 23, 11, color)
            });
            let mut end = w - 225;
            if w >= 810 {
                let cw = if s.ready { 178 } else { 96 };
                let r = R(end - cw, 8, cw, 30);
                if s.ready {
                    let tag = format!("{}  ·  {}", s.st.hdr(), s.profile.label());
                    self.hits.push((r, Color));
                    c.round(
                        r,
                        12,
                        if r.hit(self.mouse) {
                            c.p.active
                        } else {
                            c.p.hot
                        },
                    );
                    c.circle(r.0 + 14, 23, 4, c.p.mint);
                    c.text(R(r.0 + 23, 8, cw - 27, 30), &tag, 12, c.p.accent, false);
                } else {
                    let col = self.button(c, r, Color, false);
                    c.icon(r.0 + 16, 23, self.pose(Color), |_| {
                        c.glyph(ant::BG_COLORS, r.0 + 16, 23, 16, col)
                    });
                    c.text(R(r.0 + 28, 8, 61, 30), "色彩管理", 13, col, true);
                }
                end -= cw + 8;
            }
            if w >= 930 {
                let r = R(end - 78, 8, 74, 30);
                let col = self.button(c, r, Scopes, self.panel == Panel::Scopes);
                c.icon(r.0 + 15, 23, self.pose(Scopes), |_| {
                    c.glyph(ant::LINE_CHART, r.0 + 15, 23, 16, col)
                });
                c.text(R(r.0 + 25, 8, 46, 30), "监看", 13, col, true);
                end -= 80;
            }
            if w >= 790 {
                let r = R(end - 78, 8, 74, 30);
                let col = self.button(c, r, Review, false);
                c.icon(r.0 + 17, 23, self.pose(Review), |_| {
                    c.glyph(ant::EYE, r.0 + 17, 23, 17, col)
                });
                c.text(R(r.0 + 25, 8, 46, 30), "审片", 13, col, true);
                end -= 86;
            }
            let left = (1. - theme::ease_enter(self.entry_progress())).max(0.);
            c.text(
                R(157 + (left * 13.) as i32, 0, end - 162, 46),
                &s.title,
                13,
                blend(c.p.dim, c.p.bar, left * 0.7),
                false,
            );
            for (i, a) in [Close, Full, Max, Min, Pin].into_iter().enumerate() {
                let x = w - 25 - 43 * i as i32;
                let color = self.button(c, R(x - 20, 6, 40, 34), a, a == Pin && self.pinned);
                let glyph = match a {
                    Full => ant::FULLSCREEN,
                    Min => ant::MINUS,
                    Max if self.maximized => ant::COPY,
                    Max => ant::BORDER,
                    Close => ant::CLOSE,
                    Pin if self.pinned => ant::PUSHPIN_FILLED,
                    Pin => ant::PUSHPIN,
                    _ => unreachable!(),
                };
                c.icon(x, 23, self.pose(a), |_| {
                    c.glyph(
                        glyph,
                        x,
                        23,
                        if matches!(a, Pin | Full) { 16 } else { 13 },
                        color,
                    )
                });
            }
        }
        if self.side() > 0 && self.panel == Panel::Scopes {
            self.scope_dock(c, s, R(vw, top, self.side(), vh));
        } else if self.side() > 0 {
            let sw = self.side();
            c.rect(R(vw, top, sw, vh), c.p.floor);
            let dy = if self.motion {
                self.motion_at.map_or(0, |at| {
                    ((1. - theme::ease_enter(at.elapsed().as_secs_f32() / 0.146)) * 9.).round()
                        as i32
                })
            } else {
                0
            };
            let top = top + dy;
            let vh = vh - dy;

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
                    if sel || r.hit(self.mouse) {
                        c.p.ink
                    } else {
                        c.p.dim
                    },
                    true,
                );
            }

            c.round(
                R(
                    vw + 10 + tw / 2 - 12 + (self.tab * tw as f32) as i32,
                    top + 44,
                    24,
                    3,
                ),
                2,
                c.p.mint,
            );
            let color = self.button(c, R(w - 42, top + 9, 32, 32), Hide, false);
            c.glyph(ant::CLOSE, w - 26, top + 25, 13, color);
            if self.panel == Panel::Queue {
                if s.queue.is_empty() {
                    c.text(
                        R(vw, cy - 20, sw, 40),
                        "拖入文件或文件夹",
                        14,
                        c.p.dim,
                        true,
                    );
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
                        if active { c.p.mint } else { c.p.dim },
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
                    let stats = &s.health;
                    let chart = R(vw + 16, top + 52, sw - 32, 42);
                    let mut selected = 9;
                    for (i, data) in stats.history.iter().enumerate() {
                        let x = chart.0 + chart.2 * i as i32 / 10;
                        let col = R(x, chart.1, chart.2 / 10, chart.3);
                        let hovered = col.hit(self.mouse);
                        if hovered {
                            selected = i;
                        }
                        let count = data.vo + data.decoder;
                        let height = if count > 0 {
                            (6 + count.min(11) * 2) as i32
                        } else {
                            3
                        };
                        c.round(
                            R(x + 1, chart.1 + 29 - height, col.2 - 4, height),
                            3,
                            if count > 0 {
                                c.p.danger
                            } else if hovered || i == 9 {
                                c.p.accent
                            } else {
                                c.p.track
                            },
                        );
                    }
                    let sample = stats.history[selected];
                    let delay = sample
                        .seconds
                        .map_or_else(|| "—".into(), |v| format!("{v:.2} s"));
                    let seek = if selected == 9 {
                        stats.latest
                    } else {
                        sample.seek_ms
                    }
                    .map_or_else(|| "—".into(), |n| format!("{n} ms"));
                    c.text(
                        R(vw + 18, top + 85, sw - 36, 22),
                        &format!(
                            "{}    显示 +{}   解码 +{}    缓冲 {}",
                            if selected == 9 {
                                "当前".into()
                            } else {
                                format!("{} 秒前", 9 - selected)
                            },
                            sample.vo,
                            sample.decoder,
                            delay
                        ),
                        12,
                        c.p.dim,
                        false,
                    );
                    let lines = [
                        ("近 10 秒", stats.summary()),
                        ("定位耗时", seek),
                        (
                            "预览调度",
                            if !s.adaptive {
                                "手动常开"
                            } else if s.health.constrained() && !t.pause {
                                "降载 · 仅缓存"
                            } else {
                                "自动"
                            }
                            .into(),
                        ),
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
                        ("视频码率", t.bitrate(0)),
                        ("音频码率", t.bitrate(1)),
                        ("总平均码率", t.bitrate(2)),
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
                                format!(
                                    "{} · {}底",
                                    s.monitor.interpretation.label(&t.alpha),
                                    s.back.label()
                                )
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
                        ("监看变换", s.profile.label().into()),
                        (
                            "监看 LUT",
                            if s.monitor.channel == crate::inspect::Channel::AlphaOnly {
                                "灰度旁路".into()
                            } else {
                                s.monitor.name()
                            },
                        ),
                        ("渲染目标", format!("{}   {}", t.out_prim, t.out_gamma)),
                    ];
                    let rows = lines.len() as i32;
                    let step = ((vh - 170) / rows).clamp(22, 32);
                    let page = ((vh - 168) / step).clamp(1, rows) as usize;
                    self.info_scroll = self.info_scroll.min(lines.len() - page);
                    for (i, (label, value)) in
                        lines.iter().skip(self.info_scroll).take(page).enumerate()
                    {
                        let y = top + 114 + i as i32 * step;
                        c.text(R(vw + 18, y, 73, step), label, 13, c.p.dim, false);
                        c.text(
                            R(vw + 96, y, sw - 107, step),
                            value,
                            13,
                            if *label == "源信号"
                                || *label == "渲染目标"
                                || (*label == "Alpha" && t.has_alpha())
                            {
                                c.p.mint
                            } else {
                                c.p.ink
                            },
                            false,
                        )
                    }
                    if page < lines.len() {
                        c.round(
                            R(
                                w - 6,
                                top + 114 + self.info_scroll as i32 * (vh - 170) / rows,
                                3,
                                page as i32 * (vh - 170) / rows,
                            ),
                            2,
                            c.p.dim,
                        );
                    }
                    let r = R(vw + 14, top + vh - 46, sw - 28, 34);
                    self.hits.push((r, Color));
                    c.round(
                        r,
                        7,
                        if r.hit(self.mouse) {
                            c.p.active
                        } else {
                            c.p.hot
                        },
                    );
                    c.text(
                        r,
                        &format!("色彩管理    ·    {}     ›", s.profile.label()),
                        -13,
                        c.p.mint,
                        true,
                    );
                } else {
                    c.text(R(vw, cy - 20, sw, 40), "请先打开文件", 14, c.p.dim, true)
                }
            }
        }
        let h = h + self.offset();
        if self.deck > 0 {
            s.studio.paint(self, c, s, h - 96);
        }
        c.rect(R(0, h - 96, w, 96), c.p.bar);
        if let Some(label) = &self.input {
            self.hits.retain(|(r, _)| r.1 < h - 96);
            c.text(R(32, h - 88, w - 64, 30), label, 13, c.p.dim, false);
            c.round(R(18, h - 55, w - 36, 42), 13, c.p.layer);
            return;
        }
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
        let show_tc = (self.tc_mode != 0 || self.drag == Seek) && t.timeline().is_some();
        let pad = 18;
        let len = w - 2 * pad;
        let dx = (pct * len as f64) as i32;
        let seek_area = R(pad, y - 11, len, 22);
        self.hits.push((seek_area, Seek));
        if s.strip_enabled {
            let width = s.strip.colors.len() as i32;
            c.pill(R(pad, y - 17, len, 9), c.p.track);
            if width > 0 {
                c.clipped_bitmap(R(pad, y - 17, len, 9), width, &s.strip.raster);
                if s.strip.busy() {
                    c.rect(
                        R(pad, y - 19, len * s.strip.done as i32 / width, 1),
                        c.p.mint,
                    );
                }
            }
        }
        let mut note_tip = None;
        if t.dur > 0.
            && let Some(tc) = t.timeline()
        {
            for note in &s.notes.items {
                let x = pad + (tc.seconds(note.frame) / t.dur * len as f64).round() as i32;
                c.round(R(x - 3, y + 7, 6, 10), 3, c.p.mint);
                let r = R(x - 6, y + 5, 12, 15);
                self.hits.push((r, NoteAt(note.frame)));
                if r.hit(self.mouse) {
                    note_tip = Some(note.text.as_str());
                }
            }
        }
        let half = 2 + (self.seek_hover * 2.).round() as i32;
        c.pill(R(pad, y - half, len, 2 * half), c.p.track);
        c.pill(R(pad, y - half, dx, 2 * half), c.p.accent);
        let pulse = (std::f32::consts::PI * self.entry_progress()).sin().max(0.);
        if pulse > 0. && self.drag != Seek {
            let r = 10 + (pulse * 3.).round() as i32;
            c.circle(pad + dx, y, r, blend(c.p.bar, c.p.accent, pulse * 0.18));
        }
        if seek_area.hit(self.mouse) {
            c.rect(R(self.mouse.0 - 1, y - 6, 2, 12), c.p.ink);
        }
        for p in [t.a, t.b].into_iter().flatten() {
            if t.dur > 0. {
                c.rect(
                    R(pad + (p / t.dur * len as f64) as i32, y - 5, 2, 10),
                    c.p.mint,
                )
            }
        }
        c.circle(
            pad + dx,
            y,
            5 + (self.seek_hover * 3.).round() as i32,
            c.p.accent,
        );
        let y = h - 34;
        let wide = w >= 875;
        let r = R(16, y - 20, 40, 40);
        self.hits.push((r, Play));
        let bg = if r.hit(self.mouse) {
            blend(c.p.accent, c.p.ink, 0.12 * self.reveal)
        } else {
            c.p.accent
        };
        c.circle(36, y, 20, bg);
        c.icon(36, y, self.pose(Play), |alpha| {
            let col = blend(bg, c.p.on, alpha);
            if s.ready && !t.pause && !t.eof {
                c.glyph(ant::PAUSE, 36, y, 20, col);
            } else {
                c.glyph(ant::CARET_RIGHT_FILLED, 37, y, 24, col);
            }
        });
        for (i, a) in [Stop, Prev, Next, BackFrame, ForwardFrame, Repeat]
            .into_iter()
            .enumerate()
        {
            if !wide && i >= 3 {
                break;
            }
            let x = 78 + i as i32 * 36;
            let col = self.button(c, R(x - 17, y - 17, 34, 34), a, a == Repeat && s.repeat);
            c.icon(x, y, self.pose(a), |_| {
                match a {
                    // A solid transport stop square is distinct from the prohibition sign.
                    Stop => c.round(R(x - 6, y - 6, 12, 12), 3, col),
                    Prev => c.glyph(ant::FAST_BACKWARD, x, y, 20, col),
                    Next => c.glyph(ant::FAST_FORWARD, x, y, 20, col),
                    BackFrame => c.glyph(ant::STEP_BACKWARD, x, y, 20, col),
                    ForwardFrame => c.glyph(ant::STEP_FORWARD, x, y, 20, col),
                    Repeat => c.glyph(ant::RETWEET, x, y, 18, col),
                    _ => unreachable!(),
                }
            });
        }
        let tx = if wide { 286 } else { 170 };
        let vx = w - if wide { 375 } else { 335 };
        let counter = R(tx, y - 17, vx - tx - if w >= 1010 { 66 } else { 20 }, 34);
        self.hits.push((counter, Time));
        let tag = if show_tc {
            if self.tc_mode == 1 && t.timeline().is_some_and(|tc| tc.sourced) {
                "源时码"
            } else {
                "片内帧"
            }
        } else {
            "进度"
        };
        let label = t.label(
            if self.drag == Seek && self.tc_mode == 0 {
                2
            } else {
                self.tc_mode
            },
            time,
        );
        let tag_w = if show_tc { 50 } else { 36 };
        if counter.hit(self.mouse) {
            c.round(counter, 10, c.p.hot);
        }
        let narrow = counter.2 < 155;
        let top = if narrow { y - 15 } else { y - 17 };
        let line = if narrow { 19 } else { 34 };
        c.text(
            R(
                tx + 5,
                if narrow { y - 20 } else { top },
                tag_w,
                if narrow { 16 } else { line },
            ),
            tag,
            12,
            c.p.dim,
            false,
        );
        c.mono(
            R(
                tx + 5 + if narrow { 0 } else { tag_w },
                if narrow { y - 3 } else { top },
                if narrow {
                    counter.2 - 4
                } else {
                    counter.2 - tag_w - 4
                },
                line,
            ),
            &label,
            14,
            if show_tc { c.p.accent } else { c.p.ink },
            false,
        );
        let off = if show_tc {
            168
        } else if t.dur >= 3600. {
            125
        } else {
            98
        };
        if !show_tc && counter.2 >= off + 66 {
            c.mono(
                R(tx + off, y - 17, counter.2 - off, 34),
                &format!("/  {}", clock(t.dur)),
                13,
                c.p.dim,
                false,
            );
        }
        if show_tc && let Some(tc) = t.timeline() {
            if counter.2 >= off + 65 {
                c.mono(
                    R(tx + off, y - 17, counter.2 - off, 34),
                    &format!("#{}", tc.frame(t.clamp(time))),
                    13,
                    c.p.dim,
                    false,
                );
            }
            if counter.2 >= off + 185 {
                c.mono(
                    R(tx + off + 80, y - 17, counter.2 - off - 80, 34),
                    &format!("{} / {}", clock(time), clock(t.dur)),
                    12,
                    c.p.dim,
                    false,
                );
            }
        }
        let col = self.button(c, R(vx - 16, y - 17, 32, 34), Mute, t.mute);
        c.icon(vx, y, self.pose(Mute), |_| {
            let icon = if t.mute || t.vol == 0. {
                ant::MUTED
            } else {
                ant::SOUND
            };
            if t.mute || t.vol == 0. {
                c.stroke(
                    &[
                        (vx - 9, y - 3),
                        (vx - 6, y - 3),
                        (vx - 2, y - 7),
                        (vx - 2, y + 7),
                        (vx - 6, y + 3),
                        (vx - 9, y + 3),
                        (vx - 9, y - 3),
                    ],
                    1.55,
                    col,
                );
                c.stroke(&[(vx + 2, y - 3), (vx + 8, y + 3)], 1.7, col);
                c.stroke(&[(vx + 8, y - 3), (vx + 2, y + 3)], 1.7, col);
            } else {
                c.glyph(icon, vx, y, 18, col);
            }
        });
        let len = if wide { 88 } else { 56 };
        let x = vx + 24;
        self.hits.push((R(x, y - 12, len, 24), Volume));
        let vol = (len as f64 * t.vol / 100.) as i32;
        c.pill(R(x, y - 2, len, 4), c.p.track);
        c.pill(
            R(x, y - 2, vol, 4),
            if t.mute { c.p.dim } else { c.p.accent },
        );
        c.circle(x + vol, y, 5, if t.mute { c.p.dim } else { c.p.accent });
        if w >= 1010 {
            let x = w - 418;
            let col = self.button(c, R(x - 18, y - 17, 36, 34), Open, false);
            c.icon(x, y, self.pose(Open), |_| {
                c.glyph(ant::FOLDER_OPEN, x, y, 18, col)
            });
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
                            c.round(
                                R(x - 8 + i * 6, y - 8 + j * 6, 5, 5),
                                2,
                                if (i + j) % 2 == 0 {
                                    col
                                } else {
                                    blend(col, c.p.bar, 0.66)
                                },
                            );
                        }
                    }
                }
                List => c.glyph(ant::UNORDERED_LIST, x, y, 18, col),
                Info => c.glyph(ant::INFO_CIRCLE, x, y, 18, col),
                Options(_) => c.glyph(ant::SETTING, x, y, 18, col),
                Full => c.glyph(
                    if self.full {
                        ant::FULLSCREEN_EXIT
                    } else {
                        ant::FULLSCREEN
                    },
                    x,
                    y,
                    18,
                    col,
                ),
                _ => {}
            });
        }
        let tip = match self.hit() {
            Stop => "关闭播放  F4",
            Options(_) => "选项  F5",
            Open => "打开文件  F3",
            Time => "切换时间显示  Shift+T",
            Alpha => "透明背景  Shift+G",
            Speed => "播放速度",
            List => "播放列表  F6",
            Info => "播放信息  Tab",
            Review => "审片工具  F8",
            Scopes => "色彩监看  F9",
            ScopeExpand => "展开 / 恢复监看区",
            ScopeEngine => "切换 HDRScopes / 基础分量视图",
            ScopeHold => "冻结 / 恢复示波器",
            ScopeGain => "调整轨迹亮度",
            Full => "全屏  Enter",
            Mute => "静音  M",
            Prev => "上一个",
            Next => "下一个",
            BackFrame => "上一帧  D",
            ForwardFrame => "下一帧  F",
            Repeat => "单曲循环",
            Play => "播放 / 暂停  Space",
            _ => "",
        };
        if let Some(digits) = &self.entry {
            c.round(R(mid - 206, h - 93, 412, 34), 8, c.p.active);
            c.text(
                R(mid - 201, h - 93, 402, 34),
                &format!(
                    "{}    {:_<8}    ·    Enter 跳转    Esc 取消",
                    if self.tc_mode == 2 || !t.timeline().is_some_and(|tc| tc.sourced) {
                        "片内帧"
                    } else {
                        "源时码"
                    },
                    digits
                ),
                13,
                c.p.mint,
                true,
            );
        } else if let Some(sample) = &self.sample {
            let width = (w - 36).min(800);
            c.round(R(mid - width / 2, h - 94, width, 35), 10, c.p.layer);
            c.text(
                R(mid - width / 2 + 8, h - 94, width - 16, 35),
                sample,
                13,
                c.p.ink,
                true,
            );
        } else if let Some(text) = note_tip {
            let x = (self.mouse.0 - 125).clamp(12, (w - 262).max(12));
            c.round(R(x, h - 94, 250, 30), 9, c.p.active);
            c.text(R(x + 10, h - 94, 230, 30), text, 13, c.p.ink, false);
        } else if let Some((s, at)) = &self.toast {
            let exit = if self.motion {
                theme::ease_in((at.elapsed().as_secs_f32() - 1.43) / 0.17)
            } else {
                0.
            };
            c.round(
                R(mid - 185, h - 93, 370, 34),
                8,
                blend(c.p.hot, c.p.bar, exit),
            );
            c.text(
                R(mid - 179, h - 93, 358, 34),
                s,
                13,
                blend(c.p.ink, c.p.bar, exit),
                true,
            );
        } else if self.tips
            && !tip.is_empty()
            && self.drag == Blank
            && self.hover.is_some_and(|at| at.elapsed().as_millis() > 380)
        {
            let x = (self.mouse.0 - 68).clamp(pad, (w - 136 - pad).max(pad));
            c.round(R(x, h - 93, 136, 30), 7, c.p.hot);
            c.text(R(x, h - 93, 136, 30), tip, 12, c.p.ink, true)
        }
    }
}
