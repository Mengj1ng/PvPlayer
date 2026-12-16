//! Local review helpers. Reports never modify the source or authored notes.
use super::*;
use std::{
    io::{self, Read},
    os::windows::process::CommandExt,
    sync::mpsc::{self, Receiver, Sender},
};
type Issue = (f64, &'static str);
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
        let mut csv = String::from("\u{feff}文件,状态,候选数,秒,类型,复核\r\n");
        let mut issues = self.findings.iter().peekable();
        for (i, f) in self.files.iter().enumerate() {
            let path = f.path.to_string_lossy().replace('"', "\"\"");
            let head = format!(
                "\"{}{}\",{},{}",
                if path.trim_start().starts_with(['=', '+', '-', '@']) {
                    "'"
                } else {
                    ""
                },
                path,
                f.status,
                f.count
            );
            if issues.peek().is_none_or(|v| v.file != i) {
                csv.push_str(&format!("{head},,,\r\n"))
            }
            while let Some(v) = issues.next_if(|v| v.file == i) {
                csv.push_str(&format!(
                    "{head},{:.6},{},{}\r\n",
                    v.issue.0,
                    v.issue.1,
                    if v.checked { "已复核" } else { "待复核" }
                ));
            }
        }
        csv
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
#[derive(Default)]
pub struct Pan {
    xy: [f64; 2],
    last: Option<(i32, i32)>,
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
    let mut prev = [0u8; 2304];
    let mut frame = prev;
    let (mut y1, mut y2, mut still, mut black) = (0f64, 0f64, 0u32, false);
    let limit = (fps * 0.5).ceil() as u32;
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
        let y = frame.iter().map(|v| *v as u32).sum::<u32>() as f64 / frame.len() as f64;
        let new_black = frame.iter().filter(|&&p| p <= 12).count() * 100 >= frame.len() * 98;
        let delta = prev
            .iter()
            .zip(frame.iter())
            .map(|(a, b)| a.abs_diff(*b) as u32)
            .sum::<u32>();
        still = if i > 0 && !new_black && delta < 1152 {
            still + 1
        } else {
            0
        };
        let issue = if new_black && !black {
            Some((t, "黑帧开始"))
        } else if i >= 2 && (y1 - y2).abs() > 50. && (y - y2).abs() < 12. {
            Some((t - 1. / fps, "疑似单帧闪变"))
        } else if still == limit {
            Some((t - limit as f64 / fps, "疑似定格 ≥ 0.5 s"))
        } else {
            None
        };
        if let Some(v) = issue
            && tx.send(Event::Found(v)).is_err()
        {
            break;
        }
        y2 = y1;
        y1 = y;
        black = new_black;
        i += 1;
        std::mem::swap(&mut prev, &mut frame);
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
                (ExportQc, "导出 CSV"),
            ]
        } else {
            [
                (ScanQc, "当前素材"),
                (BatchQc, "扫描列表"),
                (ExportQc, "导出 CSV"),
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
                "黑帧、闪帧和定格检测",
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
                if let Some(path) = input::choose(self.win, true) {
                    if self.qc.files.iter().any(|f| f.path == path)
                        || !path
                            .extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("csv"))
                    {
                        s.notice = Some("请另存为 CSV 文件".into());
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
                if copy(self.win, img) {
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
    pub fn reset_pan(&mut self) {
        self.pan = Default::default();
        for p in ["video-pan-x", "video-pan-y"] {
            self.session.m.set(p, &Value::Double(0.));
        }
    }
    pub fn pan_event(&mut self, msg: u32, w: usize, l: isize) -> bool {
        let zoom = self.prefs[prefs::video_zoom];
        if matches!(msg, WM_CAPTURECHANGED | WM_CANCELMODE) {
            self.pan.last = None;
            return false;
        }
        if matches!(msg, WM_MBUTTONUP | WM_LBUTTONUP) && self.pan.last.take().is_some() {
            unsafe {
                ReleaseCapture();
            }
            return true;
        }
        if !self.session.ready || self.compare.is_some() {
            return false;
        }
        if msg == WM_MOUSEWHEEL && w & 8 != 0 && self.v.hit() == Screen {
            let i = if (w >> 16) as i16 > 0 {
                (zoom + 1).min(5)
            } else {
                zoom.saturating_sub(1)
            };
            self.action(Zoom(i));
            return true;
        }
        if zoom == 0 {
            return false;
        }
        let p = xy(l);
        if msg == WM_MOUSEMOVE
            && let Some(old) = self.pan.last
        {
            self.pan.last = Some(p);
            let r = self.v.viewport();
            let z = [1., 1.25, 1.5, 2., 4., 8.][zoom];
            for (i, (d, span, prop)) in [
                (p.0 - old.0, r.2, "video-pan-x"),
                (p.1 - old.1, r.3, "video-pan-y"),
            ]
            .into_iter()
            .enumerate()
            {
                let x = &mut self.pan.xy[i];
                let limit = (1. - 1. / z) / 2.;
                *x = (*x + d as f64 / (span.max(1) as f64 * z * self.v.scale as f64))
                    .clamp(-limit, limit);
                self.session.m.set(prop, &Value::Double(*x));
            }
            return true;
        }
        if self.v.hit() != Screen {
            return false;
        }
        if msg == WM_MBUTTONDBLCLK {
            self.action(Zoom(0));
            return true;
        }
        if msg == WM_MBUTTONDOWN || msg == WM_LBUTTONDOWN && unsafe { GetKeyState(32) < 0 } {
            self.pan.last = Some(p);
            unsafe {
                SetCapture(self.win);
            }
            return true;
        }
        false
    }
}
fn copy(win: HWND, img: inspect::Pixels) -> bool {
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
                .contains("\"'=1,2.mp4\",已完成,1,0.100000,黑帧开始")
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
