//! Local review helpers. Reports never modify the source or authored notes.
use super::*;
use std::{
    io::{self, Read},
    os::windows::process::CommandExt,
    sync::mpsc::{self, Receiver, Sender},
};
pub(crate) type Issue = (f64, &'static str);
enum Event {
    Started(usize),
    Progress(f64, Option<f64>),
    Found(Issue),
    Done(&'static str),
}
#[derive(Default)]
struct FileResult {
    path: PathBuf,
    status: &'static str,
    count: usize,
}
struct Finding {
    file: usize,
    issue: Issue,
    checked: bool,
}
#[derive(Default)]
pub struct Quality {
    rx: Option<Receiver<Event>>,
    files: Vec<FileResult>,
    findings: Vec<Finding>,
    current: usize,
    completed: usize,
    at: f64,
    fraction: Option<f64>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    defer: Arc<AtomicBool>,
    pending: Option<(u64, PathBuf, f64)>,
    pub offset: usize,
    last_page: usize,
    selected: Option<usize>,
}
impl Drop for Quality {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
impl Quality {
    #[cfg(test)]
    pub fn issue_at(&mut self, path: PathBuf) {
        self.files.push(FileResult {
            path,
            ..Default::default()
        });
        self.findings.push(Finding {
            file: self.files.len() - 1,
            issue: (0.5, "闪变"),
            checked: false,
        });
    }
    pub fn running(&self) -> bool {
        self.rx.is_some()
    }
    pub fn has_issues(&self) -> bool {
        !self.findings.is_empty()
    }
    fn next_open(&self, forward: bool) -> Option<usize> {
        let count = self.findings.len();
        let at = self
            .selected
            .unwrap_or(if forward { count.saturating_sub(1) } else { 0 });
        (1..=count)
            .map(|n| {
                if forward {
                    (at + n) % count
                } else {
                    (at + count - n) % count
                }
            })
            .find(|&n| !self.findings[n].checked)
    }
    pub fn scroll(&mut self, up: bool) {
        self.offset = if up {
            self.offset.saturating_sub(3)
        } else {
            (self.offset + 3).min(self.last_page)
        }
    }
    fn start(files: Vec<PathBuf>) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut job = Self::default();
        job.rx = Some(rx);
        job.files = files
            .iter()
            .map(|p| FileResult {
                path: p.clone(),
                status: "待扫描",
                count: 0,
            })
            .collect();
        let gate = Gate {
            stop: job.stop.clone(),
            paused: job.paused.clone(),
            defer: job.defer.clone(),
        };
        std::thread::spawn(move || {
            for (i, path) in files.into_iter().enumerate() {
                if !gate.wait() || tx.send(Event::Started(i)).is_err() {
                    return;
                }
                let status = if !library::video(&path) {
                    "跳过 · 非视频"
                } else if let Some((fps, dur)) = probe(&path) {
                    if scan(path, fps, dur, &tx, &gate).is_ok() {
                        "已完成"
                    } else {
                        "解码失败"
                    }
                } else {
                    "读取失败"
                };
                if gate.stop.load(Ordering::Relaxed) || tx.send(Event::Done(status)).is_err() {
                    return;
                }
            }
        });
        job
    }
    fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.rx = None;
        for f in &mut self.files[self.completed..] {
            f.status = "已取消";
        }
    }
    fn update(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        let mut changed = false;
        for _ in 0..128 {
            match rx.try_recv() {
                Ok(Event::Started(n)) => {
                    self.current = n;
                    self.files[n].status = "扫描中";
                    self.at = 0.;
                    self.fraction = None;
                }
                Ok(Event::Progress(at, p)) => {
                    self.at = at;
                    self.fraction = p;
                }
                Ok(Event::Found(issue)) => {
                    let f = &mut self.files[self.current];
                    f.count += 1;
                    if f.count <= 200 && self.findings.len() < 10000 {
                        self.findings.push(Finding {
                            file: self.current,
                            issue,
                            checked: false,
                        });
                    }
                }
                Ok(Event::Done(status)) => {
                    self.files[self.current].status = status;
                    self.completed += 1;
                    self.fraction = None;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.rx = None;
                    for f in &mut self.files[self.completed..] {
                        f.status = "异常中止";
                    }
                    return true;
                }
            }
            changed = true;
        }
        changed
    }
    fn progress(&self) -> f64 {
        (self.completed as f64 + self.fraction.unwrap_or(0.)) / self.files.len().max(1) as f64
    }
    fn report(&self) -> String {
        let mut report = String::from("\u{feff}素材质检报告\r\n");
        let mut issues = self.findings.iter().peekable();
        for (i, f) in self.files.iter().enumerate() {
            report.push_str(&format!(
                "\r\n{}\r\n{} · {} 处\r\n",
                f.path.display(),
                f.status,
                f.count
            ));
            while let Some(v) = issues.next_if(|v| v.file == i) {
                report.push_str(&format!(
                    "  {:.6} 秒 · {} · {}\r\n",
                    v.issue.0,
                    v.issue.1,
                    if v.checked { "已复核" } else { "待复核" }
                ));
            }
        }
        report
    }
}
struct Gate {
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    defer: Arc<AtomicBool>,
}
impl Gate {
    fn wait(&self) -> bool {
        while !self.stop.load(Ordering::Relaxed) {
            if !self.paused.load(Ordering::Relaxed) && !self.defer.load(Ordering::Relaxed) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        false
    }
}
fn probe(file: &std::path::Path) -> Option<(f64, Option<f64>)> {
    let out = std::process::Command::new(studio::ffmpeg()?.with_file_name("ffprobe.exe"))
        .creation_flags(0x08004000)
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-select_streams",
            "V:0",
            "-show_entries",
            "stream=avg_frame_rate,r_frame_rate:format=duration",
            "-of",
            "default=nw=1",
            "-i",
        ])
        .arg(file)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let field = |key: &str| text.lines().find_map(|l| l.strip_prefix(key));
    let rate = |key: &str| {
        let (a, b) = field(key)?.split_once('/')?;
        let fps = a.parse::<f64>().ok()? / b.parse::<f64>().ok()?;
        (0.1..=240.).contains(&fps).then_some(fps)
    };
    Some((
        rate("avg_frame_rate=").or_else(|| rate("r_frame_rate="))?,
        field("duration=")
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n > 0.),
    ))
}
struct Draft {
    generation: u64,
    frame: u64,
    mark: ink::Mark,
    quick: bool,
    edit: Option<(usize, ink::Mark, usize, ink::Pos)>,
}
impl Pan {
    pub fn deselect(&mut self) {
        self.selection = None;
    }
}

#[derive(Default)]
pub struct Pan {
    pub(super) xy: [f64; 2],
    last: Option<(i32, i32)>,
    left: bool,
    click: bool,
    wheel: i32,
    mark: Option<Draft>,
    selection: Option<(u64, u64, usize)>,
}
pub const ZOOMS: [f64; 6] = [1., 1.25, 1.5, 2., 4., 8.];
fn bounded(value: f64, z: f64) -> f64 {
    let edge = (1. - z.recip()) * 0.5;
    value.clamp(-edge, edge)
}
// offset is measured in units of the currently scaled image (mpv video-pan).
fn zoom_axis(pan: f64, offset: f64, old: f64, new: f64) -> f64 {
    bounded(pan + offset * (old / new - 1.), new)
}
#[derive(Default)]
pub(crate) struct Detector {
    black: bool,
    prev: Option<f64>,
    older: Option<f64>,
}
impl Detector {
    pub(crate) fn push(&mut self, frame: &[u8; 2304], index: u64, fps: f64) -> Option<Issue> {
        let mut sum = 0u32;
        let mut dark = 0usize;
        for &p in frame {
            sum += u32::from(p);
            dark += usize::from(p <= 12);
        }
        let y = sum as f64 / frame.len() as f64;
        let black = dark * 100 >= frame.len() * 98;
        let event = if black && !self.black {
            Some((index as f64 / fps, "黑帧开始"))
        } else if let (Some(a), Some(b)) = (self.older, self.prev)
            && (a - b).abs() > 50.
            && (y - a).abs() < 12.
        {
            Some((index.saturating_sub(1) as f64 / fps, "疑似单帧闪变"))
        } else {
            None
        };
        self.older = self.prev.replace(y);
        self.black = black;
        event
    }
}
fn scan(
    path: PathBuf,
    fps: f64,
    duration: Option<f64>,
    tx: &Sender<Event>,
    gate: &Gate,
) -> io::Result<()> {
    let mut child = studio::command(&path)?
        .args([
            "-map",
            "0:V:0",
            "-an",
            "-sn",
            "-vf",
            &format!("setpts=PTS-STARTPTS,fps={fps:.8},scale=64:36:flags=area,format=gray"),
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .spawn()?;
    let mut stream = child.stdout.take().unwrap();
    let mut frame = [0u8; 2304];
    let mut detector = Detector::default();
    let mut i = 0;
    let mut last = Instant::now();
    while gate.wait() && stream.read_exact(&mut frame).is_ok() {
        let t = i as f64 / fps;
        if i == 0 || last.elapsed() >= Duration::from_millis(100) {
            if tx
                .send(Event::Progress(t, duration.map(|d| (t / d).min(0.999))))
                .is_err()
            {
                break;
            }
            last = Instant::now();
        }
        if let Some(v) = detector.push(&frame, i, fps)
            && tx.send(Event::Found(v)).is_err()
        {
            break;
        }
        i += 1;
    }
    if gate.stop.load(Ordering::Relaxed) {
        let _ = child.kill();
    }
    if !child.wait()?.success() || i == 0 {
        return Err(std::io::Error::other("未能分析视频"));
    }
    Ok(())
}
impl Quality {
    pub fn paint(&mut self, v: &mut View, c: &Canvas, R(x, y, w, h): R) {
        if w < 120 || h < 28 {
            return;
        }
        let running = self.running();
        let paused = self.paused.load(Ordering::Relaxed);
        let controls = if running {
            [
                (PauseQc, if paused { "继续" } else { "暂停" }),
                (CancelQc, "取消"),
                (ExportQc, "导出报告"),
            ]
        } else {
            [
                (ScanQc, "当前素材"),
                (BatchQc, "扫描列表"),
                (ExportQc, "导出报告"),
            ]
        };
        let bw = (w - 24) / 3;
        for (i, (a, label)) in controls.into_iter().enumerate() {
            let r = R(x + 8 + i as i32 * (bw + 4), y, bw, 28);
            c.round(r, 5, c.p.layer);
            let color = if a == ExportQc && self.files.is_empty() {
                c.p.faint
            } else {
                v.button(c, r, a, i == 0)
            };
            c.text(r, label, if bw < 70 { 11 } else { 13 }, color, true);
        }
        if h < 78 {
            return;
        }
        if self.files.is_empty() {
            c.text(
                R(x + 8, y + 42, w - 16, 26),
                "黑帧与单帧闪变检测",
                13,
                c.p.dim,
                true,
            );
            if h > 110 {
                c.text(
                    R(x + 8, y + 68, w - 16, 24),
                    "选择素材或扫描整个播放列表",
                    12,
                    c.p.dim,
                    true,
                );
            }
            return;
        }
        let pct = self.progress();
        let state = if !running {
            if self.completed == self.files.len() {
                "已结束"
            } else {
                "已停止"
            }
        } else if paused {
            "已暂停"
        } else if self.defer.load(Ordering::Relaxed) {
            "优先播放"
        } else {
            "扫描中"
        };
        let label = if running && self.fraction.is_none() {
            format!("{:.1} s", self.at)
        } else {
            format!("{}%", (pct * 100.).floor() as usize)
        };
        c.text(
            R(x + 12, y + 33, w - 94, 26),
            &format!("{state}    {} / {}", self.completed, self.files.len()),
            13,
            c.p.ink,
            false,
        );
        c.mono(R(x + w - 82, y + 33, 78, 26), &label, 13, c.p.accent, true);
        c.round(R(x + 12, y + 62, w - 24, 4), 2, c.p.layer);
        let fill = ((w - 24) as f64 * pct).round() as i32;
        if fill > 0 {
            c.round(R(x + 12, y + 62, fill, 4), 2, c.p.accent);
        }
        if h < 108 {
            return;
        }
        let line = if running {
            self.files[self.current]
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        } else {
            let total: usize = self.files.iter().map(|f| f.count).sum();
            let checked = self.findings.iter().filter(|f| f.checked).count();
            if total > self.findings.len() {
                format!("{} 处候选 · 显示前 {} 处", total, self.findings.len())
            } else {
                format!("{total} 处候选 · {checked} 已复核")
            }
        };
        c.name(R(x + 12, y + 72, w - 24, 24), &line, 12, c.p.dim);
        let n = self.files.len() + self.findings.len();
        let rows = ((h - 102) / 34) as usize;
        self.last_page = n.saturating_sub(rows);
        self.offset = self.offset.min(self.last_page);
        let mut pos = 0;
        let mut issue_id = 0;
        for (file, f) in self.files.iter().enumerate() {
            if pos >= self.offset + rows {
                break;
            }
            let top = |i: usize| y + 102 + 34 * (i.saturating_sub(self.offset) as i32);
            if pos >= self.offset {
                let yy = top(pos);
                c.round(R(x + 8, yy, w - 16, 31), 5, c.p.layer);
                let label = if f.status == "已完成" {
                    format!("{} 处", f.count)
                } else {
                    f.status.to_owned()
                };
                let badge = (c.text_width(&label, 12, false) + 16).min(w / 2);
                c.name(
                    R(x + 15, yy, w - 30 - badge, 31),
                    &f.path.file_name().unwrap_or_default().to_string_lossy(),
                    13,
                    c.p.ink,
                );
                c.text(
                    R(x + w - badge - 10, yy, badge, 31),
                    &label,
                    12,
                    if label.contains("失败") {
                        c.p.danger
                    } else {
                        c.p.dim
                    },
                    true,
                );
            }
            pos += 1;
            while let Some(item) = self.findings.get(issue_id).filter(|v| v.file == file) {
                if pos >= self.offset + rows {
                    break;
                }
                if pos >= self.offset {
                    let yy = top(pos);
                    let col = v.button(
                        c,
                        R(x + 8, yy, w - 66, 31),
                        GoQc(issue_id),
                        self.selected == Some(issue_id),
                    );
                    let ms = (item.issue.0 * 1000.).round() as u64;
                    let tc = format!(
                        "{:02}:{:02}:{:02}.{:03}",
                        ms / 3600000,
                        ms / 60000 % 60,
                        ms / 1000 % 60,
                        ms % 1000
                    );
                    c.mono(
                        R(x + 13, yy, (w - 76).min(103), 31),
                        &tc,
                        12,
                        c.p.accent,
                        false,
                    );
                    if w > 195 {
                        c.text(R(x + 114, yy, w - 174, 31), item.issue.1, 12, col, false);
                    }
                    let r = R(x + w - 57, yy + 2, 48, 27);
                    let ink = v.button(c, r, CheckQc(issue_id), item.checked);
                    c.text(r, if item.checked { "已核" } else { "复核" }, 12, ink, true);
                }
                issue_id += 1;
                pos += 1;
            }
        }
        if n > rows && rows > 0 {
            let l = h - 104;
            let bar = (l * rows as i32 / n as i32).max(12);
            c.pill(
                R(
                    x + w - 5,
                    y + 102 + (l - bar) * self.offset as i32 / self.last_page as i32,
                    3,
                    bar,
                ),
                c.p.faint,
            );
        }
    }
}
impl App {
    pub fn analyze_clip(&mut self, batch: bool) {
        if self.qc.running() {
            return;
        }
        let s = &mut self.session;
        let files = if batch {
            s.queue.items().to_vec()
        } else {
            s.queue
                .current()
                .map(PathBuf::from)
                .into_iter()
                .collect::<Vec<_>>()
        };
        if files.is_empty() || !batch && !library::video(&files[0]) {
            s.notice = Some("请先打开视频文件".into());
            return;
        }
        self.qc = Quality::start(files);
        if self.v.panel != Panel::Quality {
            self.action(QualityPanel);
        }
    }
    pub fn qc_action(&mut self, action: Action) {
        if matches!(action, GoQc(_) | StepQc(_)) {
            self.end_input(true);
        }
        let action = if let StepQc(forward) = action {
            let Some(i) = self.qc.next_open(forward) else {
                self.session.notice = Some("没有待复核的候选".into());
                return;
            };
            if self.v.panel != Panel::Quality {
                self.action(QualityPanel);
            }
            self.qc.offset = i + self.qc.findings[i].file;
            GoQc(i)
        } else {
            action
        };
        let s = &mut self.session;
        match action {
            CancelQc => self.qc.stop(),
            PauseQc => {
                self.qc.paused.fetch_xor(true, Ordering::Relaxed);
            }
            CheckQc(i) => {
                if let Some(v) = self.qc.findings.get_mut(i) {
                    v.checked = !v.checked;
                }
            }
            ExportQc => {
                if let Some(path) = input::file_dialog(self.win, true, "TXT\0*.txt\0", "txt") {
                    if self.qc.files.iter().any(|f| f.path == path)
                        || !path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
                    {
                        s.notice = Some("请另存为 TXT 文件".into());
                    } else {
                        s.notice = Some(
                            if std::fs::write(path, self.qc.report()).is_ok() {
                                "质检报告已导出"
                            } else {
                                "写入失败，请检查目录权限"
                            }
                            .into(),
                        );
                    }
                }
            }
            GoQc(i) => {
                let Some(item) = self.qc.findings.get(i) else {
                    return;
                };
                let path = self.qc.files[item.file].path.clone();
                let Some(n) = s.queue.items().iter().position(|p| *p == path) else {
                    s.notice = Some("此素材已移出列表".into());
                    return;
                };
                if s.loading || s.scrubbing {
                    s.notice = Some("请等画面定位完成".into());
                    return;
                }
                if n != s.queue.cursor() || !s.ready {
                    if n != s.queue.cursor() && s.notes.dirty() {
                        s.notice = Some("请先保存当前批注".into());
                        return;
                    }
                    s.start(n);
                }
                self.qc.selected = Some(i);
                self.qc.pending = Some((s.generation, path, item.issue.0));
            }
            _ => {}
        }
    }
    pub fn qc_tick(&mut self) -> bool {
        let s = &mut self.session;
        if let Some(img) = s.st.clipboard.take() {
            s.notice = Some(
                if copy(
                    self.win,
                    img,
                    self.v
                        .review
                        .copy
                        .take()
                        .filter(|(id, _)| *id == s.generation)
                        .map(|(_, m)| m),
                ) {
                    "当前帧已复制"
                } else {
                    "剪贴板正忙，复制失败"
                }
                .into(),
            );
        }
        if let Some((generation, path, t)) = self.qc.pending.take()
            && s.generation == generation
            && s.queue.current() == Some(path.as_path())
        {
            if s.ready {
                s.m.set("pause", &Value::Flag(true));
                s.seek(t);
            } else if s.loading {
                self.qc.pending = Some((generation, path, t));
            }
        }
        if !self.qc.running() {
            return false;
        }
        self.qc
            .defer
            .store(s.scrubbing || s.limit_preview(), Ordering::Relaxed);
        let dirty = self.qc.update();
        if !self.qc.running() {
            s.notice = Some(format!(
                "质检结束 · {} 个文件，{} 处待复核",
                self.qc.completed,
                self.qc.findings.len()
            ));
            return true;
        }
        dirty && self.v.panel == Panel::Quality
    }
    fn position_video(&mut self, xy: [f64; 2]) {
        for (key, x) in ["video-pan-x", "video-pan-y"].into_iter().zip(xy) {
            self.session.m.set(key, &Value::Double(x));
        }
        if let Some(c) = &self.compare {
            for (key, x) in ["video-pan-x", "video-pan-y"].into_iter().zip(xy) {
                c.b.m.set(key, &Value::Double(x));
            }
            c.b.m.set(
                "video-zoom",
                &Value::Double(
                    self.creator
                        .actual
                        .unwrap_or(ZOOMS[self.prefs[prefs::video_zoom]])
                        .log2(),
                ),
            );
        }
        self.pan.xy = xy;
        // The window sample was taken with a different transform.
        if let Some(p) = self.session.monitor.probe.as_mut() {
            p.output = None;
        }
    }
    pub fn reset_pan(&mut self) {
        self.pan = Default::default();
        self.position_video([0.; 2]);
    }
    pub fn image_transform(&self) -> ([f64; 2], [f64; 2]) {
        let st = &self.session.st;
        let ratio = if st.aspect > 0. {
            st.aspect
        } else {
            st.w.max(1) as f64 / st.h.max(1) as f64
        };
        let ratio = if matches!(st.rotation, 90 | 270) {
            1. / ratio
        } else {
            ratio
        };
        let R(_, _, w, h) = self.v.picture();
        let height = h.max(1) as f64;
        let fit = w.max(1) as f64 / ratio;
        let span = if self.prefs.flag(prefs::pan_fit) {
            height.max(fit)
        } else {
            height.min(fit)
        };
        let z = self
            .creator
            .actual
            .unwrap_or(ZOOMS[self.prefs[prefs::video_zoom]]);
        ([span * ratio * z, span * z], self.pan.xy)
    }
    fn normalized_point(&self, p: (i32, i32)) -> [u16; 2] {
        let R(x, y, w, h) = self.v.picture();
        let (span, pan) = self.image_transform();
        let point = [p.0, p.1];
        let center = [x as f64 + w as f64 / 2., y as f64 + h as f64 / 2.];
        std::array::from_fn(|i| {
            let v = point[i] as f64 / self.v.scale as f64;
            ((0.5 - pan[i] + (v - center[i]) / span[i]).clamp(0., 1.) * 10000.).round() as u16
        })
    }
    pub fn selected(&self) -> Option<(u64, usize, &ink::Mark)> {
        let (g, f, i) = self.pan.selection?;
        if self.v.hide_ink || self.v.panel != Panel::Notes || self.session.generation != g {
            return None;
        }
        let at = self.session.st.timeline()?.frame(self.session.st.time());
        let n = self
            .session
            .notes
            .items
            .iter()
            .find(|n| n.frame == f && (f..=n.end).contains(&at))?;
        Some((f, i, n.marks.get(i)?))
    }
    pub fn grips(&self) -> Vec<ink::Pos> {
        if let Some(d) = self.pan.mark.as_ref().filter(|v| v.edit.is_some()) {
            return d.mark.grips();
        }
        self.selected().map_or_else(Vec::new, |(_, _, m)| m.grips())
    }
    pub fn recolor(&mut self, i: usize) {
        self.v.ink = i;
        if let Some((frame, index, m)) = self.selected() {
            let mut m = m.clone();
            m.ink = i;
            if let Err(e) = self.session.notes.replace_mark(frame, index, m) {
                self.session.notice = Some(format!("批注仅保留在内存 · {e}"));
            }
            self.display_tick(false, false);
        }
    }
    pub fn annotations(&self) -> Option<(R, Vec<ink::Mark>)> {
        let s = &self.session;
        if self.compare.is_some() || !s.ready || s.scrubbing {
            return None;
        }
        let draft = self
            .pan
            .mark
            .as_ref()
            .filter(|m| m.generation == s.generation);
        let boxed = self
            .input
            .as_ref()
            .filter(|i| i.generation == s.generation)
            .and_then(|i| match i.field {
                input::Field::Boxed(f, r) => Some((f, r)),
                _ => None,
            });
        let mut marks = Vec::new();
        if self.v.panel == Panel::Notes && !self.v.hide_ink && !s.notes.items.is_empty() {
            let at = if let Some(m) = draft {
                m.frame
            } else if let Some((f, _)) = boxed {
                f
            } else {
                s.st.timeline()?.frame(s.st.time())
            };
            for n in s
                .notes
                .items
                .iter()
                .filter(|n| (n.frame..=n.end).contains(&at))
            {
                for (i, m) in n.marks.iter().enumerate() {
                    if !draft.is_some_and(|d| {
                        d.frame == n.frame && d.edit.as_ref().is_some_and(|e| e.0 == i)
                    }) {
                        marks.push(m.clone());
                    }
                }
            }
        }
        if let Some(m) = draft
            && m.mark.valid()
        {
            marks.push(m.mark.clone())
        }
        if let Some((_, area)) = boxed {
            marks.push(ink::Mark::rectangle(area))
        }
        if marks.is_empty() {
            return None;
        }
        let R(_, _, w, h) = self.v.picture();
        let (span, pan) = self.image_transform();
        let px = |v: f64| (v * self.v.scale as f64).round() as i32;
        let rect = R(
            px(w as f64 / 2. + span[0] * (pan[0] - 0.5)),
            px(h as f64 / 2.
                + span[1] * (pan[1] - 0.5)
                + (self.v.picture().1 - self.v.viewport().1) as f64),
            px(span[0]),
            px(span[1]),
        );
        Some((rect, marks))
    }
    pub fn tool(&self) -> ink::Tool {
        if self.v.panel == Panel::Notes && self.compare.is_none() {
            self.v.pen
        } else {
            ink::Tool::Cursor
        }
    }
    pub fn leave_annotation_tool(&mut self) -> bool {
        if self.tool() == ink::Tool::Cursor && self.pan.mark.is_none() {
            return false;
        }
        if matches!(
            self.input.as_ref().map(|i| &i.field),
            Some(input::Field::Label(..))
        ) {
            self.end_input(false);
        }
        self.pan.mark = None;
        self.pan.deselect();
        self.v.pen = ink::Tool::Cursor;
        self.before_click = None;
        unsafe {
            if GetCapture() == self.win {
                ReleaseCapture();
            }
            SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
        }
        self.refresh();
        true
    }
    pub fn pan_event(&mut self, msg: u32, w: usize, pos: (i32, i32)) -> bool {
        if matches!(msg, WM_CANCELMODE | WM_CAPTURECHANGED | WM_KILLFOCUS) {
            self.pan.last = None;
            self.pan.mark = None;
            return false;
        }
        if !matches!(
            msg,
            WM_MOUSEMOVE
                | WM_LBUTTONDOWN
                | WM_LBUTTONUP
                | WM_MBUTTONDOWN
                | WM_MBUTTONUP
                | WM_MBUTTONDBLCLK
                | WM_MOUSEWHEEL
        ) {
            return false;
        }
        if let Some(mut draft) = self.pan.mark.take() {
            if matches!(msg, WM_MOUSEMOVE | WM_LBUTTONUP) {
                let p = self.normalized_point(pos);
                if let Some((_, original, handle, origin)) = &draft.edit {
                    draft.mark = original.transform(*handle, *origin, p);
                } else {
                    draft.mark.extend(p);
                }
                self.last_move = Instant::now();
            }
            if msg == WM_LBUTTONUP {
                unsafe {
                    ReleaseCapture();
                }
                if draft.generation == self.session.generation && draft.mark.valid() {
                    if let Some((idx, _, _, _)) = draft.edit {
                        if let Err(e) =
                            self.session
                                .notes
                                .replace_mark(draft.frame, idx, draft.mark)
                        {
                            self.session.notice = Some(format!("批注仅保留在内存 · {e}"));
                        }
                    } else if draft.quick {
                        if let Some(r) = draft.mark.region() {
                            self.begin_input(input::Field::Boxed(draft.frame, r));
                        }
                    } else if let Err(e) = self.session.notes.annotate(draft.frame, draft.mark, "")
                    {
                        self.session.notice = Some(format!("批注仅保留在内存 · {e}"));
                    }
                }
                self.refresh();
            } else {
                self.pan.mark = Some(draft);
            }
            self.display_tick(false, false);
            return true;
        }
        if matches!(msg, WM_MBUTTONUP | WM_LBUTTONUP)
            && self.pan.last.is_some()
            && (msg == WM_LBUTTONUP) == self.pan.left
        {
            self.pan.last = None;
            let click = self.pan.click;
            unsafe {
                ReleaseCapture();
            }
            if click && self.session.ready {
                self.before_click = Some(self.session.st.pause);
                self.action(Screen);
            }
            return true;
        }
        if !self.session.ready
            || self.v.drag != Blank
            || self.input.is_some()
            || self.popup.is_some()
        {
            return false;
        }
        let select = self.compare.is_none()
            && msg == WM_LBUTTONDOWN
            && self.v.panel == Panel::Notes
            && !self.v.hide_ink
            && self.tool() == ink::Tool::Cursor
            && w & 8 == 0
            && unsafe { GetKeyState(32) >= 0 };
        let paint = self.compare.is_none()
            && msg == WM_LBUTTONDOWN
            && (w & 8 != 0 || self.tool() != ink::Tool::Cursor && unsafe { GetKeyState(32) >= 0 });
        let level = self.prefs[prefs::video_zoom];
        let scale_old = self.creator.actual.unwrap_or(ZOOMS[level]);
        let scale = self.v.scale as f64;
        if msg == WM_MOUSEMOVE {
            let Some(old) = self.pan.last else {
                return false;
            };
            let delta = [
                (pos.0 - old.0) as f64 / scale,
                (pos.1 - old.1) as f64 / scale,
            ];
            if self.pan.click && delta[0].hypot(delta[1]) < 4. {
                return true;
            }
            self.pan.click = false;
            self.pan.last = Some(pos);
            self.before_click = None;
            self.last_move = Instant::now();
            let (span, pan) = self.image_transform();
            self.position_video(std::array::from_fn(|i| {
                bounded(pan[i] + delta[i] / span[i], scale_old.max(1.))
            }));
            return true;
        }
        if msg == WM_MOUSEWHEEL {
            if w & 8 == 0 {
                return false;
            }
        } else if (scale_old <= 1. && !paint && !select)
            || !matches!(msg, WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_MBUTTONDBLCLK)
        {
            return false;
        }
        let (x, y) = (pos.0 as f64 / scale, pos.1 as f64 / scale);
        let mouse = (x as i32, y as i32);
        if self
            .v
            .hits
            .iter()
            .rev()
            .find(|(r, _)| r.hit(mouse))
            .is_none_or(|(_, a)| *a != Screen)
        {
            return false;
        }
        if select {
            self.pan.deselect();
            let p = self.normalized_point(pos);
            let (span, _) = self.image_transform();
            let s = &self.session;
            if let Some(tc) = s.st.timeline() {
                let at = tc.frame(s.st.time());
                for n in s
                    .notes
                    .items
                    .iter()
                    .rev()
                    .filter(|n| (n.frame..=n.end).contains(&at))
                {
                    for (idx, m) in n.marks.iter().enumerate().rev() {
                        if let Some(grip) = m.pick(p, span) {
                            self.v.ink = m.ink;
                            self.pan.selection = Some((s.generation, n.frame, idx));
                            self.pan.mark = Some(Draft {
                                frame: n.frame,
                                generation: s.generation,
                                mark: m.clone(),
                                edit: Some((idx, m.clone(), grip, p)),
                                quick: false,
                            });
                            s.m.set("pause", &Value::Flag(true));
                            unsafe {
                                SetFocus(self.win);
                                SetCapture(self.win);
                            }
                            self.display_tick(false, false);
                            self.refresh();
                            return true;
                        }
                    }
                }
            }
            if level == 0 {
                return false;
            }
        }
        self.v.mouse = mouse;
        self.last_move = Instant::now();
        match msg {
            WM_LBUTTONDOWN if paint => {
                self.pan.deselect();
                self.v.hide_ink = false;
                if let Some(tc) = self.session.st.timeline() {
                    let frame = tc.frame(self.session.st.clamp(self.session.st.time()));
                    let quick = w & 8 != 0;
                    let tool = if quick { ink::Tool::Box } else { self.tool() };
                    let p = self.normalized_point(pos);
                    if tool == ink::Tool::Text {
                        self.begin_input(input::Field::Label(frame, p, self.v.ink));
                    } else {
                        self.session.m.set("pause", &Value::Flag(true));
                        self.pan.mark = Some(Draft {
                            generation: self.session.generation,
                            frame,
                            quick,
                            edit: None,
                            mark: ink::Mark::new(tool, self.v.ink, p),
                        });
                        unsafe {
                            SetCapture(self.win);
                            SetCursor(LoadCursorW(null_mut(), IDC_CROSS));
                        }
                    }
                }
            }
            WM_MOUSEWHEEL => {
                self.pan.wheel += (w >> 16) as i16 as i32;
                let step = self.pan.wheel / 120;
                let next = if step > 0 {
                    ZOOMS
                        .iter()
                        .position(|v| *v > scale_old + 1e-5)
                        .unwrap_or(5)
                        .saturating_add((step - 1) as usize)
                        .min(5)
                } else if step < 0 {
                    ZOOMS
                        .iter()
                        .rposition(|v| *v < scale_old - 1e-5)
                        .unwrap_or(0)
                        .saturating_sub((-step - 1) as usize)
                } else {
                    level
                };
                self.pan.wheel %= 120;
                if step != 0 && (level != next || self.creator.actual.take().is_some()) {
                    self.creator.actual = None;
                    let R(a, b, w, h) = self.v.picture();
                    let delta = [x - a as f64 - w as f64 * 0.5, y - b as f64 - h as f64 * 0.5];
                    let (span, pan) = self.image_transform();
                    let xy = std::array::from_fn(|i| {
                        zoom_axis(pan[i], delta[i] / span[i], scale_old, ZOOMS[next])
                    });
                    self.prefs[prefs::video_zoom] = next;
                    self.session.quick.clear();
                    self.session
                        .m
                        .set("video-zoom", &Value::Double(ZOOMS[next].log2()));
                    self.position_video(xy);
                    self.session.notice = Some(format!("{:.0}%", ZOOMS[next] * 100.));
                    self.refresh();
                }
            }
            WM_MBUTTONDBLCLK => self.action(Zoom(0)),
            _ => {
                self.pan.left = msg == WM_LBUTTONDOWN;
                self.pan.click = self.pan.left && unsafe { GetKeyState(32) >= 0 };
                self.pan.last = Some(pos);
                unsafe {
                    SetFocus(self.win);
                    SetCapture(self.win);
                    SetCursor(LoadCursorW(null_mut(), IDC_SIZEALL));
                }
            }
        }
        true
    }
}
fn copy(win: HWND, img: inspect::Pixels, overlay: Option<(Vec<ink::Mark>, String)>) -> bool {
    use windows_sys::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        let n = img.w * img.h * 4;
        let mem = GlobalAlloc(GMEM_MOVEABLE, n + size_of::<BITMAPINFOHEADER>());
        if mem.is_null() {
            return false;
        }
        let ptr = GlobalLock(mem).cast::<BITMAPINFOHEADER>();
        if ptr.is_null() {
            GlobalFree(mem);
            return false;
        }
        ptr.write(BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: img.w as i32,
            biHeight: -(img.h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biSizeImage: n as u32,
            ..Default::default()
        });
        let pixels = std::slice::from_raw_parts_mut(ptr.add(1).cast::<u8>(), n);
        for (i, p) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let [r, g, b, _] = img.at(i % img.w, i / img.w);
            p.copy_from_slice(&[b, g, r, 255]);
        }
        if let Some((marks, label)) = overlay {
            let area = R(0, 0, img.w as i32, img.h as i32);
            let dc = GetDC(win);
            let canvas = Canvas::new(dc, (area.2, area.3), 1.);
            ReleaseDC(win, dc);
            canvas.bitmap(area, area.2, area.3, pixels);
            for mark in marks {
                mark.paint(&canvas, area, ink::weight(area))
            }
            let size = (area.3 / 32).clamp(12, 120);
            let w = (canvas.text_width(&label, size, false) + size).min(area.2);
            let box_ = R((area.2 - w) / 2, area.3 - size * 3, w, size * 2);
            canvas.round(box_, size / 5, ink::LABEL);
            canvas.raw_text(box_, &label, size, ink::LABEL_TEXT, true);
            if !canvas.read_bgra(pixels) {
                GlobalUnlock(mem);
                GlobalFree(mem);
                return false;
            }
        }
        GlobalUnlock(mem);
        if OpenClipboard(win) != 0 {
            let ok = EmptyClipboard() != 0 && !SetClipboardData(8, mem).is_null();
            CloseClipboard();
            if ok {
                return true;
            }
        }
        GlobalFree(mem);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_progress_is_bounded_and_cancellation_preserves_review() {
        let mut q = Quality::default();
        q.files.push(FileResult {
            path: "=1,2.mp4".into(),
            status: "待扫描",
            count: 0,
        });
        q.files.push(FileResult::default());
        let (tx, rx) = mpsc::channel();
        q.rx = Some(rx);
        for e in [
            Event::Started(0),
            Event::Progress(2., Some(0.4)),
            Event::Found((0.1, "黑帧开始")),
        ] {
            tx.send(e).unwrap();
        }
        assert!(q.update());
        assert_eq!(q.next_open(false), Some(0));
        q.findings[0].checked = true;
        assert_eq!(q.next_open(true), None);
        q.findings[0].checked = false;
        assert!((q.progress() - 0.2).abs() < 0.00001);
        tx.send(Event::Done("已完成")).unwrap();
        tx.send(Event::Started(1)).unwrap();
        q.update();
        assert_eq!(q.progress(), 0.5);
        q.stop();
        assert!(!q.running());
        assert!(
            q.report()
                .contains("=1,2.mp4\r\n已完成 · 1 处\r\n  0.100000 秒 · 黑帧开始")
        );
        assert!(q.report().contains("已取消"));
    }
    #[test]
    #[ignore = "requires ffmpeg, ffprobe and fixtures"]
    fn batch_scan_continues_after_bad_media() {
        let sample = PathBuf::from("samples/alpha-4444.mov")
            .canonicalize()
            .unwrap();
        let dir = std::env::temp_dir().join(format!(
            "pv-qc-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir(&dir).unwrap();
        let bad = dir.join("broken.mp4");
        std::fs::write(&bad, b"invalid container").unwrap();
        let black = dir.join("black.mkv");
        assert!(
            std::process::Command::new(studio::ffmpeg().unwrap())
                .creation_flags(0x08000000)
                .args([
                    "-v",
                    "error",
                    "-nostdin",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=black:s=64x36:r=24:d=1",
                    "-c:v",
                    "ffv1"
                ])
                .arg(&black)
                .status()
                .unwrap()
                .success()
        );
        let mut q = Quality::start(vec![
            bad.clone(),
            PathBuf::from("sample.png"),
            sample,
            black.clone(),
        ]);
        let until = Instant::now() + Duration::from_secs(30);
        let mut prev = 0.;
        while q.running() {
            q.update();
            let p = q.progress();
            assert!((prev..=1.).contains(&p));
            prev = p;
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(q.completed, 4);
        assert_eq!(q.files[0].status, "读取失败");
        assert_eq!(q.files[1].status, "跳过 · 非视频");
        assert_eq!(q.files[2].status, "已完成");
        assert_eq!(q.files[3].status, "已完成");
        assert!(
            q.findings
                .iter()
                .any(|f| f.file == 3 && f.issue == (0., "黑帧开始"))
        );
        std::fs::remove_file(bad).unwrap();
        std::fs::remove_file(black).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}

#[cfg(test)]
mod properties {
    use super::*;
    use proptest::prelude::*;
    proptest! {
      #![proptest_config(ProptestConfig::with_cases(4096))]
      #[test]
      fn fuzz_zoom_roundtrip(level in 0usize..5, jump in 1usize..6, offset in -0.5f64..0.5, frac in -1f64..1., drag in -8f64..8.) {
        let old=ZOOMS[level];
        let new=ZOOMS[(level+jump).min(5)];
        let pan=frac*bounded(1.,old);
        let next=zoom_axis(pan,offset/old,old,new);
        let drift=(offset/old-pan)-(offset/new-next);
        prop_assert!(drift.abs()<1e-12);
        prop_assert!((zoom_axis(next,offset/new,new,old)-pan).abs()<1e-12);
        let shifted=bounded(next+drag,new);
        prop_assert!(shifted.abs()<=bounded(1.,new));
        prop_assert_eq!(bounded(shifted,1.),0.);
      }
      #[test]
      fn fuzz_qc_static_and_flash(base in 13u8..195,fps in 1.0..121., length in 4u64..9000) {
        let mut d=Detector::default();
        for i in [0,1,2,length]{
            prop_assert!(d.push(&[base;2304],i,fps).is_none());
        }
        prop_assert!(d.push(&[255;2304],length+1,fps).is_none());
        prop_assert_eq!(d.push(&[base;2304],length+2,fps),Some(((length+1) as f64/fps,"疑似单帧闪变")));
        prop_assert_eq!(d.push(&[0;2304],length+3,fps),Some(((length+3) as f64/fps,"黑帧开始")));
        prop_assert!(d.push(&[0;2304],length+4,fps).is_none());
      }
    }
}
