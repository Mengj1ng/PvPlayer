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

#[path = "cold_seek.rs"]
mod cold_seek;
#[path = "drive.rs"]
pub(crate) mod drive;
#[path = "video_rate.rs"]
mod video_rate;
pub(crate) use cold_seek::REST as SCRUB_REST;
pub(crate) use video_rate::sparse;

pub const RATES: [f64; 9] = [0.25, 0.5, 0.75, 1., 1.25, 1.5, 2., 3., 4.];
const CACHE_END: u64 = 490;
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
    ("seeking", MPV_FORMAT_FLAG),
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
    ("edition-list", MPV_FORMAT_NODE),
    ("edition", MPV_FORMAT_INT64),
    ("play-direction", MPV_FORMAT_STRING),
];
#[derive(Default)]
pub struct Status {
    pub rates: [f64; 2],
    pub editions: Vec<Value>,
    pub edition: usize,
    pub clipboard: Option<crate::inspect::Pixels>,
    pub chapters: Vec<Value>,
    pub pos: f64,
    pub dur: f64,
    pub pause: bool,
    pub vol: f64,
    pub mute: bool,
    pub rate: f64,
    pub backward: bool,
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
    pub seeking: bool,
    pub decoder_drops: i64,
    pub bytes: i64,
    pub measured: f64,
    pub buffer: Option<f64>,
    pub cache_end: f64,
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
        self.pos
    }
    pub fn frame_rate(&self) -> f64 {
        Timeline::new(self.fps, "").map_or(self.fps, Timeline::rate)
    }
    pub fn clamp(&self, t: f64) -> f64 {
        if !t.is_finite() {
            return 0.;
        }
        if self.dur > 0. && self.fps >= 1. && self.fps.is_finite() {
            let rate = self.frame_rate();
            let last = ((self.dur * rate).round() - 1.).max(0.) / rate;
            return t.clamp(0., last.min(self.dur));
        }
        t.max(0.)
    }
    pub fn snap(&self, t: f64) -> f64 {
        if !t.is_finite() {
            return 0.;
        }
        if self.fps >= 1. && self.fps.is_finite() {
            let rate = self.frame_rate();
            self.clamp((t * rate).round() / rate)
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
        if bps.is_finite() && bps > 0. {
            format!("{:.0} Kbps", bps / 1e3)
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
    fn background(&self, selected: Backdrop) -> Backdrop {
        if self.has_alpha() {
            selected
        } else {
            Backdrop::Black
        }
    }
    pub fn has_alpha(&self) -> bool {
        engine::alpha_format(&self.pix)
            || matches!(self.alpha.as_str(), "straight" | "premul" | "premultiplied")
    }
    fn update(&mut self, id: u64, v: Value) {
        let n = v.double().filter(|v| v.is_finite()).unwrap_or_default();
        let s = || v.string().unwrap_or_default().to_owned();
        match id {
            CACHE_END => self.cache_end = n,
            46 => self.editions = v.list().to_vec(),
            47 => self.edition = n as usize,
            48 => self.backward = s() == "backward",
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
            31 => self.seeking = v.flag(),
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
// A position update alone can precede the decoded frame. An exact request
// goes through the same reply/restart barrier as keyboard navigation.
#[derive(Clone, Copy, Debug, PartialEq)]
enum DragJob {
    Exact(f64),
    Coarse,
    Step(f64),
}

impl Status {
    fn paused_video(&self) -> bool {
        self.pause && !self.seeking && !self.eof && self.w > 0 && self.fps >= 1.
    }
    fn at_frame(&self, target: f64) -> bool {
        self.paused_video() && (self.time() - target).abs() * self.fps < 0.4
    }
}

// Exact exists only for a successfully queued request in the current session.
// Releasing an outstanding request preserves its reply/restart barrier.
fn reusable(job: Option<DragJob>, target: f64, st: &Status, settled: bool) -> bool {
    job == Some(DragJob::Exact(target))
        && if settled {
            st.at_frame(target)
        } else {
            !st.eof
        }
}

// Disjoint command namespaces below the difference-view range (bit 52).
pub const SEEK_BASE: u64 = 1 << 50;
pub const PROBE_BASE: u64 = 1 << 51;
pub fn request_id(base: u64, serial: u64) -> u64 {
    base | (serial & (SEEK_BASE - 1))
}

enum Pending {
    Open(usize),
    ReloadImages,
}

pub struct Session {
    pub video_rate: video_rate::Meter,
    pub seq: Option<crate::sequence::Sequence>,
    pub scan: Option<crate::sequence::IndexJob>,
    photos: Option<crate::sequence::PhotoFolder>,
    pub image_mode: u8,
    pub delta: Option<(u64, Option<crate::inspect::Pixels>)>,
    pub delta_at: Option<Instant>,
    pub use_proxy: bool,
    pub quick: crate::studio::Quick,
    pub warm_frames: crate::preview::Neighbors,
    pub studio: crate::studio::Studio,
    pub scopes: crate::scopes::Scopes,
    pub monitor: crate::inspect::Monitor,
    pub notes: crate::notes::Notebook,
    pub health: crate::health::Health,
    pub device_name: String,
    pub output_id: u64,
    pub layout: String,
    pub audio_cfg: crate::prefs::Prefs,
    // Last requested rate. The async speed observer can lag rapid key presses.
    pub requested_rate: f64,
    pub strip: crate::preview::Strip,
    pub adaptive: bool,
    pub strip_enabled: bool,
    fade: Option<(Instant, f64)>,
    seek_start: Option<Instant>,
    jump_target: Option<f64>,
    drag_focus: Option<(f64, Instant)>,
    pub shuttle: Option<f64>,
    pub m: Mpv,
    pub profile: Profile,
    pub generation: u64,
    pub scrubbing: bool,
    resume_after_drag: bool,
    cold: cold_seek::ColdSeek,
    last_jump: Option<(Instant, f64)>,
    #[cfg(test)]
    pub restarts: usize,
    #[cfg(test)]
    pub completed_seeks: usize,
    drag_job: Option<DragJob>,
    pub st: Status,
    pub queue: PlayQueue,
    pub queue_revision: u64,
    pub siblings: Option<std::sync::mpsc::Receiver<PlayQueue>>,
    ts_retry: bool,
    ts_resume: Option<f64>,
    pub back: Backdrop,
    pub repeat: bool,
    pub continue_playing: bool,
    pub pause_on_start: bool,
    pub software: bool,
    pub seek_threads: bool,
    pub hdd: bool,
    pub mov: Option<drive::Warmup>,
    reduced_read: bool,
    pub ready: bool,
    pub loading: bool,
    pub error: String,
    pub title: String,
    pending: Option<Pending>,
    pending_sub: Vec<PathBuf>,
    pub notice: Option<String>,
    // Delay frame commands until mpv actually presents the sought frame.
    seek_id: u64,
    acknowledged: bool,
    await_frame: Option<Instant>,
    deferred_step: Option<bool>,
}
impl drive::Pace {
    fn start(&mut self, mpv: &Mpv, cfg: crate::prefs::Prefs, layout: &str, target: f64) {
        self.automatic = true;
        self.applied = self.initial.min(target);
        mpv.set(
            "af",
            &Value::Str(cfg.playback_filters(layout, self.applied, true)),
        );
        mpv.set("speed", &Value::Double(self.applied));
    }
}

impl Session {
    pub fn new(m: Mpv) -> Self {
        for (i, (key, kind)) in OBS.iter().enumerate() {
            m.observe(i as u64, key, *kind)
        }
        Self {
            video_rate: Default::default(),
            seq: None,
            scan: None,
            delta: None,
            delta_at: None,
            use_proxy: false,
            quick: Default::default(),
            warm_frames: Default::default(),
            studio: Default::default(),
            scopes: Default::default(),
            notes: Default::default(),
            monitor: Default::default(),
            health: Default::default(),
            device_name: "auto".into(),
            output_id: 0,
            layout: String::new(),
            audio_cfg: Default::default(),
            requested_rate: 1.,
            strip: Default::default(),
            adaptive: true,
            strip_enabled: false,
            fade: None,
            seek_start: None,
            jump_target: None,
            drag_focus: None,
            shuttle: None,
            m,
            profile: Profile::Auto,
            generation: 0,
            scrubbing: false,
            resume_after_drag: false,
            cold: Default::default(),
            last_jump: None,
            #[cfg(test)]
            restarts: 0,
            #[cfg(test)]
            completed_seeks: 0,
            drag_job: None,
            st: Status {
                vol: 75.,
                rate: 1.,
                ..Default::default()
            },
            siblings: None,
            photos: None,
            image_mode: 0,
            ts_retry: false,
            ts_resume: None,
            queue: PlayQueue::from_paths([]),
            queue_revision: 0,
            back: Backdrop::Tiles,
            repeat: false,
            continue_playing: true,
            pause_on_start: false,
            software: false,
            seek_threads: false,
            hdd: false,
            mov: None,
            reduced_read: false,
            ready: false,
            loading: false,
            error: String::new(),
            title: String::new(),
            pending: None,
            pending_sub: vec![],
            notice: None,
            seek_id: SEEK_BASE,
            acknowledged: false,
            await_frame: None,
            deferred_step: None,
        }
    }
    pub fn fading(&self) -> bool {
        self.fade.is_some()
    }
    fn soften(&mut self, vol: f64) {
        self.m.set("volume", &Value::Double(0.));
        self.fade = Some((Instant::now(), vol));
    }
    pub fn volume(&mut self, n: f64) {
        let n = n.clamp(0., 100.);
        if self.st.mute
            && !self.audio_cfg.flag(crate::prefs::bitstream)
            && self.ready
            && !self.st.pause
            && self.fade.is_none()
        {
            self.soften(n);
        } else {
            self.fade = None;
            self.m.set("volume", &Value::Double(n));
        }
        self.m.set("mute", &Value::Flag(false));
    }
    pub fn toggle_mute(&mut self) {
        if self.st.mute {
            self.volume(self.fade.map_or(self.st.vol, |(_, v)| v));
        } else {
            self.m.set("mute", &Value::Flag(true));
            if let Some((_, v)) = self.fade.take() {
                self.m.set("volume", &Value::Double(v));
            }
        }
    }
    fn pacing(&self) -> bool {
        self.mov.as_ref().is_some_and(|m| m.pace.automatic)
    }
    pub fn audio_filters(&self, cfg: crate::prefs::Prefs) -> String {
        cfg.playback_filters(&self.layout, self.effective_rate(), self.pacing())
    }
    pub fn configure_audio(&mut self, cfg: crate::prefs::Prefs, rate: Option<f64>) {
        let next = rate.unwrap_or(self.effective_rate());
        let graph = cfg.playback_filters(&self.layout, next, self.pacing());
        if graph != self.audio_filters(self.audio_cfg) {
            self.m.set("af", &Value::Str(graph));
        }
        self.audio_cfg = cfg;
        if let Some(rate) = rate {
            self.requested_rate = rate;
            if let Some(m) = self.mov.as_mut() {
                m.pace.applied = rate;
            }
            self.m.set("speed", &Value::Double(rate));
        }
    }
    pub fn effective_rate(&self) -> f64 {
        self.mov
            .as_ref()
            .filter(|m| m.pace.automatic)
            .map_or(self.requested_rate, |m| m.pace.applied)
    }
    fn clear_movie(&mut self) {
        if let Some(m) = self.mov.take()
            && m.pace.automatic
        {
            self.m.set("speed", &Value::Double(self.requested_rate));
            self.m
                .set("af", &Value::Str(self.audio_filters(self.audio_cfg)));
        }
    }
    fn reset_movie_reader(&mut self) {
        if let Some(m) = &mut self.mov {
            m.pace.reset();
            self.st.cache_end = 0.;
            self.st.buffer = None;
            m.last_query = None;
        }
    }
    pub fn device(&mut self, name: String, pcm: bool) {
        if self.ready
            && !self.st.pause
            && !self.st.mute
            && pcm
            && !self.audio_cfg.flag(crate::prefs::bitstream)
        {
            self.soften(self.fade.map_or(self.st.vol, |(_, v)| v));
        }
        self.device_name = name.clone();
        self.m.set("audio-device", &Value::Str(name));
    }
    fn fade_tick(&mut self) {
        if let Some((start, target)) = self.fade {
            let t = start.elapsed().as_secs_f64() / 0.12;
            let gain = if t >= 1. {
                self.fade = None;
                1.
            } else {
                t * t * (3. - 2. * t)
            };
            self.m.set("volume", &Value::Double(target * gain));
        }
    }
    pub fn limit_preview(&self) -> bool {
        (self.adaptive && self.health.constrained() || self.audio_cfg[crate::prefs::workload] == 3)
            && !self.st.pause
    }
    pub fn warm_neighbors(&mut self, hidden: bool) {
        let mode = self.audio_cfg[crate::prefs::workload];
        if hidden || mode >= 2 || self.mov_busy() || crate::studio::pressure(Instant::now()).0 {
            self.warm_frames.clear();
            return;
        }
        if self.ready
            && self.photos.is_none()
            && let Some(seq) = self.seq.as_ref().filter(|q| q.files.len() == 1)
            && !seq.files[0].to_string_lossy().starts_with('\\')
        {
            self.photos = Some(crate::sequence::PhotoFolder::new(seq.files[0].clone()));
        }
        if let Some(folder) = self.photos.as_mut()
            && folder.indexed().is_none()
            && !folder.pending()
        {
            let _ = folder.poll();
        }
        let q = self
            .photos
            .as_ref()
            .and_then(|f| f.indexed())
            .unwrap_or(&self.queue);
        if self.ready
            && self.settled()
            && !self.scrubbing
            && (self.st.pause || mode == 1 || self.st.dur - self.st.time() < 4.)
            && !self.health.constrained()
            && q.len() > 1
        {
            self.warm_frames.schedule(q, self.generation, mode == 1);
        }
    }
    pub fn mov_busy(&self) -> bool {
        self.mov
            .as_ref()
            .is_some_and(|m| m.waiting || (self.hdd && !self.st.pause && !self.st.eof))
    }
    pub fn preloading(&self) -> Option<u8> {
        self.mov
            .as_ref()
            .filter(|m| m.waiting && self.ready)
            .map(|m| m.percent)
    }
    fn cancel_preload(&mut self) -> bool {
        self.mov
            .as_mut()
            .is_some_and(|m| std::mem::take(&mut m.waiting))
    }
    fn preload_tick(&mut self) -> bool {
        if !self.ready || !self.settled() {
            return false;
        }
        let Some(m) = self.mov.as_mut().filter(|m| m.waiting || m.pace.automatic) else {
            return false;
        };
        if m.waiting && (!self.st.pause || self.st.eof || self.scrubbing) {
            m.waiting = false;
            return true;
        }
        if !m.waiting && (self.st.pause || self.scrubbing || self.st.seeking || self.st.backward) {
            m.pace.reset();
            return false;
        }
        let now = Instant::now();
        let elapsed = now
            .duration_since(*m.since.get_or_insert(now))
            .as_secs_f64();
        // Only while actively pacing or preloading a production MOV.
        if m.last_query
            .is_none_or(|at| now.duration_since(at) >= Duration::from_millis(100))
        {
            m.last_query = Some(now);
            self.m
                .get(CACHE_END, "demuxer-cache-time", MPV_FORMAT_DOUBLE);
        }
        if !m.waiting {
            let speed = if self.audio_cfg.flag(crate::prefs::bitstream) || self.st.eof {
                self.requested_rate
            } else {
                m.pace
                    .update(&self.st, elapsed, self.requested_rate, m.plan.frames)
            };
            if m.pace.applied == speed {
                return false;
            }
            m.pace.applied = speed;
            self.m.set("speed", &Value::Double(speed));
            return true;
        }
        let prev = m.percent;
        if self.st.dur > 0. && self.st.fps > 0. && m.progress(&self.st, elapsed) == 100
            || elapsed >= 60.
            || crate::studio::pressure(now).0
        {
            m.waiting = false;
            self.m.set("pause", &Value::Flag(false));
            return true;
        }
        prev != m.percent
    }
    fn drag_readahead(&mut self, drag: bool) {
        if self.hdd && drag != self.reduced_read {
            self.reduced_read = drag;
            self.m.set(
                "file-local-options/demuxer-readahead-secs",
                &Value::Str(drive::ahead(&self.audio_cfg, true, drag).into()),
            );
        }
    }
    pub fn begin_drag(&mut self) {
        if self.ready && self.st.dur > 0. {
            let start_playing = self.cancel_preload();
            if !self.scrubbing {
                self.drag_readahead(true);
            }
            self.quick.clear();
            self.cold.reset();
            self.scrubbing = true;
            self.drag_focus = None;
            self.resume_after_drag = start_playing || !self.st.pause && !self.st.eof;
            self.drag_job = None;
            self.last_jump = None;
            if self.resume_after_drag {
                self.m.set("pause", &Value::Flag(true));
            }
        }
    }
    pub fn dragging_preview(&self) -> bool {
        self.scrubbing && self.last_jump.is_none()
    }
    pub fn drag_target(&self) -> Option<f64> {
        if self.shuttle.is_some() {
            return self.shuttle;
        }
        self.quick
            .frame()
            .map(|v| v.0)
            .or_else(|| self.last_jump.map(|(_, t)| t))
    }
    pub fn scrub(&mut self, t: f64, fine: bool) {
        if !self.scrubbing {
            return;
        }
        let target = self.st.snap(t);
        let now = Instant::now();
        let (prev, changed) = *self.drag_focus.get_or_insert((target, now));
        if prev != target {
            self.drag_focus = Some((target, now));
        }
        if fine {
            self.quick.clear();
        } else if self.quick.follow(target, now) {
            // A warm frame is immediately visible. Remember any decoder work
            // still in flight, so the next miss cannot interrupt it repeatedly.
            if self.settled() {
                self.drag_job = None;
            }
            self.cold.reset();
            self.last_jump = None;
            return;
        }
        if self.use_proxy && self.studio.ready() {
            self.last_jump = Some((now, target));
            self.drag_job = None;
            self.cold.reset();
            return;
        }
        // A moving playhead can cross hundreds of dependent frames per tick.
        // Seek directly to a decoder entry point until it rests. Never reuse
        // the preview as the release frame, or queue work behind a busy seek.
        if !fine
            && self.shuttle.is_none()
            && self.fast_drag()
            && (prev != target || now.duration_since(changed) < SCRUB_REST)
            && let Some(key) = self.video_rate.drag_point(target)
        {
            if self.quick.show_sync(key) {
                self.cold.reset();
                self.last_jump = None;
                return;
            }
            if self.settled() && self.drag_job != Some(DragJob::Exact(key)) {
                self.quick.clear();
                self.cold.reset();
                self.last_jump = Some((now, key));
                self.drag_seek(key);
            }
            return;
        }
        // Containers without a usable sync-sample index can otherwise force
        // an entire GOP decode at every pointer update. Keep fine movements
        // and the final resting position on exact source frames.
        if self.hdd
            && !fine
            && self.shuttle.is_none()
            && self.fast_drag()
            && prev != target
            && (prev - target).abs() >= 1.
            && matches!(self.st.codec.as_str(), "h264" | "hevc" | "av1" | "vp9")
        {
            if self.settled() {
                self.quick.clear();
                self.cold.reset();
                self.last_jump = Some((now, target));
                self.submit_seek(target, "absolute+keyframes");
                self.drag_job = self.await_frame.map(|_| DragJob::Coarse);
            }
            return;
        }
        if self.drag_job == Some(DragJob::Coarse)
            && !fine
            && prev == target
            && now.duration_since(changed) < SCRUB_REST
        {
            return;
        }
        if self.drag_job != Some(DragJob::Coarse)
            && self.last_jump.is_some_and(|(_, prev)| prev == target)
        {
            self.cold.reset();
            return;
        }
        let busy = match self.drag_job {
            Some(DragJob::Coarse) => !self.settled(),
            Some(DragJob::Exact(at)) if !self.settled() => {
                if at == target {
                    self.last_jump = Some((now, target));
                    self.cold.reset();
                    return;
                }
                true
            }
            Some(DragJob::Step(at)) => {
                !self.st.at_frame(at)
                    && self.last_jump.is_some_and(|(last, _)| {
                        now.duration_since(last) < Duration::from_millis(95)
                    })
            }
            _ => false,
        };
        // A cached target still visible here has already spent REST under
        // the pointer. Do not impose a second 90 ms wait on the handoff.
        if !self.quick.visible() && !self.cold.ready(target, now, busy) {
            return;
        }
        self.last_jump = Some((now, target));
        self.drag_seek(target);
    }
    pub fn drag_seek(&mut self, target: f64) {
        if !self.quick.visible()
            && self.settled()
            && self.st.paused_video()
            && ((target - self.st.time()) * self.st.fps - 1.).abs() < 0.05
        {
            self.m.command(61, &["frame-step"]);
            self.drag_job = Some(DragJob::Step(target));
        } else {
            self.seek(target);
            self.drag_job = self.await_frame.map(|_| DragJob::Exact(target));
        }
    }
    pub fn release_at(&mut self, target: f64) {
        let reuse = reusable(self.drag_job.take(), target, &self.st, self.settled());
        if !reuse {
            self.seek(target);
        }
    }
    pub fn finish_drag(&mut self, t: Option<f64>) {
        if !self.scrubbing {
            return;
        }
        self.cold.reset();
        self.shuttle = None;
        self.scrubbing = false;
        // Restore before the final seek wakes the demuxer. Updating the
        // option after a paused seek can leave its reader asleep at 100 ms.
        self.drag_readahead(false);
        self.quick.keep_at(t.map(|t| self.st.snap(t)));
        if let Some(t) = t {
            let target = self.st.snap(t);
            self.quick.prime_keys();
            self.last_jump = Some((Instant::now(), target));
            self.release_at(target);
        }
        self.drag_job = None;
        if self.resume_after_drag {
            self.m.set("pause", &Value::Flag(false));
        }
    }
    pub fn step(&mut self, back: bool) {
        self.cancel_preload();
        self.drag_job = None;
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
    pub fn fast_drag(&self) -> bool {
        (self.st.w > 2560 || self.st.dur > 300.)
            && self.audio_cfg.flag(crate::prefs::quick_mp4)
            && self.audio_cfg[crate::prefs::workload] != 2
    }
    pub(crate) fn pending_jump(&self) -> Option<f64> {
        self.jump_target
    }
    pub fn jump(&mut self, seconds: f64, preview: bool) {
        if !self.ready || self.single_image() || self.scrubbing {
            return;
        }
        if self.st.dur <= 0. {
            self.m
                .command(1, &["seek", &seconds.to_string(), "relative+exact"]);
            return;
        }
        // Rapid presses are relative to the requested frame, even if mpv's
        // time-pos still describes the previous GOP.
        let base = self.jump_target.unwrap_or(self.st.time());
        // Only moving drag previews may use sync samples. Snapping a tap to
        // a long GOP can replay the same few frames on every press.
        let target = self.st.snap(base + seconds);
        if target == base {
            return;
        }
        self.quick.clear();
        self.quick.prime_keys();
        self.seek(target);
        if !self.settled() {
            self.jump_target = Some(target);
            if preview {
                self.quick.follow(target, Instant::now());
            }
        }
    }
    pub fn seek(&mut self, t: f64) {
        self.submit_seek(t, "absolute+exact");
    }
    fn submit_seek(&mut self, t: f64, precision: &str) {
        self.cancel_preload();
        self.reset_movie_reader();
        self.jump_target = None;
        self.drag_job = None;
        if self.ready {
            self.seek_id = request_id(SEEK_BASE, self.seek_id + 1);
            self.seek_start = Some(Instant::now());
            self.await_frame = self.seek_start;
            self.acknowledged = false;
            self.deferred_step = None;
            if !self.m.enqueue(
                self.seek_id,
                &[
                    "seek",
                    &t.clamp(0., self.st.dur.max(0.)).to_string(),
                    precision,
                ],
            ) {
                self.await_frame = None;
                self.seek_start = None;
                self.notice = Some("定位请求未提交".into());
            }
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
        self.st.background(self.back).apply(&self.m);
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
    fn batch(&self, paths: Vec<PathBuf>) -> PlayQueue {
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
    }
    pub fn enqueue(&mut self, paths: Vec<PathBuf>) -> usize {
        let batch = self.batch(paths);
        let added = self.queue.append(batch);
        if added > 0 && !self.ready && !self.loading && !self.notes.dirty() {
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
            self.batch(paths)
        };
        if q.is_empty() {
            self.notice = Some("未找到可播放的媒体文件".into());
            return;
        }
        self.queue_revision = self.queue_revision.wrapping_add(1);
        self.queue = q;
        self.pending_sub = subs;
        self.start(0);
        self.siblings = None;
        let mode = self.audio_cfg[crate::prefs::grouping];
        if mode > 0
            && self.queue.len() == 1
            && let Some(p) = self.queue.current().filter(|p| crate::library::video(p))
        {
            self.siblings = Some(crate::library::siblings(p.to_owned(), mode));
        }
    }
    pub fn single_image(&self) -> bool {
        self.photos.is_some() || self.seq.as_ref().is_some_and(|q| q.files.len() == 1)
    }
    pub fn browsing_photos(&self) -> bool {
        self.photos.is_some()
    }
    pub fn photo_position(&self) -> Option<(usize, usize)> {
        self.photos.as_ref()?.position()
    }
    pub fn photo_pending(&self) -> bool {
        self.photos.as_ref().is_some_and(|q| q.pending())
    }
    pub fn browse_photo(&mut self, next: bool) {
        if self.photos.as_ref().is_none_or(|f| f.expired()) {
            let Some(q) = self.seq.as_ref().filter(|q| q.files.len() == 1) else {
                return;
            };
            self.photos = Some(crate::sequence::PhotoFolder::new(q.files[0].clone()));
        }
        self.photos.as_mut().unwrap().step(next);
    }
    fn advance_photo(&mut self) -> bool {
        let Some(folder) = self.photos.as_mut() else {
            return false;
        };
        let path = match folder.poll() {
            Ok(None) => return false,
            Ok(Some(p)) => p,
            Err(msg) => {
                if folder.position().is_none() {
                    self.photos = None;
                }
                self.notice = Some(msg.into());
                return true;
            }
        };
        // Preserve an explicitly assembled playlist. Only append a visited
        // neighbor if it isn't already there, never replace an unrelated item.
        let index = if self.queue.len() == 1 {
            self.queue = PlayQueue::single(path);
            self.queue_revision = self.queue_revision.wrapping_add(1);
            0
        } else if let Some(i) = self
            .queue
            .items()
            .iter()
            .position(|p| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
        {
            i
        } else {
            self.queue.append(PlayQueue::single(path));
            self.queue_revision = self.queue_revision.wrapping_add(1);
            self.queue.len() - 1
        };
        // A later colour or rate change must reopen this exact still, even
        // when it belongs to a numbered sequence in the same folder.
        self.image_mode = 1;
        self.start_item(index);
        true
    }
    pub fn restart_images(&mut self, mode: u8) {
        if self.loading && self.scan.is_none() {
            // Coalesce preference changes while mpv finishes loading. A
            // pending explicit open always takes priority over this reload.
            self.pending.get_or_insert(Pending::ReloadImages);
            return;
        }
        self.photos = None;
        self.image_mode = mode;
        self.start_item(self.queue.cursor())
    }
    pub fn start(&mut self, index: usize) {
        self.image_mode = 0;
        self.photos = None;
        self.start_item(index);
    }
    fn start_item(&mut self, index: usize) {
        if index >= self.queue.len() {
            return;
        }
        if self.loading && self.scan.is_none() {
            self.pending = Some(Pending::Open(index));
            return;
        }
        self.pending = None;
        self.scan = None;
        self.ts_retry = false;
        self.ts_resume = None;
        self.siblings = None;
        self.clear_sequence();
        self.queue.select(index);
        self.generation += 1;
        self.quick = Default::default();
        self.seek_threads = false;
        self.hdd = false;
        self.clear_movie();
        self.st.cache_end = 0.;
        self.st.buffer = None;
        self.reduced_read = false;
        self.drag_job = None;
        self.seek_id = request_id(SEEK_BASE, self.seek_id + 1);
        self.jump_target = None;
        self.await_frame = None;
        self.deferred_step = None;
        self.acknowledged = false;
        self.cold.reset();
        self.shuttle = None;
        self.scrubbing = false;
        self.last_jump = None;
        self.seek_start = None;
        self.st.seeking = false;
        self.st.rates = [0.; 2];
        self.video_rate = Default::default();
        self.monitor.reset_source(&self.m);
        self.scopes.reset();
        self.health = Default::default();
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
        // A live hwdec switch discards the reference frames of a paused long GOP.
        // mpv restores the previous file-local option before the next load.
        if crate::sequence::image(path) {
            self.m.set(
                "pause",
                &Value::Flag(self.photos.is_some() || self.pause_on_start),
            );
            // Keep the embedded output alive across the stop/index/load gap,
            // including when the first file came from Explorer. The tray
            // lifecycle still releases the renderer after idle.
            self.m.set("force-window", &Value::Str("yes".into()));
            // Keep the paused VO and its last image alive until loadfile
            // replaces it. Stopping here visibly clears the swapchain.
            if self.photos.is_none() {
                self.m.command(1, &["stop"]);
            }
            let mut cfg = self.audio_cfg;
            // Arrow navigation opens exactly the selected file. Direct opens
            // and normal playlist selections still use sequence detection.
            if self.photos.is_some() {
                cfg[crate::prefs::img_detect] = 0;
            }
            self.scan = Some(crate::sequence::scan(
                path.to_owned(),
                cfg,
                if self.photos.is_some() {
                    1
                } else {
                    self.image_mode
                },
            ));
            return;
        }
        self.seek_threads = self.audio_cfg[crate::prefs::workload] <= 1
            && !crate::studio::pressure(Instant::now()).0
            && video_rate::threaded_seek(path);
        self.hdd = drive::enabled(path, &self.audio_cfg);
        self.mov = drive::prepare(path, &self.audio_cfg, self.hdd);
        if let Some(m) = &mut self.mov {
            m.waiting = !self.pause_on_start && !m.pace.automatic;
            m.pace.applied = self.requested_rate;
            if m.pace.automatic {
                m.pace
                    .start(&self.m, self.audio_cfg, &self.layout, self.requested_rate);
            }
        }
        self.m.set(
            "pause",
            &Value::Flag(self.pause_on_start || self.mov.as_ref().is_some_and(|m| m.waiting)),
        );
        let ahead = if self.mov.is_some() && self.audio_cfg[crate::prefs::prefetch] == 0 {
            "12"
        } else {
            drive::ahead(&self.audio_cfg, self.hdd, false)
        };
        engine::load_buffered(
            &self.m,
            path,
            101,
            self.software || self.seek_threads,
            Some((ahead, self.hdd)),
            self.mov.as_ref().map(|m| m.plan),
        );
    }
    pub fn stop(&mut self) {
        self.hdd = false;
        self.clear_movie();
        self.reduced_read = false;
        self.warm_frames.clear();
        self.photos = None;
        self.ts_retry = false;
        self.ts_resume = None;
        self.siblings = None;
        self.clear_sequence();
        self.scan = None;
        self.m.command(1, &["stop"]);
        self.pending = None;
        self.pending_sub.clear();
        self.generation += 1;
        self.quick = Default::default();
        self.drag_job = None;
        self.seek_id = request_id(SEEK_BASE, self.seek_id + 1);
        self.jump_target = None;
        self.await_frame = None;
        self.deferred_step = None;
        self.acknowledged = false;
        self.title.clear();
        self.video_rate = Default::default();
        self.notes.reset();
        self.error.clear();
        self.cold.reset();
        self.shuttle = None;
        self.scrubbing = false;
        self.loading = false;
        self.ready = false;
        self.st.pos = 0.;
        self.st.dur = 0.;
        self.last_jump = None;
        self.seek_start = None;
        self.st.seeking = false;
    }
    pub fn toggle(&mut self) {
        if self.cancel_preload() {
            if let Some(m) = &mut self.mov
                && !self.audio_cfg.flag(crate::prefs::bitstream)
            {
                m.pace
                    .start(&self.m, self.audio_cfg, &self.layout, self.requested_rate);
            }
            self.m.set("pause", &Value::Flag(false));
            return;
        }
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
    pub fn retry_ts(&mut self) {
        if self.loading {
            return;
        }
        if let Some(p) = self.queue.current().filter(|p| engine::transport(p)) {
            let mut opts = String::from(
                "hwdec=no,demuxer=lavf,demuxer-lavf-format=mpegts,demuxer-lavf-probesize=33554432,demuxer-lavf-analyzeduration=20,demuxer-lavf-o=scan_all_pmts=yes",
            );
            // Only a manual rescan of a loaded, seekable clip has a reliable
            // position and program. A failing open always gets a fresh probe.
            if self.ready {
                if self.st.dur.is_finite() && self.st.pos > 0. && self.st.pos < self.st.dur {
                    self.ts_resume = Some(self.st.pos);
                }
                if self.st.editions.len() > 1 && self.st.edition < self.st.editions.len() {
                    opts.push_str(&format!(",edition={}", self.st.edition));
                }
            }
            self.ts_retry = true;
            self.loading = true;
            self.ready = false;
            self.notice = Some("TS 兼容模式 · 软件解码并重新扫描节目".into());
            self.m.command(
                101,
                &["loadfile", &p.to_string_lossy(), "replace", "-1", &opts],
            );
        }
    }
    pub fn photo_error(&mut self, error: String) {
        if self.photos.as_mut().is_some_and(|f| f.skip_broken()) {
            self.notice = Some("已跳过无法解码的图片".into());
        } else {
            self.error = error
        }
    }
    fn load_error(&mut self, error: String) {
        self.loading = false;
        self.ready = false;
        if !self.ts_retry
            && self.pending.is_none()
            && self.queue.current().is_some_and(engine::transport)
        {
            self.retry_ts();
        } else {
            self.pending_sub.clear();
            self.photo_error(error);
        }
    }
    pub fn poll(&mut self) -> bool {
        self.fade_tick();
        let mut changed = self.sequence_poll();
        if let Some(rx) = &self.siblings
            && let Ok(q) = rx.try_recv()
        {
            self.siblings = None;
            if self.queue.len() == 1 && q.len() > 1 && q.current() == self.queue.current() {
                self.queue_revision = self.queue_revision.wrapping_add(1);
                self.queue = q;
                changed = true;
            }
        }
        while let Some(e) = self.m.next_event() {
            changed = true;
            match e {
                Event::CommandReply {
                    id: 612, result, ..
                } => {
                    self.st.clipboard = crate::inspect::Pixels::read(result);
                    if self.st.clipboard.is_none() {
                        self.notice = Some("无法复制该帧".into());
                    }
                }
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
                                self.device(name, true);
                            }
                        }
                        44 => {
                            let layout = value.string().unwrap_or_default();
                            let graph = self.audio_cfg.playback_filters(
                                layout,
                                self.effective_rate(),
                                self.pacing(),
                            );
                            if graph != self.audio_filters(self.audio_cfg) {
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
                    if id == 11 {
                        // MPEG-4 ASP with reordered B pictures may require an
                        // earlier I-frame than the indexed seek point.
                        self.m.set(
                            "hr-seek-demuxer-offset",
                            &Value::Double(if self.st.codec == "mpeg4" { 0.5 } else { 0. }),
                        );
                    }

                    if self.ready && alpha != self.st.has_alpha() {
                        self.apply_background();
                    }
                }
                Event::CommandReply { id, error, .. } if id == self.seek_id => {
                    if let Some(reason) = error {
                        self.await_frame = None;
                        self.deferred_step = None;
                        self.drag_job = None;
                        self.seek_start = None;
                        self.acknowledged = false;
                        self.notice = Some(format!("定位失败 · {reason}"));
                    } else {
                        self.acknowledged = true;
                    }
                }
                Event::PlaybackRestart => {
                    if self.queue.current().is_some_and(engine::transport) {
                        for id in [14usize, 18, 46, 47] {
                            self.m.get(id as u64, OBS[id].0, OBS[id].1);
                        }
                    }
                    if self.acknowledged {
                        if let Some(at) = self.seek_start.take() {
                            #[cfg(test)]
                            {
                                self.completed_seeks += 1;
                            }
                            self.health.seeked(at.elapsed().as_millis());
                        }
                        self.await_frame = None;
                        self.acknowledged = false;
                    }
                }
                Event::FileLoaded if self.loading => {
                    // A consecutive clip can have exactly the same timecode tag.
                    for i in [14, 18, 30] {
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
                    self.load_error(format!("无法播放 · {}", error.unwrap_or_default()));
                }
                Event::CommandReply {
                    id: 101,
                    error: Some(e),
                    ..
                } => {
                    self.load_error(format!("无法打开 · {e}"));
                }
                Event::CommandReply { error: Some(e), .. } => {
                    self.notice = Some(format!("操作失败 · {e}"))
                }
                Event::Log { prefix, text, .. } => eprintln!("{prefix}: {text}"),
                Event::QueueOverflow => {
                    self.drag_job = None;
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
            self.drag_job = None;
            self.acknowledged = false;
            self.seek_start = None;
        }
        if self.settled() {
            self.jump_target = None;
        }
        // Restart can precede the new duration notification. Do not
        // clamp the saved position against an intermediate zero duration.
        if self.ready
            && self.settled()
            && self.st.dur > 0.
            && !self.st.seeking
            && let Some(pos) = self.ts_resume.take()
        {
            self.seek(pos);
        }
        // Also restore the normal budget after a cancelled drag.
        if self.reduced_read && !self.scrubbing && self.settled() && !self.st.seeking {
            self.drag_readahead(false);
        }
        if self.await_frame.is_none()
            && let Some(back) = self.deferred_step.take()
        {
            self.step(back);
        }
        if !self.loading {
            if let Some(next) = self.pending.take() {
                match next {
                    Pending::Open(n) => self.start(n),
                    Pending::ReloadImages if self.ready && !self.settled() => {
                        self.pending = Some(next)
                    }
                    Pending::ReloadImages => self.reload_sequence(),
                }
            } else if self.photo_pending() {
                changed |= self.advance_photo();
            } else if self.ready
                && !self.single_image()
                && !self.scrubbing
                && self.st.eof
                && self.continue_playing
                && !self.repeat
                && !self.notes.dirty()
                && self.queue.next_path().is_some()
            {
                self.start(self.queue.cursor() + 1);
            }
        }
        if self.ready {
            changed |= self.preload_tick();
            changed |= self.health.sample(
                &self.st,
                !self.st.pause && self.settled() && !self.scrubbing,
            );
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn slow_motion_respects_pitch_passthrough_and_effects() {
        use crate::prefs::*;
        let mut cfg = Prefs::default();
        cfg[limit] = 1;
        let normal = cfg.filters("stereo");
        let auto_chain = cfg.playback_filters("stereo", 1., true);
        for rate in [0.04, 0.2, 0.25, 0.5, 0.7] {
            let graph = cfg.playback_filters("stereo", rate, false);
            assert_eq!(graph, auto_chain);
            assert!(graph.starts_with(&normal));
            assert_eq!(graph.matches("scaletempo2").count(), 1);
        }
        for rate in [0.75, 1., 1.5, 4.] {
            assert_eq!(cfg.playback_filters("stereo", rate, false), normal);
            assert_eq!(cfg.playback_filters("stereo", rate, true), auto_chain);
        }
        cfg[pitch] = 0;
        assert_eq!(cfg.playback_filters("stereo", 0.2, true), normal);
        cfg[pitch] = 1;
        cfg[bitstream] = 1;
        assert!(cfg.playback_filters("5.1", 0.2, true).is_empty());
    }

    #[test]
    #[ignore = "requires the bundled libmpv, writes PCM to a temporary file"]
    fn slow_playback_pcm_is_continuous_and_in_tune() {
        for rate in [0.04, 0.06, 0.12, 0.2, 0.5] {
            let path =
                std::env::temp_dir().join(format!("pv-tempo-{}-{rate}.pcm", std::process::id()));
            let core = Mpv::new(
                api().unwrap(),
                &[
                    ("config", "no"),
                    ("video", "no"),
                    ("ao", "pcm"),
                    ("ao-pcm-waveheader", "no"),
                    ("ao-pcm-file", path.to_str().unwrap()),
                    ("audio-format", "s16"),
                    ("audio-channels", "stereo"),
                    ("audio-samplerate", "48000"),
                ],
            )
            .unwrap();
            let mut session = Session::new(core);
            let mut cfg = crate::prefs::Prefs::default();
            cfg[crate::prefs::limit] = usize::from(rate == 0.5);
            session.configure_audio(cfg, Some(rate));
            let input = path.with_extension("wav");
            let mut wav = Vec::from(&b"RIFF"[..]);
            wav.extend((36u32 + 144000 * 2).to_le_bytes());
            wav.extend(b"WAVEfmt ");
            wav.extend(16u32.to_le_bytes());
            wav.extend([1, 0, 1, 0]);
            wav.extend(48000u32.to_le_bytes());
            wav.extend(96000u32.to_le_bytes());
            wav.extend([2, 0, 16, 0]);
            wav.extend(b"data");
            wav.extend((144000u32 * 2).to_le_bytes());
            for i in 0..144000 {
                let phase = i as f64 * std::f64::consts::TAU * 223. / 48000.;
                wav.extend(((phase.sin() * 16000.) as i16).to_le_bytes());
            }
            std::fs::write(&input, wav).unwrap();
            session
                .m
                .command(501, &["loadfile", input.to_str().unwrap()]);
            let start = Instant::now();
            loop {
                if let Some(Event::EndFile { error, .. }) = session.m.next_event() {
                    assert_eq!(error, None);
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(12));
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(session.m.setting_errors(), 0);
            drop(session);
            std::fs::remove_file(input).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            std::fs::remove_file(&path).unwrap();
            let audio: Vec<_> = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| i16::from_le_bytes([p[0], p[1]]))
                .collect();
            // EOF truncation occurs in the input domain. At extreme slow
            // motion allow at most one 12 ms input window, keeping the
            // original output bound at ordinary playback speeds.
            let delta = (audio.len() as f64 / 48000. - 3. / rate).abs();
            eprintln!(
                "{rate}x EOF deviation {:.2} ms source / {:.2} ms output",
                delta * rate * 1000.,
                delta * 1000.
            );
            assert!(
                delta < (0.012 / rate).max(0.12),
                "{rate}x {} samples",
                audio.len()
            );
            let middle = &audio[4800..audio.len() - 4800];
            let gaps = middle
                .as_chunks::<960>()
                .0
                .iter()
                .filter(|block| block.iter().all(|v| v.unsigned_abs() < 128))
                .count();
            let hz = middle.windows(2).filter(|p| p[0] <= 0 && p[1] > 0).count() as f64 * 48000.
                / middle.len() as f64;
            eprintln!(
                "{rate}x {} samples, {gaps} silent 20ms blocks, {hz:.2} Hz",
                audio.len()
            );
            assert_eq!(gaps, 0);
            assert!((hz - 223.).abs() < 1.);
        }
    }

    #[test]
    fn nonfinite_metadata_cannot_poison_scrubbing() {
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut st = Status {
                dur: 5.,
                fps: bad,
                ..Default::default()
            };
            assert!(st.clamp(3.).is_finite());
            for id in [0, 1, 10] {
                st.update(id, Value::Double(bad));
            }
            assert_eq!((st.pos, st.dur, st.fps), (0., 0., 0.));
            assert_eq!(st.snap(bad), 0.);
            st.update(1, Value::Double(5.));
            st.update(10, Value::Double(60.));
            assert_eq!(st.snap(bad), 0.);
            assert_eq!(st.snap(5.), 299. / 60.);
        }
    }
    proptest! {
        #[test]
        fn reply_ids_are_disjoint(serial in any::<u64>(),other in any::<u64>()) {
            let seek=request_id(SEEK_BASE,serial);
            let probe=request_id(PROBE_BASE,other);
            prop_assert!(crate::scopes::REPLY<seek && seek<probe && probe<crate::displays::DELTA);
            prop_assert_ne!(seek,request_id(SEEK_BASE,seek+1));
        }

        #[test]
        fn release_never_reuses_a_different_frame(index in 1u32..1_000_000, rate in 1u32..241, delta in -5i32..6, ready in any::<bool>()) {
            let fps=rate as f64;
            let target=index as f64/fps;
            let pos=target+delta as f64/fps;
            let st=Status{fps,w:1920,pause:true,pos,..Default::default()};
            for other in [None,Some(DragJob::Step(target)),Some(DragJob::Exact(target-1./fps))] {
                prop_assert!(!reusable(other,target,&st,ready));
            }
            let job=Some(DragJob::Exact(target));
            prop_assert_eq!(reusable(job,target,&st,true),delta==0);
            prop_assert!(reusable(job,target,&st,false));
        }

        #[test]
        fn uncertain_landing_requires_exact_seek(fps in 1u32..241, index in 0u32..10_000_000) {
            let at=index as f64/fps as f64;
            for (pause,eof,seeking,w) in [(false,false,false,1920),(true,true,false,1920),(true,false,true,1920),(true,false,false,0)] {
                let st=Status{fps:fps as f64,pos:at,w,pause,eof,seeking,..Default::default()};
                prop_assert!(!reusable(Some(DragJob::Exact(at)),at,&st,true));
            }
        }

        #[test]
        fn source_origin_does_not_leak_into_elapsed_time(origin in 1u64..2_000_000,f in 0u64..50000) {
            let base=Timeline::new(24.,"").unwrap();
            let st=Status{fps:24.,dur:3600.,tc:base.format(base.seconds(origin)),..Default::default()};
            let time=base.seconds(f);
            prop_assert_eq!(st.label(2,time),base.format(time));
            prop_assert_eq!(st.label(1,time),base.format(base.seconds(f+origin)));
        }

        #[test]
        fn opaque_borders_ignore_transparency_controls(
            pix in prop::sample::select(vec!["d3d11","nv12","p010","yuv420p","yuv422p10le","bgr0"]),
            initial in 0usize..4,repeat in 1usize..10) {
            let mut s=Status{pix:pix.into(),..Default::default()};
            for i in initial..initial+repeat{
                let back=Backdrop::ALL[i%4];
                prop_assert_eq!(s.background(back),Backdrop::Black);
                s.update(17,Value::Str("premul".into()));
                prop_assert_eq!(s.background(back),back);
                s.update(17,Value::None);
            }
        }
        #[test]
        fn bitrate_recovers_after_a_missing_sample(k in 0usize..2, mbps in 1u32..1000) {
            let mut st=Status{dur:8., bytes:mbps as i64*1_000_000,..Default::default()};
            st.update(40+k as u64,Value::Double(mbps as f64*1e6));
            prop_assert_eq!(st.bitrate(k),st.bitrate(2));
            st.update(40+k as u64,Value::None);
            prop_assert_eq!(st.bitrate(k),"—");
        }
    }
}
