use lumaplayer::{
    app::{
        media_ext::is_subtitle,
        play_queue::{PlayQueue, media_files_in_folder},
    },
    engine::{self, Backdrop},
    mpv::{EndReason, Event, Mpv, Value, sys::*},
};
use std::path::PathBuf;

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
];
#[derive(Default)]
pub struct Status {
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
}
impl Status {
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
            _ => {}
        }
    }
}
pub struct Session {
    pub m: Mpv,
    pub st: Status,
    pub queue: PlayQueue,
    pub back: Backdrop,
    pub repeat: bool,
    pub ready: bool,
    pub loading: bool,
    pub error: String,
    pub title: String,
    pending: Option<usize>,
    pending_sub: Vec<PathBuf>,
    pub notice: Option<String>,
}
impl Session {
    pub fn new(m: Mpv) -> Self {
        for (i, (key, kind)) in OBS.iter().enumerate() {
            m.observe(i as u64, key, *kind)
        }
        Self {
            m,
            st: Status {
                vol: 75.,
                rate: 1.,
                ..Default::default()
            },
            queue: PlayQueue::from_paths([]),
            back: Backdrop::Tiles,
            repeat: false,
            ready: false,
            loading: false,
            error: String::new(),
            title: String::new(),
            pending: None,
            pending_sub: vec![],
            notice: None,
        }
    }
    pub fn volume(&self, n: f64) {
        self.m.set("volume", &Value::Double(n.clamp(0., 100.)));
        self.m.set("mute", &Value::Flag(false));
    }
    pub fn seek(&self, t: f64) {
        if self.ready {
            self.m.command(
                1,
                &[
                    "seek",
                    &t.clamp(0., self.st.dur.max(0.)).to_string(),
                    "absolute+exact",
                ],
            );
        }
    }
    pub fn backdrop(&mut self, b: Backdrop) {
        self.back = b;
        b.apply(&self.m);
        if self.ready {
            self.notice = Some(if self.st.has_alpha() {
                format!("透明背景 · {}", b.label())
            } else {
                format!("{} · 当前画面未检测到 Alpha", b.label())
            });
        }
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
            PlayQueue::from_paths(paths.into_iter().flat_map(|p| {
                if p.is_dir() {
                    media_files_in_folder(&p)
                } else {
                    vec![p]
                }
            }))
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
        if self.loading {
            self.pending = Some(index);
            return;
        }
        self.queue.select(index);
        self.loading = true;
        self.ready = false;
        self.st.eof = false;
        self.st.pos = 0.;
        self.st.dur = 0.;
        self.error.clear();
        let path = self.queue.current().unwrap();
        self.title = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.m.set("ab-loop-a", &Value::Str("no".into()));
        self.m.set("ab-loop-b", &Value::Str("no".into()));
        self.m.set("pause", &Value::Flag(false));
        engine::load(&self.m, path, 101);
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
        let mut changed = false;
        while let Some(e) = self.m.next_event() {
            changed = true;
            match e {
                Event::Property { id, value } => self.st.update(id, value),
                Event::FileLoaded => {
                    self.ready = true;
                    self.loading = false;
                    self.error.clear();
                    self.back.apply(&self.m);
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
        if !self.loading {
            if let Some(n) = self.pending.take() {
                self.start(n)
            } else if self.ready && self.st.eof && !self.repeat && self.queue.next_path().is_some()
            {
                self.start(self.queue.cursor() + 1);
            }
        }
        changed
    }
}
