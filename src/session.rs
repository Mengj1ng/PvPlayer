use pvplayer::{
    app::{
        media_ext::is_subtitle,
        play_queue::{PlayQueue, media_files_in_folder},
    },
    engine::{self, Backdrop},
    mpv::{EndReason, Event, Mpv, Value, sys::*},
};
use pvplayer::{color::Profile, timecode::Timeline};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

pub const RATES: [f64; 9] = [0.25, 0.5, 0.75, 1., 1.25, 1.5, 2., 3., 4.];
const OBS: &[(&str, i32)] = &[
    ("time-pos", MPV_FORMAT_DOUBLE),
    ("duration", MPV_FORMAT_DOUBLE),
    ("pause", MPV_FORMAT_FLAG),
    ("volume", MPV_FORMAT_DOUBLE),
    ("mute", MPV_FORMAT_FLAG),
    ("speed", MPV_FORMAT_DOUBLE),
    ("eof-reached", MPV_FORMAT_FLAG),
    ("video-params/pixelformat", MPV_FORMAT_STRING),
    ("width", MPV_FORMAT_INT64),
    ("height", MPV_FORMAT_INT64),
    ("container-fps", MPV_FORMAT_DOUBLE),
    ("video-format", MPV_FORMAT_STRING),
    ("audio-codec-name", MPV_FORMAT_STRING),
    ("hwdec-current", MPV_FORMAT_STRING),
    ("track-list", MPV_FORMAT_NODE),
    ("ab-loop-a", MPV_FORMAT_DOUBLE),
    ("ab-loop-b", MPV_FORMAT_DOUBLE),
    ("video-params/alpha", MPV_FORMAT_STRING),
    ("audio-params/samplerate", MPV_FORMAT_INT64),
    ("file-format", MPV_FORMAT_STRING),
    ("frame-drop-count", MPV_FORMAT_INT64),
    ("video-params/primaries", MPV_FORMAT_STRING),
    ("video-params/gamma", MPV_FORMAT_STRING),
    ("video-params/colormatrix", MPV_FORMAT_STRING),
    ("video-params/colorlevels", MPV_FORMAT_STRING),
    ("video-params/hw-pixelformat", MPV_FORMAT_STRING),
    ("video-target-params/gamma", MPV_FORMAT_STRING),
    ("video-target-params/primaries", MPV_FORMAT_STRING),
    ("video-params/max-cll", MPV_FORMAT_DOUBLE),
    ("video-params/max-luma", MPV_FORMAT_DOUBLE),
    ("metadata/by-key/timecode", MPV_FORMAT_STRING),
    ("video-pts", MPV_FORMAT_DOUBLE),
    ("decoder-frame-drop-count", MPV_FORMAT_INT64),
    ("file-size", MPV_FORMAT_INT64),
    ("estimated-vf-fps", MPV_FORMAT_DOUBLE),
    ("demuxer-cache-duration", MPV_FORMAT_DOUBLE),
    ("current-vo", MPV_FORMAT_STRING),
    ("video-out-params/rotate", MPV_FORMAT_INT64),
    ("video-out-params/aspect", MPV_FORMAT_DOUBLE),
    ("osd-dimensions", MPV_FORMAT_NODE),
    ("video-bitrate", MPV_FORMAT_DOUBLE),
    ("audio-bitrate", MPV_FORMAT_DOUBLE),
    ("chapter-list", MPV_FORMAT_NODE),
    ("audio-device-list", MPV_FORMAT_NODE),
    ("audio-params/hr-channels", MPV_FORMAT_STRING),
    ("audio-out-params", MPV_FORMAT_NODE),
];
#[derive(Default)]
pub struct Status {
    pub rates: [f64; 2],
    pub chapters: Vec<Value>,
    pub pos: f64,
    pub dur: f64,
    pub pause: bool,
    pub vol: f64,
    pub mute: bool,
    pub rate: f64,
    pub eof: bool,
    pub pix: String,
    pub w: i64,
    pub h: i64,
    pub fps: f64,
    pub codec: String,
    pub audio: String,
    pub hw: String,
    pub tracks: Vec<Value>,
    pub a: Option<f64>,
    pub b: Option<f64>,
    pub alpha: String,
    pub hz: i64,
    pub container: String,
    pub drops: i64,
    pub prim: String,
    pub gamma: String,
    pub matrix: String,
    pub range: String,
    pub surface: String,
    pub out_gamma: String,
    pub out_prim: String,
    pub cll: f64,
    pub peak: f64,
    pub tc: String,
    pub pts: Option<f64>,
    pub decoder_drops: i64,
    pub bytes: i64,
    pub measured: f64,
    pub buffer: Option<f64>,
    pub vo: String,
    pub rotation: i64,
    pub aspect: f64,
    pub osd: [usize; 6],
}
impl Status {
    pub fn timeline(&self) -> Option<Timeline> {
        let tag = self
            .tracks
            .iter()
            .find(|t| {
                t.get("type").and_then(Value::string) == Some("video")
                    && t.get("selected").is_some_and(Value::flag)
            })
            .and_then(|t| t.get("metadata"))
            .and_then(|v| v.get("timecode").or_else(|| v.get("TIMECODE")))
            .and_then(Value::string)
            .unwrap_or(&self.tc);
        Timeline::new(self.fps, tag)
    }
    pub fn hdr(&self) -> &'static str {
        match self.gamma.as_str() {
            "pq" => "HDR · PQ",
            "hlg" => "HDR · HLG",
            "" => "—",
            _ => "SDR",
        }
    }
    pub fn time(&self) -> f64 {
        self.pts.unwrap_or(self.pos)
    }
    pub fn clamp(&self, t: f64) -> f64 {
        if self.dur > 0. && self.fps >= 1. {
            return t.clamp(0., ((self.dur * self.fps).round() - 1.).max(0.) / self.fps);
        }
        t.max(0.)
    }
    pub fn snap(&self, t: f64) -> f64 {
        if self.fps >= 1. && self.fps.is_finite() {
            self.clamp((t * self.fps).round() / self.fps)
        } else {
            t.clamp(0., self.dur.max(0.))
        }
    }
    pub fn bitrate(&self, k: usize) -> String {
        let bps = if k == 2 {
            if self.dur <= 0. {
                0.
            } else {
                self.bytes as f64 * 8. / self.dur
            }
        } else if self.rates[k] > 0. {
            self.rates[k]
        } else {
            self.tracks
                .iter()
                .find(|t| {
                    t.get("type").and_then(Value::string) == Some(["video", "audio"][k])
                        && t.get("selected").is_some_and(Value::flag)
                })
                .and_then(|t| t.get("demux-bitrate"))
                .and_then(Value::double)
                .unwrap_or(0.)
        };
        if bps >= 1e6 {
            format!("{:.2} Mb/s", bps / 1e6)
        } else if bps > 0. {
            format!("{:.0} kb/s", bps / 1e3)
        } else {
            "—".into()
        }
    }
    pub fn label(&self, mode: usize, time: f64) -> String {
        let time = self.clamp(time);
        match (mode, self.timeline()) {
            (1, _) => self.tc_label(time),
            (2, Some(tc)) => tc.relative().format(time),
            _ => engine::clock(time),
        }
    }
    pub fn tc_label(&self, time: f64) -> String {
        self.timeline()
            .map_or_else(|| engine::clock(time), |tc| tc.format(time))
    }
    pub fn has_alpha(&self) -> bool {
        engine::alpha_format(&self.pix)
            || matches!(self.alpha.as_str(), "straight" | "premul" | "premultiplied")
    }
    fn update(&mut self, id: u64, v: Value) {
        let n = v.double().unwrap_or_default();
        let s = || v.string().unwrap_or_default().to_owned();
        match id {
            0 => self.pos = n,
            1 => self.dur = n,
            2 => self.pause = v.flag(),
            3 => self.vol = n,
            4 => self.mute = v.flag(),
            5 => self.rate = n,
            6 => self.eof = v.flag(),
            7 => self.pix = s(),
            8 => self.w = n as i64,
            9 => self.h = n as i64,
            10 => self.fps = n,
            11 => self.codec = s(),
            12 => self.audio = s(),
            13 => self.hw = s(),
            14 => self.tracks = v.list().to_vec(),
            15 => self.a = v.double(),
            16 => self.b = v.double(),
            17 => self.alpha = s(),
            18 => self.hz = n as i64,
            19 => self.container = s(),
            20 => self.drops = n as i64,
            21 => self.prim = s(),
            22 => self.gamma = s(),
            23 => self.matrix = s(),
            24 => self.range = s(),
            25 => self.surface = s(),
            26 => self.out_gamma = s(),
            27 => self.out_prim = s(),
            28 => self.cll = n,
            29 => self.peak = n,
            30 => self.tc = s(),
            31 => self.pts = v.double(),
            32 => self.decoder_drops = n as i64,
            33 => self.bytes = n as i64,
            34 => self.measured = n,
            35 => self.buffer = v.double().filter(|x| *x >= 0.),
            36 => self.vo = s(),
            37 => self.rotation = n as i64,
            38 => self.aspect = n,
            40 | 41 => self.rates[(id - 40) as usize] = n,
            42 => self.chapters = v.list().to_vec(),
            39 => {
                self.osd = ["w", "h", "ml", "mt", "mr", "mb"].map(|key| {
                    v.get(key).and_then(Value::int).unwrap_or(0).clamp(0, 65536) as usize
                })
            }
            _ => {}
        }
    }
}
pub struct Session {
    pub seq: Option<crate::sequence::Sequence>,
    pub scan: Option<crate::sequence::IndexJob>,
    pub delta: Option<(u64, Option<crate::inspect::Pixels>)>,
    pub delta_at: Option<Instant>,
    pub use_proxy: bool,
    pub studio: crate::studio::Studio,
    pub scopes: crate::scopes::Scopes,
    pub monitor: crate::inspect::Monitor,
    pub notes: crate::notes::Notebook,
    pub health: crate::health::Health,
    pub device_name: String,
    pub output_id: u64,
    pub layout: String,
    pub audio_cfg: crate::prefs::Prefs,
    pub strip: crate::preview::Strip,
    pub adaptive: bool,
    pub strip_enabled: bool,
    seek_start: Option<Instant>,
    pub m: Mpv,
    pub profile: Profile,
    pub generation: u64,
    pub scrubbing: bool,
    resume_after_drag: bool,
    last_jump: Option<(Instant, f64)>,
    in_flight: bool,
    pub st: Status,
    pub queue: PlayQueue,
    pub back: Backdrop,
    pub repeat: bool,
    pub continue_playing: bool,
    pub pause_on_start: bool,
    pub software: bool,
    pub ready: bool,
    pub loading: bool,
    pub error: String,
    pub title: String,
    pending: Option<usize>,
    pending_sub: Vec<PathBuf>,
    pub notice: Option<String>,
    // Delay frame commands until mpv actually presents the sought frame.
    seek_id: u64,
    acknowledged: bool,
    await_frame: Option<Instant>,
    deferred_step: Option<bool>,
}
impl Session {
    pub fn new(m: Mpv) -> Self {
        for (i, (key, kind)) in OBS.iter().enumerate() {
            m.observe(i as u64, key, *kind)
        }
        Self {
            seq: None,
            scan: None,
            delta: None,
            delta_at: None,
            use_proxy: false,
            studio: Default::default(),
            scopes: Default::default(),
            notes: Default::default(),
            monitor: Default::default(),
            health: Default::default(),
            device_name: "auto".into(),
            output_id: 0,
            layout: String::new(),
            audio_cfg: Default::default(),
            strip: Default::default(),
            adaptive: true,
            strip_enabled: false,
            seek_start: None,
            m,
            profile: Profile::Auto,
            generation: 0,
            scrubbing: false,
            resume_after_drag: false,
            last_jump: None,
            in_flight: false,
            st: Status {
                vol: 75.,
                rate: 1.,
                ..Default::default()
            },
            queue: PlayQueue::from_paths([]),
            back: Backdrop::Tiles,
            repeat: false,
            continue_playing: true,
            pause_on_start: false,
            software: false,
            ready: false,
            loading: false,
            error: String::new(),
            title: String::new(),
            pending: None,
            pending_sub: vec![],
            notice: None,
            seek_id: 1000,
            acknowledged: false,
            await_frame: None,
            deferred_step: None,
        }
    }
    pub fn volume(&self, n: f64) {
        self.m.set("volume", &Value::Double(n.clamp(0., 100.)));
        self.m.set("mute", &Value::Flag(false));
    }
    pub fn limit_preview(&self) -> bool {
        self.adaptive && self.health.constrained() && !self.st.pause
    }
    pub fn begin_drag(&mut self) {
        if self.ready && self.st.dur > 0. {
            self.scrubbing = true;
            self.resume_after_drag = !self.st.pause && !self.st.eof;
            self.in_flight = false;
            self.last_jump = None;
            if self.resume_after_drag {
                self.m.set("pause", &Value::Flag(true));
            }
        }
    }
    pub fn drag_target(&self) -> Option<f64> {
        self.last_jump.map(|(_, t)| t)
    }
    pub fn scrub(&mut self, t: f64) {
        if !self.scrubbing {
            return;
        }
        let target = self.st.snap(t);
        if let Some((last, prev)) = self.last_jump
            && ((target - prev).abs() < 0.00001
                || (self.in_flight && last.elapsed() < Duration::from_millis(250)))
        {
            return;
        }
        // One exact request at a time. The view holds the newest pointer position.
        self.last_jump = Some((Instant::now(), target));
        if self.use_proxy && self.studio.ready() {
            return;
        }
        self.in_flight = true;
        self.drag_seek(target);
    }
    pub fn drag_seek(&mut self, target: f64) {
        // An adjacent forward move can reuse the decoder queue. Jumping
        // back to the GOP start on every single frame stalls long-GOP video.
        if self.st.pause
            && self.settled()
            && !self.st.eof
            && (self.st.fps * (target - self.st.time()) - 1.).abs() < 0.05
        {
            self.m.command(61, &["frame-step"]);
            return;
        }
        self.m
            .command(61, &["seek", &target.to_string(), "absolute+exact"]);
    }
    pub fn finish_drag(&mut self, t: Option<f64>) {
        if !self.scrubbing {
            return;
        }
        self.scrubbing = false;
        self.in_flight = false;
        if let Some(t) = t {
            let target = self.st.snap(t);
            self.last_jump = Some((Instant::now(), target));
            self.seek(target);
        }
        if self.resume_after_drag {
            self.m.set("pause", &Value::Flag(false));
        }
    }
    pub fn step(&mut self, back: bool) {
        if !self.ready {
            return;
        }
        if self.await_frame.is_some() {
            self.deferred_step = Some(back);
        } else {
            self.m.command(
                1,
                &[if back {
                    "frame-back-step"
                } else {
                    "frame-step"
                }],
            );
        }
    }
    pub fn settled(&self) -> bool {
        self.await_frame.is_none()
    }
    pub fn seek(&mut self, t: f64) {
        if self.ready {
            self.seek_id += 1;
            self.seek_start = Some(Instant::now());
            self.await_frame = Some(Instant::now());
            self.acknowledged = false;
            self.deferred_step = None;
            self.m.command(
                self.seek_id,
                &[
                    "seek",
                    &t.clamp(0., self.st.dur.max(0.)).to_string(),
                    "absolute+exact",
                ],
            );
        }
    }
    fn clear_sequence(&mut self) {
        if self.seq.take().is_some() {
            self.m.set("glsl-shaders", &Value::Str(String::new()));
        }
    }
    fn apply_background(&self) {
        if let Some(q) = &self.seq {
            q.composite(self);
        }
        if self.st.has_alpha() {
            self.back.apply(&self.m);
        } else {
            Backdrop::Black.apply(&self.m);
        }
    }
    pub fn backdrop(&mut self, b: Backdrop) {
        self.monitor.probe = None;
        self.back = b;
        self.apply_background();
        if self.ready {
            self.notice = Some(if self.st.has_alpha() {
                format!("透明背景 · {}", b.label())
            } else {
                format!("{} · 当前画面未检测到 Alpha", b.label())
            });
        }
    }
    pub fn enqueue(&mut self, paths: Vec<PathBuf>) -> usize {
        let batch = PlayQueue::from_paths(crate::sequence::group(
            paths.into_iter().flat_map(|p| {
                if p.is_dir() {
                    media_files_in_folder(&p)
                } else {
                    vec![p]
                }
            }),
            self.audio_cfg.flag(crate::prefs::img_detect),
        ));
        let added = self.queue.append(batch);
        if added > 0 && !self.ready && !self.loading {
            self.start(self.queue.len() - added);
        }
        self.notice = Some(if added == 0 {
            "没有新增可播放的文件".into()
        } else {
            format!("已追加 {added} 项")
        });
        added
    }
    pub fn open(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let (subs, paths): (Vec<_>, Vec<_>) = paths.into_iter().partition(|x| is_subtitle(x));
        if paths.is_empty() {
            if self.ready {
                for s in subs {
                    self.m
                        .command(1, &["sub-add", &s.to_string_lossy(), "select"]);
                }
            } else {
                self.notice = Some("请先打开视频".into());
            }
            return;
        }
        let q = if paths.len() == 1 && !paths[0].is_dir() {
            PlayQueue::single(paths[0].clone())
        } else {
            PlayQueue::from_paths(crate::sequence::group(
                paths.into_iter().flat_map(|p| {
                    if p.is_dir() {
                        media_files_in_folder(&p)
                    } else {
                        vec![p]
                    }
                }),
                self.audio_cfg.flag(crate::prefs::img_detect),
            ))
        };
        if q.is_empty() {
            self.notice = Some("未找到可播放的媒体文件".into());
            return;
        }
        self.queue = q;
        self.pending_sub = subs;
        self.start(0)
    }
    pub fn start(&mut self, index: usize) {
        if index >= self.queue.len() {
            return;
        }
        if self.loading && self.scan.is_none() {
            self.pending = Some(index);
            return;
        }
        self.scan = None;
        self.clear_sequence();
        self.queue.select(index);
        self.generation += 1;
        self.seek_id += 1;
        self.await_frame = None;
        self.deferred_step = None;
        self.acknowledged = false;
        self.scrubbing = false;
        self.st.pts = None;
        self.st.rates = [0.; 2];
        self.last_jump = None;
        self.monitor.reset_source(&self.m);
        self.scopes.reset();
        self.health = Default::default();
        self.notes.items.clear();
        self.seek_start = None;
        self.st.tc.clear();
        self.st.tracks.clear();
        self.loading = true;
        self.ready = false;
        self.st.eof = false;
        self.st.pos = 0.;
        self.st.dur = 0.;
        self.error.clear();
        let path = self.queue.current().unwrap();
        if let Err(e) = self.notes.bind(path) {
            self.notice = Some(format!("读取批注失败 · {e}"));
        }
        self.title = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.m.set("ab-loop-a", &Value::Str("no".into()));
        self.m.set("ab-loop-b", &Value::Str("no".into()));
        self.m.set("pause", &Value::Flag(self.pause_on_start));
        // A live hwdec switch discards the reference frames of a paused long GOP.
        // mpv restores the previous file-local option before the next load.
        if crate::sequence::image(path) {
            self.m.command(1, &["stop"]);
            self.scan = Some(crate::sequence::scan(path.to_owned(), self.audio_cfg));
            return;
        }
        if self.software {
            self.m.command(
                101,
                &[
                    "loadfile",
                    &path.to_string_lossy(),
                    "replace",
                    "-1",
                    "hwdec=no",
                ],
            );
        } else {
            engine::load(&self.m, path, 101);
        }
    }
    pub fn stop(&mut self) {
        self.clear_sequence();
        self.scan = None;
        self.m.command(1, &["stop"]);
        self.pending = None;
        self.pending_sub.clear();
        self.generation += 1;
        self.seek_id += 1;
        self.await_frame = None;
        self.deferred_step = None;
        self.acknowledged = false;
        self.title.clear();
        self.notes.items.clear();
        self.error.clear();
        self.scrubbing = false;
        self.loading = false;
        self.ready = false;
        self.st.pos = 0.;
        self.st.dur = 0.;
        self.st.pts = None;
    }
    pub fn toggle(&mut self) {
        if self.ready {
            if self.st.eof {
                self.seek(0.);
                self.m.set("pause", &Value::Flag(false))
            } else {
                self.m.command(1, &["cycle", "pause"])
            }
        } else if !self.loading {
            self.start(self.queue.cursor())
        }
    }
    pub fn poll(&mut self) -> bool {
        let mut changed = self.sequence_poll();
        while let Some(e) = self.m.next_event() {
            changed = true;
            match e {
                Event::CommandReply { id, result, .. } if id >= crate::displays::DELTA => {
                    self.delta = Some((id, crate::inspect::Pixels::read(result)))
                }
                Event::CommandReply {
                    id: crate::scopes::REPLY,
                    result,
                    ..
                } => self.scopes.receive(result),
                Event::CommandReply { id, result, .. }
                    if self.monitor.probe.as_ref().is_some_and(|p| p.id == id) =>
                {
                    self.monitor.probe.as_mut().unwrap().output =
                        crate::inspect::Pixels::read(result);
                }
                Event::CommandReply {
                    id: 592,
                    error: Some(e),
                    ..
                } => {
                    self.monitor.channel = crate::inspect::Channel::Composite;
                    self.monitor.interpretation = crate::inspect::Interpretation::Auto;
                    self.notice = Some(format!("无法切换通道 · {e}"));
                }
                Event::CommandReply {
                    id: 593 | 594,
                    error: Some(e),
                    ..
                } => {
                    self.monitor.enabled = false;
                    self.notice = Some(format!("监看 LUT 不可用 · {e}"));
                }
                Event::Property { id, value } => {
                    if matches!(id, 2 | 7 | 26 | 27 | 37..=39) {
                        self.scopes.invalidate();
                    }
                    match id {
                        43 => {
                            crate::prefs::enumerate_outputs(&value);
                            let name = self.audio_cfg.choose();
                            if name != self.device_name {
                                if name == "auto" && self.output_id != 0 {
                                    self.notice =
                                        Some("所选音频设备已断开，回到系统默认设备".into());
                                }
                                self.device_name = name.clone();
                                self.m.set("audio-device", &Value::Str(name));
                            }
                        }
                        44 => {
                            let layout = value.string().unwrap_or_default();
                            let graph = self.audio_cfg.filters(layout);
                            if graph != self.audio_cfg.filters(&self.layout) {
                                self.m.set("af", &Value::Str(graph));
                            }
                            self.layout = layout.into();
                        }
                        45 => {
                            let v = |k| value.get(k).and_then(Value::string).unwrap_or("—");
                            crate::prefs::actual(&format!(
                                "{}  ·  {} Hz  ·  {}",
                                v("channels"),
                                value
                                    .get("samplerate")
                                    .and_then(Value::int)
                                    .unwrap_or_default(),
                                v("format")
                            ));
                        }
                        _ => {}
                    }
                    let alpha = self.st.has_alpha();
                    self.st.update(id, value);
                    if id == 0
                        && self.scrubbing
                        && self.last_jump.is_some_and(|(_, t)| {
                            (self.st.time() - t).abs() * self.st.fps.max(1.) < 0.4
                        })
                    {
                        self.in_flight = false;
                    }
                    if self.ready && alpha != self.st.has_alpha() {
                        self.apply_background();
                    }
                }
                Event::CommandReply { id, error, .. } if id == self.seek_id => {
                    if let Some(reason) = error {
                        self.await_frame = None;
                        self.deferred_step = None;
                        self.notice = Some(format!("定位失败 · {reason}"));
                    } else {
                        self.acknowledged = true;
                    }
                }
                Event::PlaybackRestart => {
                    self.in_flight = false;
                    if self.acknowledged {
                        if let Some(at) = self.seek_start.take() {
                            self.health.seeked(at.elapsed().as_millis());
                        }
                        self.await_frame = None;
                        self.acknowledged = false;
                    }
                }
                Event::FileLoaded if self.loading => {
                    // A consecutive clip can have exactly the same timecode tag.
                    for i in [14, 30] {
                        let (name, kind) = OBS[i];
                        self.m.get(i as u64, name, kind);
                    }
                    self.await_frame = Some(Instant::now());
                    self.acknowledged = true;
                    self.ready = true;
                    self.loading = false;
                    self.error.clear();
                    self.apply_background();
                    for s in self.pending_sub.drain(..) {
                        self.m
                            .command(1, &["sub-add", &s.to_string_lossy(), "select"]);
                    }
                }
                Event::EndFile {
                    reason: EndReason::Error,
                    error,
                    ..
                } => {
                    self.loading = false;
                    self.ready = false;
                    self.pending_sub.clear();
                    self.error = format!("无法播放 · {}", error.unwrap_or_default());
                }
                Event::CommandReply {
                    id: 101,
                    error: Some(e),
                    ..
                } => {
                    self.loading = false;
                    self.ready = false;
                    self.pending_sub.clear();
                    self.error = format!("无法打开 · {e}");
                }
                Event::CommandReply { error: Some(e), .. } => {
                    self.notice = Some(format!("操作失败 · {e}"))
                }
                Event::Log { prefix, text, .. } => eprintln!("{prefix}: {text}"),
                Event::QueueOverflow => {
                    self.m.forget_sets();
                    for (i, (key, kind)) in OBS.iter().enumerate() {
                        self.m.get(i as u64, key, *kind)
                    }
                }
                _ => {}
            }
        }
        if self
            .await_frame
            .is_some_and(|t| t.elapsed() > Duration::from_secs(5))
        {
            self.await_frame = None;
        }
        if self.await_frame.is_none()
            && let Some(back) = self.deferred_step.take()
        {
            self.step(back);
        }
        if !self.loading {
            if let Some(n) = self.pending.take() {
                self.start(n)
            } else if self.ready
                && !self.scrubbing
                && self.st.eof
                && self.continue_playing
                && !self.repeat
                && self.queue.next_path().is_some()
            {
                self.start(self.queue.cursor() + 1);
            }
        }
        if self.ready {
            changed |= self.health.sample(
                &self.st,
                !self.st.pause && self.settled() && !self.scrubbing,
            );
        }
        changed
    }
}
