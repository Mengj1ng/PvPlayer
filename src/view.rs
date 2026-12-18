use crate::argus::{
    icon_motion::{Motion, Pose},
    theme,
};
use crate::{draw::*, session::Session};
use pvplayer::engine::clock;
use std::time::Instant;
#[path = "../assets/gpui-scale.rs"]
pub(crate) mod kit;
use kit::{CAPTION, LG, MD, MONO, SM, TEXT, TITLE, XL, XS, XXL, XXS};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Action {
    #[default]
    Blank,
    PassMenu,
    Create(crate::creator::Op),
    SequenceRate,
    SetSequenceRate(usize),
    SelectPass(usize),
    ChannelView(crate::inspect::Channel),
    Interpret(crate::inspect::Interpretation),
    Pixel,
    AudioDock,
    LoudTarget,
    StudioToggle(crate::prefs::Key),
    LutOpen,
    LutSwitch,
    LutRemove,
    Review,
    Scopes,
    ExportFrame,
    FloatScope,
    ScopeHold,
    ScopeDetails,
    ScopeGain,
    ScopeEngine,
    ToggleDock,
    ChartOpen(usize),
    ScopeSelect(usize),
    CompareOpen,
    CompareItem(usize),
    FilterQueue,
    TsRetry,
    Zoom(usize),
    CopyFrame,
    QualityPanel,
    NotesPanel,
    Pen(crate::ink::Tool),
    PenColor(usize),
    History(bool),
    Tab(Panel),
    NoteRow(u64),
    DeleteNote(u64),
    Marker(u64),
    ReviewFile(bool),
    NoteRange,
    EditNote(u64),
    LoopNote(u64),
    StepNote(bool),
    WriteNotes,
    ShowInk,
    RecoverNotes(usize),
    BatchQc,
    PauseQc,
    CancelQc,
    CheckQc(usize),
    ExportQc,
    ScanQc,
    GoQc(usize),
    StepQc(bool),
    SyncPeak,
    Program(usize),
    CompareMode(crate::compare::Mode),
    CompareFlip,
    CompareStep(bool),
    CompareEnd,
    Offset,
    AddNote,
    NoteAt(u64),
    DeleteNotes,
    SaveNotes,
    SaveReport,
    ColorStrip,
    ClearCache,
    Divider,
    Open,
    Menu,
    Pin,
    Min,
    Max,
    Close,
    Quit,
    Screen,
    Play,
    Photo(bool),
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
    Frameless,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Panel {
    #[default]
    None,
    Queue,
    Media,
    Quality,
    Notes,
}
pub(crate) struct Marquee {
    index: usize,
    rect: R,
    text: String,
    width: i32,
    fg: u32,
    bg: u32,
    since: Instant,
}
impl Marquee {
    fn offset(width: i32, seconds: f32) -> i32 {
        let period = width + 32;
        let cycle = seconds % (period as f32 / 44. + 0.8);
        ((cycle - 0.8).max(0.) * 44.).round() as i32
    }
    fn draw(&self, c: &Canvas, clear: bool) {
        let R(x, y, w, h) = self.rect;
        let shift = Self::offset(self.width, self.since.elapsed().as_secs_f32());
        c.with_clip(self.rect, || {
            if clear {
                c.rect(self.rect, self.bg);
            }
            for start in [x - shift, x - shift + self.width + 32] {
                if start < x + w && start + self.width > x {
                    c.raw_text(
                        R(start, y, self.width + 4, h),
                        &self.text,
                        MONO,
                        self.fg,
                        false,
                    );
                }
            }
        });
    }
}
#[derive(Default)]
pub struct View {
    pub edit_note: Option<u64>,
    pub search_active: bool,
    pub(crate) marquee: Option<Marquee>,
    pub hide_ink: bool,
    pub topbar: bool,
    pub bottom: bool,
    pub timeline: crate::timeline::Range,
    pub suppress_thumb: bool,
    pub deck: i32,
    pub still: bool,
    pub query: String,
    pub matches: Vec<usize>,
    pub panel_width: i32,
    pub rows_visible: usize,
    pub reveal_current: bool,
    pub banner: Option<[String; 5]>,
    pub sample: Option<String>,
    pub wipe: Option<f64>,
    pub input: Option<(String, bool)>,
    pub w: i32,
    pub tc_mode: usize,
    pub launch_at: Option<Instant>,
    pub entry: Option<String>,
    pub info_scroll: usize,
    pub seek_hover: f32,
    pub motion: bool,
    pub tips: bool,
    pub recent_tip: Option<(bool, Instant)>,
    pub icon_moving: bool,
    pub hover: Option<Instant>,
    pub last_hot: Option<(Action, f32, Instant)>,
    pub feedback: Option<(Action, Instant)>,
    pub reveal: f32,
    pub epoch: u64,
    pub entered: Option<Instant>,
    pub loading_since: Option<Instant>,
    pub first_frame: bool,
    pub h: i32,
    pub scale: f32,
    pub full: bool,
    pub hidden: bool,
    pub frameless: bool,
    pub slide: f32,
    pub slide_at: Option<Instant>,
    pub pinned: bool,
    pub maximized: bool,
    pub panel: Panel,
    pub offset: usize,
    pub note_offset: usize,
    pub report: Option<crate::report::Job>,
    pub pen: crate::ink::Tool,
    pub ink: usize,
    pub mouse: (i32, i32),
    pub drag: Action,
    pub seek: f64,
    pub hits: Vec<(R, Action)>,
    pub toast: Option<(String, Instant)>,
}
fn elapsed_clock(time: f64, duration: f64) -> String {
    if duration < 3600. {
        return clock(time);
    }
    let s = time.max(0.) as u64;
    let digits = (duration as u64 / 3600).to_string().len();
    format!("{:0digits$}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

#[test]
fn elapsed_field_stays_fixed_through_hour_boundaries() {
    assert_eq!(elapsed_clock(12., 123.), "00:12");
    for duration in [3600., 7200., 40_000., 86_400.] {
        for t in [0., 3599., 3600., duration] {
            assert_eq!(elapsed_clock(t, duration).len(), clock(duration).len());
        }
    }
}

pub fn blend(a: u32, b: u32, t: f32) -> u32 {
    let channel = |shift: u32| {
        let start = ((a >> shift) & 255) as f32;
        let end = ((b >> shift) & 255) as f32;
        ((start + (end - start) * t).round() as u32) << shift
    };
    channel(16) | channel(8) | channel(0)
}
// 0 ms mark rises, 50 ms wordmark arrives, 90 ms actions settle. Controls stay live.
const LAUNCH_MS: f32 = 280.;
const QUEUE_STEP: i32 = 38;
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
        match self.panel {
            Panel::None => 0,
            Panel::Queue | Panel::Media | Panel::Quality | Panel::Notes => {
                if self.panel_width > 0 {
                    self.panel_width.min(self.w / 2)
                } else {
                    384.min(self.w / 2)
                }
            }
        }
    }
    pub fn search_box(&self) -> R {
        let R(x, top, w, _) = self.sidebar();
        R(x + MD, top + 52, (w - XL).max(1), 30)
    }
    pub fn sidebar(&self) -> R {
        let R(_, top, x, vh) = self.viewport();
        let height = if self.panel == Panel::Queue && x >= 560 {
            self.h - top
        } else {
            vh
        };
        R(x, top, self.side(), height)
    }
    pub fn scroll_title(&self) -> Option<R> {
        let title = self.marquee.as_ref()?;
        (self.motion
            && self.panel == Panel::Queue
            && self.hover.is_some()
            && self.hit() == Action::Pick(title.index)
            && title.since.elapsed().as_millis() >= 800)
            .then_some(title.rect)
    }
    pub fn paint_scroll_title(&self, c: &Canvas) {
        if let Some(title) = &self.marquee {
            title.draw(c, true);
        }
    }
    pub fn controls(&mut self, hide: bool) -> bool {
        let target = if hide { 1. } else { 0. };
        let prev = self.slide;
        if !self.motion || !self.full && !self.frameless {
            self.slide = target;
        } else if prev != target {
            let now = Instant::now();
            let dt = self
                .slide_at
                .replace(now)
                .map_or(if self.full { 0.004 } else { 0.016 }, |t| {
                    now.duration_since(t).as_secs_f32().min(0.05)
                });
            self.slide = (prev + (target - prev).signum() * dt / if hide { 0.18 } else { 0.135 })
                .clamp(0., 1.);
        }
        if self.slide == target {
            self.slide_at = None;
        }
        self.hidden = self.slide == 1.;
        prev != self.slide
    }
    pub fn bottom_height(&self) -> i32 {
        if self.still && self.input.is_none() {
            56
        } else {
            84 + self.deck
        }
    }
    fn offset(&self) -> i32 {
        let t = self.slide;
        // A control revealed from the edge should move immediately. The same
        // continuous position is used when the pointer reverses mid-flight.
        let offset = if self.full {
            t * t
        } else {
            theme::ease_move(t)
        };
        (self.bottom_height() as f32 * offset).round() as i32
    }
    pub fn viewport(&self) -> R {
        let top = if (self.full || self.frameless) && !self.topbar {
            0
        } else {
            46
        } + if self.banner.is_some() { 32 } else { 0 };
        R(
            0,
            top,
            self.w - self.side(),
            self.h - top - self.bottom_height() + self.offset(),
        )
    }
    pub fn picture(&self) -> R {
        if self.full {
            R(0, 0, self.w - self.side(), self.h)
        } else {
            self.viewport()
        }
    }
    pub fn rows(&self) -> usize {
        self.rows_visible.max(1)
    }
    fn layout_queue(&mut self, count: usize, available: i32) {
        let capacity = (available / QUEUE_STEP).max(0) as usize;
        // focus_row stores the actual index. Centre it before clamping the
        // start of the page, or a final item can scroll below the viewport.
        if std::mem::take(&mut self.reveal_current) {
            self.offset = self.offset.saturating_sub(capacity / 2);
        }
        self.offset = self.offset.min(count.saturating_sub(capacity.max(1)));
        self.rows_visible = capacity.min(count);
    }
    pub fn focus_row(&mut self, s: &Session) {
        self.reveal_current = if self.query.is_empty() {
            self.offset = s.queue.cursor();
            true
        } else if let Some(index) = self.matches.iter().position(|&i| i == s.queue.cursor()) {
            self.offset = index;
            true
        } else {
            false
        };
    }
    pub fn hit(&self) -> Action {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| r.hit(self.mouse))
            .map_or(Blank, |p| p.1)
    }
    pub fn fraction(&self, a: Action) -> f64 {
        let u = self.pointer_fraction(a);
        if a == Seek {
            self.timeline.absolute(u)
        } else {
            u
        }
    }
    pub fn pointer_fraction(&self, a: Action) -> f64 {
        self.hits
            .iter()
            .find(|(_, op)| *op == a)
            .map(|(r, _)| {
                // The volume hit area includes both end pixels of the track.
                let width = (r.2 - i32::from(a == Volume)).max(1);
                ((self.mouse.0 - r.0) as f64 / width as f64).clamp(0., 1.)
            })
            .unwrap_or_default()
    }
    // Preserve the current intensity when reversing across adjacent buttons.
    pub(crate) fn hover_changed(&mut self, old: Action) {
        self.marquee = None;
        let current = self.hit();
        let back = self.afterglow(current);
        self.last_hot = self.motion.then(|| (old, self.reveal, Instant::now()));
        self.hover = Some(Instant::now());
        self.reveal = if self.motion { back } else { 1. };
    }
    fn afterglow(&self, a: Action) -> f32 {
        self.last_hot
            .filter(|(prev, _, _)| *prev == a && self.motion)
            .map_or(0., |(_, level, at)| {
                level * (1. - theme::ease_out(at.elapsed().as_secs_f32() / 0.12))
            })
    }
    fn pressure(&self, a: Action) -> f32 {
        self.feedback
            .filter(|(pressed, _)| *pressed == a && self.motion)
            .map_or(0., |(_, at)| {
                (1. - at.elapsed().as_secs_f32() / 0.15).max(0.).powi(2)
            })
    }
    pub(crate) fn button(&mut self, c: &Canvas, r: R, a: Action, active: bool) -> u32 {
        self.hits.push((r, a));
        let hover = r.hit(self.mouse);
        let heat = if hover {
            self.reveal
        } else {
            self.afterglow(a)
        };
        let press = self.pressure(a);
        if heat > 0. || active || press > 0. {
            let base = if a == Close {
                blend(c.p.bar, c.p.danger, heat)
            } else if active {
                blend(c.p.active, c.p.accent, heat * 0.10)
            } else {
                blend(c.p.bar, c.p.hot, heat)
            };
            c.round(r, SM, blend(base, c.p.ink, press * 0.17));
        }
        if a == Close && heat > 0.55 {
            c.p.on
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
        if self.hit() != a {
            return None;
        }
        let motion = match a {
            Options(_) => Motion::of("SettingsIcon"),
            Pin => Motion::of("PinIcon"),
            Menu => Motion::of("ChevronDown"),
            Open | Folder => Motion::Pop,
            _ => return None,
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
        let hot = self.hit() == Seek || self.drag == Seek;
        let progress = self
            .hover
            .map_or(1., |at| (at.elapsed().as_secs_f32() * 1000. / MED).min(1.));
        let (seek, reveal) = if self.motion {
            (
                if hot { theme::ease_out(progress) } else { 0. },
                self.reveal.max(theme::ease_out(progress)),
            )
        } else {
            (if hot { 1. } else { 0. }, 1.)
        };
        let feedback = self.feedback.is_some();
        let fading = self.last_hot.is_some();
        let was_moving = self.icon_moving;
        self.icon_moving = self.motion && self.hover.is_some() && self.pose(self.hit()).is_some();
        if self
            .feedback
            .is_some_and(|(_, at)| !self.motion || at.elapsed().as_millis() >= 150)
        {
            self.feedback = None;
        }
        if self
            .last_hot
            .is_some_and(|(_, _, at)| !self.motion || at.elapsed().as_millis() >= 120)
        {
            self.last_hot = None;
        }
        let launching = self.launch_at.is_some() || feedback;
        if self.launch_stage(0.) >= 0.99999 {
            self.launch_at = None;
        }
        let dirty = launching
            || self.load_progress() < 1.
            || self.entry_progress() < 1.
            || (self.motion
                && self
                    .toast
                    .as_ref()
                    .is_some_and(|(_, at)| at.elapsed().as_millis() > 1400))
            || self.seek_hover != seek
            || fading
            || self.reveal != reveal
            || was_moving
            || self.icon_moving;
        let finish = self.entry_progress() >= 1. && self.entered.take().is_some();
        self.seek_hover = seek;
        self.reveal = reveal;
        dirty || finish
    }
    pub fn paint(
        &mut self,
        c: &Canvas,
        s: &Session,
        tools: &crate::displays::Displays,
        qc: &mut crate::review_tools::Quality,
    ) {
        self.hits.clear();
        let previous_title = self.marquee.take();
        let w = self.w;
        let area = self.viewport();
        let R(_, top, vw, vh) = area;
        let (cx, cy) = area.mid();
        self.hits.push((area, Screen));
        if let Some(line) = &self.banner {
            c.rect(R(0, top - 32, w, 32), c.p.layer);
            if line[2].is_empty() {
                let layers = s.seq.as_ref().and_then(|q| q.layers.as_ref());
                let width = if layers.is_some() {
                    (w / 3).min(260)
                } else {
                    0
                };
                let rate_width = if s.seq.is_some() && !self.still {
                    120
                } else {
                    0
                };
                if rate_width > 0 {
                    let r = R(w - width - SM - rate_width, top - 28, rate_width - SM, XL);
                    self.hits.push((r, SequenceRate));
                    c.round(
                        r,
                        SM,
                        if r.hit(self.mouse) {
                            c.p.hot
                        } else {
                            c.p.active
                        },
                    );
                    c.raw_text(
                        R(r.0 + MD, r.1, r.2 - XXL, XL),
                        &format!(
                            "{} fps",
                            crate::sequence::RATE_LABELS[s.audio_cfg[crate::prefs::img_rate]]
                        ),
                        MONO,
                        c.p.accent,
                        false,
                    );
                    c.glyph(icons::DOWN, r.0 + r.2 - LG, top - LG, MD, c.p.accent);
                }
                c.text(
                    R(18, top - 32, (w - 36 - width - rate_width).max(0), 32),
                    &line[0],
                    13,
                    c.p.ink,
                    false,
                );
                if let Some(layers) = layers {
                    let r = R(w - width - SM, top - 28, width, XL);
                    self.hits.push((r, PassMenu));
                    c.round(
                        r,
                        SM,
                        if r.hit(self.mouse) {
                            c.p.hot
                        } else {
                            c.p.active
                        },
                    );
                    c.raw_text(
                        R(r.0 + MD, r.1, r.2 - XXL, XL),
                        &layers.list[layers.selected].name,
                        MONO,
                        c.p.accent,
                        false,
                    );
                    c.glyph(icons::DOWN, w - XL, top - LG, MD, c.p.accent);
                }
            } else {
                let close = R(w - 38, top - 30, 32, 28);
                self.hits.push((close, CompareEnd));
                if close.hit(self.mouse) {
                    c.round(close, 7, c.p.hot);
                }
                c.glyph(icons::CLOSE, w - 22, top - 16, 13, c.p.ink);
                let w = w - 40;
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
            if s.loading
                && let Some(frame) = s.queue.current().and_then(|p| s.warm_frames.get(p))
            {
                let fit = (vw as f32 / frame.width as f32).min(vh as f32 / frame.height as f32);
                let (fw, fh) = (
                    (frame.width as f32 * fit) as i32,
                    (frame.height as f32 * fit) as i32,
                );
                c.bitmap(
                    R(cx - fw / 2, cy - fh / 2, fw, fh),
                    frame.width,
                    frame.height,
                    &frame.pixels,
                );
            } else if s.loading {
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
                let word = 1. - self.launch_stage(50.);
                let actions = 1. - self.launch_stage(90.);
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
                    // The action row is interactive from the first frame. Keep its targets still.
                    let by = cy + if compact { 22 } else { 46 };
                    let open = crate::locale::tr("打开文件");
                    let label = c.text_width(&open, -15, false).max(74);
                    let width = label + 92;
                    let bx = cx - (width + 56) / 2;
                    let btn = R(bx, by, width, 46);
                    let dir = R(bx + width + 10, by, 46, 46);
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
                        c.glyph(icons::PLAY_CIRCLE, bx + 25, by + 23, 19, fg)
                    });
                    c.raw_text(R(bx + 37, by, label, 46), &open, -15, fg, true);
                    c.round(R(bx + width - 48, by + 11, 33, 24), 8, blend(bg, fg, 0.12));
                    c.text(R(bx + width - 48, by + 11, 33, 24), "F3", -12, fg, true);
                    c.round(
                        dir,
                        15,
                        if dir.hit(self.mouse) {
                            c.p.active
                        } else {
                            blend(c.p.bar, c.p.floor, actions)
                        },
                    );
                    c.icon(dir.mid().0, by + 23, self.pose(Folder), |_| {
                        c.glyph(
                            icons::FOLDER,
                            dir.mid().0,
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
                    c.raw_text(R(20, word_y, vw - 40, 42), &s.title, -22, c.p.ink, true);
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
        if self.topbar || (!self.full && !self.frameless) {
            c.rect(R(0, 0, w, 46), c.p.bar);
            let color = self.button(c, R(7, 6, 144, 34), Menu, false);
            c.logo(28, 23, 26);
            c.text(R(48, 0, 78, 46), "PvPlayer", -TITLE, c.p.ink, false);
            c.icon(136, 23, self.pose(Menu), |_| {
                c.glyph(icons::DOWN, 136, 23, 11, color)
            });
            let pin_left = w - XL - 3 * (XXL + XS) - LG;
            let mut end = pin_left - XL;
            // A compact tool cluster. Keep the file name readable at small widths.
            if w >= 640 {
                c.rect(R(pin_left - XL / 2, 23 - SM, 1, LG), c.p.track);
                // Geometry follows window width, never asynchronous title changes.
                let labels = w >= 1200;
                for (act, title, glyph, active) in [
                    (
                        Color,
                        "色彩",
                        icons::BG_COLORS,
                        matches!(s.st.gamma.as_str(), "pq" | "hlg") && s.ready,
                    ),
                    (Scopes, "监看", icons::LINE_CHART, tools.scopes.open),
                    (AudioDock, "响度", icons::SOUND, tools.audio.open),
                    (
                        StudioToggle(crate::prefs::waveform),
                        "波形",
                        icons::WAVE,
                        s.audio_cfg.flag(crate::prefs::waveform),
                    ),
                    (Review, "审片", icons::EYE, false),
                ] {
                    if self.still && matches!(act, StudioToggle(_) | AudioDock) && !active {
                        continue;
                    }
                    // Reserve two more grid units for longer translated labels.
                    let ww = if !labels {
                        XXL
                    } else if crate::locale::language() == 0 {
                        3 * XL
                    } else {
                        3 * XL + LG
                    };
                    let r = R(end - ww, 23 - LG, ww, XXL);
                    let col = self.button(c, r, act, active);
                    let x = r.0 + LG;
                    c.icon(x, 23, self.pose(act), |_| c.glyph(glyph, x, 23, LG, col));
                    if labels {
                        c.text(
                            R(r.0 + XL, 23 - XL / 2, ww - XL, XL),
                            title,
                            CAPTION,
                            col,
                            true,
                        );
                    }
                    end -= ww + XS;
                }
            }
            let left = (1. - theme::ease_enter(self.entry_progress())).max(0.);
            let start = 157 + (left * 13.) as i32;
            // Keep the version and file extension visible in both places.
            c.name(
                R(start, 0, (end - start - SM).max(0), 46),
                &s.title,
                MONO,
                blend(c.p.icon, c.p.bar, left * 0.7),
            );
            for (i, a) in [Close, if self.full { Full } else { Max }, Min, Pin]
                .into_iter()
                .enumerate()
            {
                let x = w - XL - (XXL + XS) * i as i32;
                let color =
                    self.button(c, R(x - LG, 23 - LG, XXL, XXL), a, a == Pin && self.pinned);
                let color = if color == c.p.icon {
                    blend(color, c.p.dim, 0.45)
                } else {
                    color
                };
                let glyph = match a {
                    Full => icons::FULLSCREEN,
                    Min => icons::MINUS,
                    Max if self.maximized => icons::COPY,
                    Max => icons::BORDER,
                    Close => icons::CLOSE,
                    Pin if self.pinned => icons::PUSHPIN_FILLED,
                    Pin => icons::PUSHPIN,
                    _ => unreachable!(),
                };
                c.icon(x, 23, self.pose(a), |_| {
                    c.glyph(glyph, x, 23, if a == Pin { LG } else { TEXT }, color)
                });
            }
        }
        if self.side() > 0 {
            let R(_, _, sw, vh) = self.sidebar();
            c.rect(R(vw, top, sw, vh), c.p.floor);
            c.rect(R(vw, top, 1, vh), c.p.track);
            let tw = (sw - 62) / 4;
            let selected = match self.panel {
                Panel::Notes => 3,
                Panel::Quality => 2,
                Panel::Media => 1,
                _ => 0,
            };
            for (i, act) in [Panel::Queue, Panel::Media, Panel::Quality, Panel::Notes]
                .into_iter()
                .enumerate()
            {
                let r = R(vw + 10 + tw * i as i32, top + 8, tw, XXL);
                self.hits.push((r, Tab(act)));
                let sel = i as i32 == selected;
                if r.hit(self.mouse) {
                    c.round(r, XS, c.p.hot);
                }
                c.text(
                    r,
                    &match (i, tw < 90) {
                        (0, false) => format!("播放列表  {}", s.queue.len()),
                        (0, true) => "列表".into(),
                        (1, false) => "媒体信息".into(),
                        (1, true) => "信息".into(),
                        (3, _) => "批注".into(),
                        (_, false) => "素材质检".into(),
                        _ => "质检".into(),
                    },
                    -13,
                    if sel {
                        c.p.accent
                    } else if r.hit(self.mouse) {
                        c.p.ink
                    } else {
                        c.p.dim
                    },
                    true,
                );
            }

            c.round(
                R(vw + 10 + tw / 2 - 12 + tw * selected, top + 44, 24, 3),
                2,
                c.p.mint,
            );
            let color = self.button(c, R(w - 42, top + 9, 32, 32), Hide, false);
            c.glyph(icons::CLOSE, w - 26, top + 25, 13, color);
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
                let items = s.queue.items();
                let index_w = (c.text_width(&items.len().to_string(), CAPTION, true) + SM).max(40);
                let text_w = sw - index_w - XXL;
                let search = self.search_box();
                if !items.is_empty() {
                    self.hits.push((search, FilterQueue));
                }
                if self.search_active || (!items.is_empty() && search.hit(self.mouse)) {
                    c.outline(
                        search,
                        if self.search_active {
                            c.p.accent
                        } else {
                            c.p.track
                        },
                    );
                }
                c.round(search, 7, c.p.layer);
                let full = self.query.is_empty();
                let badge = if full {
                    "Ctrl+F".to_owned()
                } else {
                    format!("{} / {}", self.matches.len(), items.len())
                };
                let badge_w = c.text_width(&badge, 12, true) + XS;
                let field = R(vw + 22, top + 52, (sw - 44 - badge_w - SM).max(1), 30);
                if full && !self.search_active {
                    let helper = crate::locale::tr("搜索名称、分辨率、帧率、编码");
                    let placeholder = if c.text_width(&helper, 12, false) <= field.2 {
                        helper
                    } else {
                        crate::locale::tr("搜索播放列表")
                    };
                    c.raw_text(
                        field,
                        &placeholder,
                        12,
                        if items.is_empty() { c.p.faint } else { c.p.dim },
                        false,
                    );
                } else {
                    if !self.search_active {
                        c.raw_text(field, &self.query, 12, c.p.ink, false);
                    }
                    if !full && self.matches.is_empty() && !items.is_empty() {
                        c.text(
                            R(vw + SM, top + 96, sw - 2 * SM, 34),
                            "没有匹配的文件",
                            13,
                            c.p.dim,
                            true,
                        );
                    }
                }
                if !self.search_active && !items.is_empty() {
                    c.mono(
                        R(w - 22 - badge_w, top + 52, badge_w, 30),
                        &badge,
                        12,
                        c.p.dim,
                        true,
                    );
                }
                let count = self.queue_count(items.len());
                let available = (vh - 87 - XS).max(0);
                self.layout_queue(count, available);
                let mut y = top + 87;
                let visible = self.rows_visible;
                for row in self.offset..self.offset + visible {
                    let i = if full { row } else { self.matches[row] };
                    let Some(p) = items.get(i) else { continue };
                    let height = QUEUE_STEP;
                    let active = i == s.queue.cursor();
                    let col = self.button(c, R(vw + SM, y, sw - LG, height - XXS), Pick(i), active);
                    c.mono(
                        R(vw + SM, y, index_w, height - XXS),
                        &format!("{:02}", i + 1),
                        CAPTION,
                        if active { c.p.accent } else { c.p.dim },
                        true,
                    );
                    let name = p.file_name().unwrap_or_default().to_string_lossy();
                    let rect = R(vw + MD + index_w, y + XS, text_w, height - 2 * XS - XXS);
                    if self.motion
                        && self.hover.is_some()
                        && R(vw + SM, y, sw - LG, height - XXS).hit(self.mouse)
                        && let width = c.text_width(&name, MONO, false)
                        && width > text_w
                    {
                        let since = previous_title
                            .as_ref()
                            .filter(|a| a.index == i && a.rect == rect && a.text == name)
                            .map_or_else(Instant::now, |a| a.since);
                        let title = Marquee {
                            index: i,
                            rect,
                            text: name.into_owned(),
                            width,
                            fg: col,
                            since,
                            bg: if active {
                                blend(c.p.active, c.p.accent, 0.10)
                            } else {
                                c.p.hot
                            },
                        };
                        title.draw(c, false);
                        self.marquee = Some(title);
                    } else {
                        c.name(rect, &name, MONO, col);
                    }
                    y += height;
                }
                if visible > 0 && visible < count {
                    let grip = (available * visible as i32 / count as i32).max(XL);
                    let offset = ((available - grip) as i64 * self.offset as i64
                        / (count - visible) as i64) as i32;
                    c.pill(R(w - 6, top + 87 + offset, 3, grip), c.p.faint);
                }
            } else if self.panel == Panel::Notes {
                self.review_panel(c, s, R(vw, top + 54, sw, vh - 54));
            } else if self.panel == Panel::Quality {
                qc.paint(self, c, R(vw, top + 54, sw, vh - 54));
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
                            if s.quick.throttled {
                                "低负载 · 优先播放"
                            } else if !s.adaptive {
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
                        (
                            "源信号",
                            s.seq
                                .as_ref()
                                .and_then(|q| q.exr_input())
                                .unwrap_or_else(|| format!("{}   {}", t.prim, t.gamma)),
                        ),
                        (
                            "矩阵",
                            if s.seq.as_ref().is_some_and(|seq| seq.gray_float()) {
                                "Y → RGB   full".into()
                            } else {
                                format!("{}   {}", t.matrix, t.range)
                            },
                        ),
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
                    let label_width = ((sw - 36) / 3).clamp(76, 114);
                    let step = ((vh - 170) / rows).clamp(22, 32);
                    let page = ((vh - 168) / step).clamp(1, rows) as usize;
                    self.info_scroll = self.info_scroll.min(lines.len() - page);
                    for (i, (label, value)) in
                        lines.iter().skip(self.info_scroll).take(page).enumerate()
                    {
                        let y = top + 114 + i as i32 * step;
                        c.text(
                            R(vw + 18, y, label_width - XS, step),
                            label,
                            13,
                            c.p.dim,
                            false,
                        );
                        c.text(
                            R(vw + 18 + label_width, y, sw - 30 - label_width, step),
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
                        let track = (vh - 170).max(1);
                        let grip = (page as i32 * track / rows).max(XL).min(track);
                        let offset =
                            self.info_scroll as i32 * (track - grip) / (rows - page as i32);
                        c.pill(R(w - 6, top + 114 + offset, 3, grip), c.p.faint);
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
        self.paint_transport(c, s);
    }

    // Partial paints keep the hit targets of the unchanged title and video.
    // Seek is the first target added by the plain (no deck) transport.
    pub fn transport_update(&self) -> Option<(i32, usize)> {
        if self.drag != Seek
            || self.still
            || self.panel != Panel::None
            || self.deck != 0
            || self.full
            || self.frameless
            || self.hidden
            || self.slide != 0.
            || self.input.is_some()
            || self.banner.is_some()
            || self.h < 160
        {
            return None;
        }
        let offset = self.hits.iter().position(|(_, a)| *a == Seek)?;
        Some((((self.h - 84) as f32 * self.scale).floor() as i32, offset))
    }

    fn paint_photo(&mut self, c: &Canvas, s: &Session, w: i32, h: i32) {
        let height = self.bottom_height();
        let y = h - height / 2;
        c.rect(R(0, h - height, w, height), c.p.bar);
        let full = if self.full {
            icons::FULLSCREEN_EXIT
        } else {
            icons::FULLSCREEN
        };
        for (x, action, glyph) in [
            (XXL, Photo(false), icons::STEP_BACKWARD),
            (XXL * 2 + SM, Photo(true), icons::STEP_FORWARD),
            (XXL * 3 + 2 * SM, Stop, icons::STOP),
            (w - XXL * 3 - 2 * SM, Zoom(0), icons::EXPAND),
            (w - XXL * 2 - SM, Full, full),
            (w - XXL, List, icons::UNORDERED_LIST),
        ] {
            let r = R(x - LG, y - LG, XXL, XXL);
            let col = self.button(c, r, action, action == List && self.panel == Panel::Queue);
            c.icon(x, y, self.pose(action), |_| {
                c.glyph(glyph, x, y, if action == Stop { MD } else { LG }, col)
            });
        }
        let pad = 4 * XXL + SM;
        let field = R(pad, y - LG, (w - 2 * pad).max(0), XXL);
        let t = &s.st;
        if let Some(text) = &self.sample {
            crate::inspect::readout(
                c,
                s,
                self.mouse,
                self.viewport(),
                R(field.0, h - height, field.2, height),
                text,
            );
        } else if let Some(text) = self.toast.as_ref().map(|(msg, _)| msg.as_str()) {
            c.text(field, text, 13, c.p.ink, true);
        } else if s.ready {
            let index = s
                .photo_position()
                .map_or_else(String::new, |(i, n)| format!("{i} / {n}    ·    "));
            c.raw_text(
                field,
                &format!("{index}{} × {}", t.w, t.h),
                CAPTION,
                c.p.dim,
                true,
            );
        }
    }
    pub fn paint_transport(&mut self, c: &Canvas, s: &Session) {
        if self.hidden {
            return;
        }
        let (w, h, vw) = (self.w, self.h, self.viewport().2);
        let w = if self.panel == Panel::Queue && vw >= 560 {
            vw
        } else {
            w
        };
        let h = h + self.offset();
        if self.still && self.input.is_none() {
            self.paint_photo(c, s, w, h);
            return;
        }
        if self.deck > 0 {
            s.studio.paint(self, c, s, h - 84);
        }
        c.rect(R(0, h - 84, w, 84), c.p.bar);
        if let Some((label, in_picture)) = &self.input {
            self.hits.retain(|(r, _)| r.1 < h - 84);
            if *in_picture {
                c.text(R(32, h - 63, w - 64, 30), label, 13, c.p.dim, false);
                return;
            }
            c.text(R(32, h - 88, w - 64, 30), label, 13, c.p.dim, false);
            c.round(R(18, h - 55, w - 36, 42), 13, c.p.layer);
            return;
        }
        let y = h - 63;
        let mid = w / 2;
        let t = &s.st;
        let time = if self.drag == Seek {
            self.seek
        } else {
            t.time()
        };
        let pct = if t.dur > 0. {
            self.timeline.relative(time / t.dur).clamp(0., 1.)
        } else {
            0.
        };
        let show_tc = (self.tc_mode != 0 || self.drag == Seek) && t.timeline().is_some();
        let pad = LG;
        let len = w - 2 * pad;
        let dx = (pct * len as f64) as i32;
        let seek_area = R(pad, y - LG, len, XXL);
        let seekable = (s.ready && t.dur > 0.) || self.drag == Seek;
        if seekable {
            self.hits.push((seek_area, Seek));
        }
        if s.strip_enabled {
            let width = s.strip.colors.len() as i32;
            c.pill(R(pad, y - 17, len, 9), c.p.track);
            if width > 0 {
                let lo = (self.timeline.absolute(0.) * width as f64).floor() as usize;
                let hi = ((self.timeline.absolute(1.) * width as f64).ceil() as usize)
                    .min(width as usize);
                c.clipped_bitmap(
                    R(pad, y - 17, len, 9),
                    (hi - lo) as i32,
                    &s.strip.raster[lo * 4..hi * 4],
                );
                if s.strip.busy() {
                    c.rect(
                        R(
                            pad,
                            y - 19,
                            (len as f64
                                * self
                                    .timeline
                                    .relative(s.strip.done as f64 / width as f64)
                                    .clamp(0., 1.)) as i32,
                            1,
                        ),
                        c.p.mint,
                    );
                }
            }
        }
        if t.dur > 0.
            && let Some(tc) = t.timeline()
        {
            for note in &s.notes.items {
                if tc.seconds(note.frame) > t.dur {
                    continue;
                }
                let start = self.timeline.relative(tc.seconds(note.frame) / t.dur);
                let end = self.timeline.relative(tc.seconds(note.end) / t.dur);
                if end < 0. || start > 1. {
                    continue;
                }
                let x = pad + (start.max(0.) * len as f64).round() as i32;
                let color = c.p.mint;
                if note.end > note.frame {
                    let end = pad + (end.min(1.) * len as f64).round() as i32;
                    c.rect(R(x, y + 10, (end - x).max(1), 2), color);
                }
                if start < 0. {
                    continue;
                }
                c.round(R(x - 3, y + 7, 6, 10), 3, color);
                let r = R(x - 6, y + 5, 12, 15);
                self.hits.push((r, Marker(note.frame)));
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
        if self.timeline.zoomed() {
            let lo = pad + (self.timeline.absolute(0.) * len as f64) as i32;
            let hi = pad + (self.timeline.absolute(1.) * len as f64) as i32;
            c.rect(R(lo, y - 21, (hi - lo).max(2), 2), c.p.accent);
        }
        if seekable && seek_area.hit(self.mouse) {
            c.rect(R(self.mouse.0 - 1, y - 6, 2, 12), c.p.ink);
        }
        for p in [t.a, t.b].into_iter().flatten() {
            if t.dur > 0. && (0.0..=1.).contains(&self.timeline.relative(p / t.dur)) {
                c.rect(
                    R(
                        pad + (self.timeline.relative(p / t.dur) * len as f64) as i32,
                        y - 5,
                        2,
                        10,
                    ),
                    c.p.mint,
                )
            }
        }
        if seekable {
            c.circle(
                pad + dx,
                y,
                5 + (self.seek_hover * 3.).round() as i32,
                c.p.accent,
            );
        }
        let y = h - 30;
        let wide = w >= 780;
        let r = R(LG, y - LG, XXL, XXL);
        self.hits.push((r, Play));
        let bg = if r.hit(self.mouse) {
            blend(c.p.accent, c.p.ink, 0.12 * self.reveal)
        } else {
            c.p.accent
        };
        let bg = blend(bg, c.p.on, self.pressure(Play) * 0.19);
        c.circle(XXL, y, LG, bg);
        {
            let col = c.p.on;
            if s.ready && !t.pause && !t.eof {
                c.glyph(icons::PAUSE, XXL, y, LG, col);
            } else {
                c.glyph(icons::CARET_RIGHT_FILLED, XXL, y, LG, col);
            }
        }
        for (i, a) in [Stop, Prev, Next, BackFrame, ForwardFrame, Repeat]
            .into_iter()
            .enumerate()
        {
            if !wide && i >= 3 {
                break;
            }
            let x = 68 + i as i32 * XXL + if i >= 3 { SM } else { 0 };
            let enabled = match a {
                Stop => s.ready || s.loading || !s.error.is_empty(),
                Prev => s.queue.previous_path().is_some(),
                Next => s.queue.next_path().is_some(),
                BackFrame | ForwardFrame => s.ready && t.w > 0,
                _ => true,
            };
            let col = if enabled {
                self.button(c, R(x - LG, y - LG, XXL, XXL), a, a == Repeat && s.repeat)
            } else {
                c.p.faint
            };
            c.icon(x, y, self.pose(a), |_| {
                match a {
                    // A solid transport stop square is distinct from the prohibition sign.
                    Stop => c.glyph(icons::STOP, x, y, MD, col),
                    Prev => c.glyph(icons::FAST_BACKWARD, x, y, 14, col),
                    Next => c.glyph(icons::FAST_FORWARD, x, y, 14, col),
                    BackFrame => c.glyph(icons::STEP_BACKWARD, x, y, 16, col),
                    ForwardFrame => c.glyph(icons::STEP_FORWARD, x, y, 16, col),
                    Repeat => c.glyph(icons::RETWEET, x, y, 16, col),
                    _ => unreachable!(),
                }
            });
        }
        let tx = if wide { 268 } else { 160 };
        let vx = w - if wide { 254 } else { 220 };
        let space = (vx - tx - XL).max(0);
        let tag = if show_tc {
            if self.tc_mode == 1 && t.timeline().is_some_and(|tc| tc.sourced) {
                "源时码"
            } else {
                "片内帧"
            }
        } else {
            "进度"
        };
        let label = if show_tc {
            t.label(
                if self.drag == Seek && self.tc_mode == 0 {
                    2
                } else {
                    self.tc_mode
                },
                time,
            )
        } else {
            elapsed_clock(t.clamp(time), t.dur)
        };
        // Measure the actual font at this DPI. All numeric runs share a
        // typeface, size and baseline. Reserve digits so the hit box is stable.
        let tag = crate::locale::tr(tag);
        let tag_w = c.text_width(&tag, MONO, false) + XXS;
        let main_w = c.text_width(&label, MONO, true) + XXS;
        let mut fields = vec![(label, main_w, if show_tc { c.p.accent } else { c.p.ink })];
        if show_tc && let Some(tc) = t.timeline() {
            let max = tc.frame(t.dur).max(tc.frame(t.clamp(time)));
            let width = c.text_width(&format!("#{max}"), MONO, true) + XXS;
            fields.push((format!("#{}", tc.frame(t.clamp(time))), width, c.p.dim));
        }
        let elapsed = if show_tc {
            format!("{} / {}", elapsed_clock(time, t.dur), clock(t.dur))
        } else {
            format!("/ {}", clock(t.dur))
        };
        fields.push((
            elapsed.clone(),
            c.text_width(&elapsed, MONO, true) + XXS,
            c.p.dim,
        ));
        let mut width = SM * 2 + main_w;
        let with_tag = width + tag_w + SM <= space;
        if with_tag {
            width += tag_w + SM
        }
        let mut count = 1;
        for (_, size, _) in &fields[1..] {
            if width + SM + size > space {
                break;
            }
            width += SM + size;
            count += 1;
        }
        let counter = R(tx, y - 14, width.min(space), 28);
        self.hits.push((counter, Time));
        if counter.hit(self.mouse) {
            c.round(counter, SM, c.p.hot)
        }
        let mut x = tx + SM;
        if with_tag {
            c.raw_text(R(x, counter.1, tag_w, counter.3), &tag, MONO, c.p.dim, true);
            x += tag_w + SM;
        }
        for (text, width, tint) in fields.iter().take(count) {
            c.mono(
                R(x, counter.1, (*width).min((vx - LG - x).max(0)), counter.3),
                text,
                MONO,
                *tint,
                true,
            );
            x += width + SM;
        }
        let col = self.button(c, R(vx - 16, y - 17, 32, 34), Mute, t.mute);
        c.icon(vx, y, self.pose(Mute), |_| {
            let icon = if t.mute || t.vol == 0. {
                icons::MUTED
            } else {
                icons::SOUND
            };
            c.glyph(icon, vx, y, 17, col);
        });
        let len = if wide { 86 } else { 52 };
        let x = vx + 20;
        self.hits.push((R(x, y - LG, len + 1, XXL), Volume));
        let vol = (len as f64 * t.vol.clamp(0., 100.) / 100.).round() as i32;
        c.pill(R(x, y - XXS, len, XS), c.p.track);
        c.pill(
            R(x, y - 2, vol, 4),
            if t.mute { c.p.dim } else { c.p.accent },
        );
        c.circle(x + vol, y, 5, if t.mute { c.p.dim } else { c.p.accent });
        for (i, a) in [List, Full, Speed].into_iter().enumerate() {
            let x = w - XXL - XXL * i as i32 - if a == Speed { SM + XS } else { 0 };
            let width = if a == Speed { 2 * XL } else { XXL };
            let r = R(x - width / 2, y - LG, width, XXL);
            let col = self.button(c, r, a, a == List && self.panel == Panel::Queue);
            c.icon(x, y, self.pose(a), |_| match a {
                Speed => c.text(r, &format!("{}×", t.rate), -12, col, true),
                List => c.glyph(icons::UNORDERED_LIST, x, y, 17, col),
                Full => c.glyph(
                    if self.full {
                        icons::FULLSCREEN_EXIT
                    } else {
                        icons::FULLSCREEN
                    },
                    x,
                    y,
                    16,
                    col,
                ),
                _ => {}
            });
        }
        if let Some(digits) = &self.entry {
            c.round(R(mid - 206, h - 82, 412, 34), 8, c.p.active);
            c.text(
                R(mid - 201, h - 82, 402, 34),
                &format!(
                    "{}    {:_<width$}    ·    Enter 跳转    Esc 取消",
                    if self.tc_mode == 2 || !t.timeline().is_some_and(|tc| tc.sourced) {
                        "片内帧"
                    } else {
                        "源时码"
                    },
                    digits,
                    width = if t.fps >= 100. { 9 } else { 8 }
                ),
                13,
                c.p.mint,
                true,
            );
        } else if let Some(sample) = &self.sample {
            let width = (w - 36).min(680);
            c.round(R(mid - width / 2, h - 91, width, 46), 7, c.p.layer);
            crate::inspect::readout(
                c,
                s,
                self.mouse,
                self.viewport(),
                R(mid - width / 2 + 8, h - 91, width - 16, 46),
                sample,
            );
        } else if let Some((s, at)) = &self.toast
            && self.drag != Seek
            && !matches!(self.hit(), Seek | Marker(_))
        {
            let exit = if self.motion {
                theme::feedback_exit((at.elapsed().as_secs_f32() - 1.43) / 0.17)
            } else {
                0.
            };
            c.round(
                R(mid - 185, h - 82, 370, 34),
                8,
                blend(c.p.hot, c.p.bar, exit),
            );
            c.text(
                R(mid - 179, h - 82, 358, 34),
                s,
                13,
                blend(c.p.ink, c.p.bar, exit),
                true,
            );
        }
    }
    pub fn bubble_bounds(&self, r: R, width: i32, marker: bool) -> R {
        let x = (r.mid().0 - width / 2).clamp(SM, (self.w - width - SM).max(SM));
        let y = if marker {
            // Float above the entire transport, including its waveform.
            let view = self.viewport();
            (view.1 + view.3).min(self.h - self.bottom_height()) - SM - XXL
        } else if r.1 < self.h / 2 {
            r.1 + r.3 + SM
        } else {
            r.1 - SM - XXL
        };
        R(x, y.clamp(SM, (self.h - SM - XXL).max(SM)), width, XXL)
    }
    pub fn queue_count(&self, total: usize) -> usize {
        if self.query.is_empty() {
            total
        } else {
            self.matches.len()
        }
    }
    pub fn hint(&self) -> Option<(R, &'static str)> {
        use Action::*;
        if !self.tips || self.hidden && !self.topbar || self.entry.is_some() || self.drag != Blank {
            return None;
        }
        let tip = match self.hit() {
            History(false) => "撤销上一次批注操作  Ctrl+Z",
            History(true) => "恢复刚撤销的操作  Ctrl+Shift+Z",
            WriteNotes => "保存当前批注  Ctrl+S",
            DeleteNotes => "清空当前素材的所有批注",
            DeleteNote(_) => "删除这条批注",
            EditNote(_) => "编辑批注",
            CompareEnd => "关闭对比",
            Pin => "窗口置顶  Ctrl+T",
            Min => "最小化",
            Max => "最大化 / 还原",
            Close => "关闭窗口",
            Menu => "主菜单",
            Folder => "打开文件夹  F2",
            Color => "色彩管理",
            Volume => "音量",
            Stop => "关闭播放  F4",
            Options(_) => "选项  F5",
            Open => "打开文件  F3",
            Time => "Ctrl+单击复制时码 · 加 Shift 复制帧号",
            Alpha => "透明背景  Shift+G",
            Speed => "播放速度",
            List => "播放列表  F6",
            Info => "播放信息  Tab",
            Review => "审片工具  F8",
            AudioDock => "响度与频谱  Shift+M",
            LoudTarget => "切换响度参考值",
            StudioToggle(crate::prefs::waveform) => "音频波形  Shift+W",
            Scopes => "色彩监看  F9",
            ToggleDock => "停靠",
            ScopeEngine => "切换 HDRScopes / 基础分量视图",
            ScopeHold => "冻结 / 恢复示波器",
            ScopeGain => "调整轨迹亮度",
            Full => "全屏  Enter",
            Mute => "静音  M",
            Prev => "上一个",
            Next => "下一个",
            Photo(false) => "上一张  ↑",
            Photo(true) => "下一张  ↓",
            Zoom(0) => "重置缩放  Ctrl+0",
            BackFrame => "上一帧  D",
            ForwardFrame => "下一帧  F",
            Repeat => "单曲循环",
            Play => "播放 / 暂停  Space",
            _ => "",
        };
        let (r, _) = self.hits.iter().rev().find(|(r, _)| r.hit(self.mouse))?;
        let adjacent = self
            .recent_tip
            .is_some_and(|(top, at)| top == (r.1 < self.h / 2) && at.elapsed().as_millis() < 300);
        (!tip.is_empty() && (adjacent || self.hover?.elapsed().as_millis() >= 360))
            .then_some((*r, tip))
    }
}

#[test]
fn interrupted_hover_keeps_intensity_and_honors_reduced_motion() {
    let mut v = View {
        motion: true,
        reveal: 0.7,
        mouse: (5, 5),
        ..Default::default()
    };
    v.hits.push((R(0, 0, 10, 10), Next));
    v.hover_changed(Prev);
    assert_eq!(v.reveal, 0.);
    v.mouse = (20, 20);
    v.hits.push((R(18, 18, 10, 10), Prev));
    v.hover_changed(Next);
    assert!((0.0..=0.7).contains(&v.reveal));
    v.feedback = Some((Next, Instant::now()));
    v.motion = false;
    v.animate();
    assert_eq!(v.pressure(Next), 0.);
    assert!(v.last_hot.is_none());
    assert_eq!(v.reveal, 1.);
}

#[test]
fn transport_icons_are_stationary_on_hover() {
    for a in [
        Play,
        Stop,
        Prev,
        Next,
        ForwardFrame,
        BackFrame,
        Repeat,
        Mute,
        Seek,
    ] {
        let mut view = View {
            motion: true,
            mouse: (10, 10),
            hover: Some(Instant::now()),
            ..Default::default()
        };
        view.hits.push((R(0, 0, 20, 20), a));
        assert_eq!(view.hit(), a);
        assert!(view.pose(a).is_none());
    }
}

#[test]
fn neighbouring_hints_and_idle_repaint_are_bounded() {
    use std::time::Duration;
    let now = Instant::now();
    let old = now - Duration::from_secs(1);
    let mut view = View {
        h: 700,
        motion: true,
        tips: true,
        mouse: (10, 10),
        hover: Some(now),
        ..Default::default()
    };
    view.hits.push((R(0, 0, 24, 24), Pin));
    assert!(view.hint().is_none());
    view.recent_tip = Some((true, now));
    assert!(view.hint().is_some());
    view.drag = Seek;
    assert!(view.hint().is_none());
    view.drag = Blank;
    view.recent_tip = Some((false, now));
    assert!(view.hint().is_none());
    view.recent_tip = Some((true, old));
    assert!(view.hint().is_none());
    view.hover = Some(old);
    assert!(view.hint().is_some());
    view.animate();
    view.last_hot = Some((Play, 1., old));
    assert!(view.animate());
    assert!(!view.animate());
    assert!(theme::feedback_exit(0.5) > 0.90);
}

impl View {
    pub fn review_grid(&self) -> ReviewGrid {
        let R(_, top, vw, vh) = self.viewport();
        ReviewGrid::new(R(vw, top + 54, self.side(), vh - 54))
    }
    pub fn editing_row(&self, s: &Session) -> Option<usize> {
        let f = self.edit_note?;
        Some(s.notes.items.partition_point(|n| n.frame < f))
    }
    pub fn editor_box(&self, s: &Session) -> Option<R> {
        let grid = self.review_grid();
        let index = self.editing_row(s)?;
        let count = s.notes.items.len()
            + usize::from(s.notes.items.get(index).map(|n| n.frame) != self.edit_note);
        let offset = grid.reveal(self.note_offset.min(count.saturating_sub(grid.rows)), index);
        let R(x, y, w, _) = grid.row(index.saturating_sub(offset));
        Some(R(x + 12, y + 31, w - 24, 24))
    }
    fn review_panel(&mut self, c: &Canvas, s: &Session, R(x, y, w, h): R) {
        let book = &s.notes;
        let grid = self.review_grid();
        let timeline = s.st.timeline().filter(|_| s.ready);
        let count = book.items.len();
        let editing = self.editing_row(s);
        let extra = self
            .edit_note
            .is_some_and(|f| !book.items.iter().any(|n| n.frame == f));
        let len = count + usize::from(extra);
        if grid.header >= 32 {
            let span = book
                .start
                .map_or_else(|| "标记区间".to_string(), |f| format!("结束 #{f}"));
            let cells = [
                (AddNote, "帧批注", false),
                (NoteRange, &span, book.start.is_some()),
            ];
            let bw = (w - 20) / 2;
            for (i, (action, title, active)) in cells.into_iter().enumerate() {
                let r = R(x + 8 + i as i32 * (bw + 4), y, bw, 28);
                c.round(r, 5, c.p.layer);
                let col = if timeline.is_some() {
                    self.button(c, r, action, active)
                } else {
                    c.p.faint
                };
                c.text(r, title, 12, col, true);
            }
        }
        if grid.header >= 64 {
            let y = if grid.header >= 132 {
                let col = (w - 16) / 6;
                for (i, (tool, label)) in crate::ink::Tool::ALL.into_iter().enumerate() {
                    let r = R(x + 8 + col * i as i32, y + 35, col - 1, 28);
                    let active = self.pen == tool;
                    let fg = if timeline.is_some() {
                        self.button(c, r, Pen(tool), active)
                    } else {
                        c.p.faint
                    };
                    c.text(r, label, if col < 54 { 11 } else { 12 }, fg, true);
                }
                let step = ((w - 160) / 5).clamp(16, 35);
                for (i, &color) in crate::ink::COLORS.iter().enumerate() {
                    let r = R(x + 9 + step * i as i32, y + 68, step, 24);
                    let (cx, cy) = r.mid();
                    if timeline.is_some() {
                        self.button(c, r, PenColor(i), false);
                    }
                    c.circle(cx, cy, 8, if i == self.ink { c.p.ink } else { c.p.track });
                    c.circle(cx, cy, 7, c.p.floor);
                    let tint = if timeline.is_some() {
                        color
                    } else {
                        blend(color, c.p.floor, 0.55)
                    };
                    c.circle(cx, cy, if i == self.ink { 5 } else { 6 }, tint);
                }
                for (i, label) in ["撤销", "恢复上一步"].into_iter().enumerate() {
                    let r = if i == 0 {
                        R(x + w - 152, y + 67, 60, 25)
                    } else {
                        R(x + w - 88, y + 67, 80, 25)
                    };
                    let fg = if book.can(i == 1) {
                        self.button(c, r, History(i == 1), false)
                    } else {
                        c.p.faint
                    };
                    c.text(r, label, 12, fg, true);
                }
                y + 68
            } else {
                y
            };
            let eye = R(x + w - 153, y + 34, 76, 24);
            let fg = self.button(c, eye, ShowInk, self.hide_ink);
            c.text(
                eye,
                if self.hide_ink {
                    "显示标注"
                } else {
                    "隐藏标注"
                },
                12,
                fg,
                true,
            );
            let stats = format!("{}   {count}", crate::locale::tr("批注"));
            c.raw_text(R(x + 12, y + 34, w - 169, 24), &stats, 12, c.p.dim, false);
            for (i, next) in [false, true].into_iter().enumerate() {
                let r = R(x + w - 74 + i as i32 * 34, y + 34, 30, 24);
                let col = if count > 0 {
                    self.button(c, r, StepNote(next), false)
                } else {
                    c.p.faint
                };
                c.text(r, if next { "↓" } else { "↑" }, 14, col, true);
            }
        }
        let rows = grid.rows;
        self.note_offset = self.note_offset.min(len.saturating_sub(rows));
        if let Some(index) = editing {
            self.note_offset = grid.reveal(self.note_offset, index);
        }
        let Some(tc) = timeline else {
            let message = if s.ready {
                "帧率 · 未检测到"
            } else {
                "请先打开文件"
            };
            c.text(grid.row(0), message, TEXT, c.p.dim, true);
            return;
        };
        let frame = tc.frame(s.st.time());
        if len == 0 && rows > 0 {
            c.text(
                grid.row(0),
                "按 N 批注 · Ctrl 拖框标记",
                TEXT,
                c.p.dim,
                true,
            );
        }
        let stamp = |f| tc.relative().format(tc.seconds(f));
        for i in self.note_offset..(self.note_offset + rows).min(len) {
            let r = grid.row(i - self.note_offset);
            let active = editing == Some(i);
            if active {
                c.round(r, 6, c.p.active);
                let f = self.edit_note.unwrap();
                let hint = format!("#{}    {}", f, crate::locale::tr("Enter 保存 · Esc 取消"));
                c.raw_text(
                    R(r.0 + MD, r.1 + XS, r.2 - XL, 22),
                    &hint,
                    CAPTION,
                    c.p.accent,
                    false,
                );
                c.round(R(r.0 + SM, r.1 + 28, r.2 - LG, 30), 4, c.p.layer);
                continue;
            }
            let index = i - usize::from(extra && editing.is_some_and(|a| i > a));
            let n = &book.items[index];
            let current = (n.frame..=n.end).contains(&frame);
            let left = R(r.0, r.1, r.2 - 44, r.3);
            let over = left.hit(self.mouse);
            c.round(
                r,
                6,
                if current {
                    c.p.active
                } else if over {
                    c.p.hot
                } else {
                    c.p.layer
                },
            );
            self.hits.push((left, NoteRow(n.frame)));
            let range = n.frame != n.end;
            let right = r.0 + r.2;
            let time = if range {
                let both = format!("{} – {}", stamp(n.frame), stamp(n.end));
                if c.text_width(&both, 12, true) > left.2 - 70 {
                    format!("#{} – #{}", n.frame, n.end)
                } else {
                    both
                }
            } else {
                format!("{}   #{}", stamp(n.frame), n.frame)
            };
            c.mono(
                R(
                    r.0 + MD,
                    r.1 + 6,
                    (left.2 - if range { 70 } else { 16 }).max(1),
                    22,
                ),
                &time,
                CAPTION,
                if current { c.p.accent } else { c.p.dim },
                false,
            );
            c.raw_text(
                R(r.0 + MD, r.1 + 29, left.2 - LG, 26),
                n.summary(),
                TEXT,
                c.p.ink,
                false,
            );
            let edit = R(right - 44, r.1 + 3, 40, 28);
            let fg = self.button(c, edit, EditNote(n.frame), false);
            c.glyph(icons::EDIT, edit.mid().0, edit.mid().1, TEXT, fg);
            let del = R(right - 44, r.1 + 32, 40, 28);
            self.hits.push((del, DeleteNote(n.frame)));
            if del.hit(self.mouse) {
                c.round(del, 5, c.p.hot);
            }
            let (cx, cy) = del.mid();
            c.glyph(
                icons::CLOSE,
                cx,
                cy,
                12,
                if del.hit(self.mouse) {
                    c.p.danger
                } else {
                    c.p.dim
                },
            );
            if range {
                let button = R(right - 96, r.1 + 3, 50, 28);
                let looping = s.st.a.zip(s.st.b).is_some_and(|(a, b)| {
                    tc.frame(a) == n.frame && tc.frame(b) == n.end.saturating_add(1)
                });
                let col = self.button(c, button, LoopNote(n.frame), looping);
                c.text(button, if looping { "停止" } else { "循环" }, 12, col, true);
            }
        }
        if grid.footer {
            let available = w - 28;
            // Reserve more space for the localized report label than for CSV.
            let corners = [
                0,
                available * 18 / 100,
                available * 56 / 100,
                available * 76 / 100,
                available,
            ];
            let export = self.report.as_ref().map_or_else(
                || "图文报告".to_owned(),
                |j| format!("{}/{} 取消", j.count, j.total),
            );
            for (i, (a, t)) in [
                (SaveNotes, "CSV"),
                (SaveReport, export.as_str()),
                (WriteNotes, "保存"),
                (DeleteNotes, "清空…"),
            ]
            .into_iter()
            .enumerate()
            {
                let r = R(
                    x + SM + corners[i] + i as i32 * XS,
                    y + h - 36,
                    corners[i + 1] - corners[i],
                    28,
                );
                c.round(r, 5, c.p.layer);
                let ink = if count > 0
                    || a == WriteNotes && (s.ready || book.dirty())
                    || a == SaveReport && self.report.is_some()
                {
                    let col = self.button(c, r, a, a == WriteNotes);
                    if a == DeleteNotes && r.hit(self.mouse) {
                        c.p.danger
                    } else {
                        col
                    }
                } else {
                    c.p.faint
                };
                c.text(r, t, 12, ink, true);
            }
        }
    }
}

// The inline EDIT control and painted cards share these bounds at every DPI.
pub struct ReviewGrid {
    area: R,
    header: i32,
    footer: bool,
    rows: usize,
}
impl ReviewGrid {
    const STEP: i32 = 68;
    fn new(area: R) -> Self {
        let footer = area.3 >= Self::STEP + 40;
        let usable = area.3 - if footer { 40 } else { 0 };
        let header = if usable >= Self::STEP + 132 {
            132
        } else if usable >= Self::STEP + 64 {
            64
        } else if usable >= Self::STEP + 32 {
            32
        } else {
            0
        };
        Self {
            area,
            header,
            footer,
            rows: ((usable - header) / Self::STEP).max(1) as usize,
        }
    }
    fn row(&self, i: usize) -> R {
        let R(x, y, w, _) = self.area;
        R(
            x + SM,
            y + self.header + i as i32 * Self::STEP,
            w - LG,
            Self::STEP - XS,
        )
    }
    fn reveal(&self, offset: usize, i: usize) -> usize {
        offset.min(i).max((i + 1).saturating_sub(self.rows))
    }
}

#[cfg(test)]
mod interaction_tests {
    use super::*;
    #[test]
    fn volume_ends_accept_single_clicks() {
        for len in [52, 86] {
            let mut v = View::default();
            v.hits.push((R(10, 0, len + 1, 32), Volume));
            for (pixel, wanted) in [(0, 0.), (len / 2, 0.5), (len, 1.)] {
                v.mouse = (10 + pixel, 16);
                assert_eq!(v.hit(), Volume);
                assert_eq!(v.fraction(Volume), wanted);
            }
        }
    }
    #[test]
    fn notes_keep_actions_and_editor_when_deck_and_banner_share_small_window() {
        let v = View {
            w: 640,
            h: 408,
            deck: 30,
            banner: Some(Default::default()),
            panel: Panel::Notes,
            ..Default::default()
        };
        let grid = v.review_grid();
        assert_eq!(grid.header, 32);
        assert!(grid.footer && grid.rows >= 1);
        let r = grid.row(0);
        assert!(r.1 >= grid.area.1 + 32);
        assert!(r.1 + r.3 <= v.h - v.bottom_height() - 40);
    }
    #[test]
    fn sidebar_hit_bounds_follow_the_transport() {
        let mut v = View {
            w: 1100,
            h: 640,
            panel: Panel::Queue,
            ..Default::default()
        };
        assert!(v.sidebar().hit((1099, 639)));
        assert!(!v.sidebar().hit((1100, 639)));
        assert!(!v.sidebar().hit((1099, 45)));
        for w in [640, 1100] {
            v.w = w;
            for panel in [Panel::Media, Panel::Quality, Panel::Notes] {
                v.panel = panel;
                assert!(!v.sidebar().hit((w - 32, 610)));
                assert!(v.sidebar().hit((w - 32, 140)));
            }
        }
        v.w = 640;
        v.panel = Panel::Queue;
        assert!(!v.sidebar().hit((608, 610)));
    }
    #[test]
    fn last_queue_item_does_not_scroll_past_the_end() {
        let mut v = View {
            offset: 99,
            reveal_current: true,
            ..Default::default()
        };
        v.layout_queue(100, QUEUE_STEP * 10);
        assert_eq!(v.offset, 90);
        assert_eq!(v.rows_visible, 10);
        assert!(!v.reveal_current);
        v.layout_queue(0, QUEUE_STEP * 12);
        assert_eq!((v.offset, v.rows_visible), (0, 0));
    }
    proptest::proptest! {
        #[test]
        fn focused_queue_item_remains_visible(count in 1usize..100000, capacity in 1i32..90, index in 0usize..100000) {
            let index = index % count;
            let mut v = View { offset: index, reveal_current: true, ..Default::default() };
            v.layout_queue(count, capacity * QUEUE_STEP + 1);
            proptest::prop_assert!((v.offset..v.offset + v.rows_visible).contains(&index));
            proptest::prop_assert!(v.offset + v.rows_visible <= count);
            proptest::prop_assert!(v.rows_visible <= capacity as usize);
        }
        #[test]
        fn marker_popup_above_transport(w in 640i32..4000,h in 408i32..2161,deck in 0i32..120,x in 0i32..4000,width in 36i32..389) {
            let v=View{w,h,deck,..Default::default()};
            let r=v.bubble_bounds(R(x.min(w),h-60,12,15),width,true);
            proptest::prop_assert!(r.0>=0 && r.0+r.2<=w && r.1+r.3<=v.viewport().1+v.viewport().3-SM);
        }
        #[test]
        fn note_editor_stays_in_grid(h in 64i32..1400,item in 0usize..500,scroll in 0usize..500) {
            let grid=ReviewGrid::new(R(0,0,320,h));
            let offset=grid.reveal(scroll,item);
            let r=grid.row(item-offset);
            proptest::prop_assert!(offset<=item && item-offset<grid.rows);
            let limit=h-if grid.footer{40}else{0};proptest::prop_assert!(r.1>=grid.header && r.1+r.3<=limit);
        }
    }
}
