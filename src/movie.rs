use super::*;
use notes::Note;
use std::{
    fs,
    io::{self, BufRead, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
};
pub type Outcome = Result<PathBuf, String>;
enum Update {
    Progress(String, String),
    Done(Outcome),
}
pub struct Job {
    worker: Option<std::thread::JoinHandle<()>>,
    pub label: String,
    pub percent: u8,
    pub detail: String,
    pub changed: bool,
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Update>,
}
impl Job {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Release)
    }
    pub fn poll(&mut self) -> Option<Outcome> {
        loop {
            match self.rx.try_recv() {
                Ok(Update::Progress(name, detail)) => {
                    self.percent = name
                        .split('%')
                        .next()
                        .unwrap_or_default()
                        .parse()
                        .unwrap_or(0);
                    self.label = name;
                    self.detail = detail;
                    self.changed = true
                }
                Ok(Update::Done(result)) => return Some(result),
                Err(mpsc::TryRecvError::Empty) => return None,
                _ => return Some(Err("导出任务意外停止".into())),
            }
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}
fn valid(path: &Path, ext: &str) -> io::Result<()> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
    {
        return Err(io::Error::other(format!("请使用 .{ext} 后缀")));
    }
    Ok(())
}
pub fn exchange(s: &Session, path: &Path, ae: bool) -> io::Result<()> {
    valid(path, if ae { "jsx" } else { "xml" })?;
    let fps = s.st.frame_rate();
    if fps < 1. || !fps.is_finite() {
        return Err(io::Error::other("缺少帧率"));
    }
    let rate = fps.round() as u64;
    let ntsc = if (fps - rate as f64 * 1000. / 1001.).abs() < 0.001 {
        "TRUE"
    } else {
        "FALSE"
    };
    let duration = (s.st.dur * fps).round() as u64;
    let mut text = if ae {
        r#"(function(){var c=app.project.activeItem;if(!(c instanceof CompItem)){alert("Select a composition");return;}app.beginUndoGroup("Feedback");try{var p=c.markerProperty;
"#.to_owned()
    } else {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE xmeml>
<xmeml version="5"><sequence id="sequence-1"><name>Feedback</name><duration>{duration}</duration><rate><timebase>{rate}</timebase><ntsc>{ntsc}</ntsc></rate><media><video><track/></video></media>
"#
        )
    };
    for n in &s.notes.items {
        let label = n.summary();
        if ae {
            let escaped: String = label
                .encode_utf16()
                .map(|u| format!("\\u{u:04x}"))
                .collect();
            let start = n.frame as f64 / fps;
            let len = if n.end == n.frame {
                0.
            } else {
                (n.end - n.frame + 1) as f64 / fps
            };
            text.push_str(&format!("var t={start},m=new MarkerValue(\"{escaped}\");m.duration={len};if(t<c.duration&&(!p.numKeys||Math.abs(p.keyTime(p.nearestKeyIndex(t))-t)>0.00001))p.setValueAtTime(t,m);\n"));
        } else {
            let escaped = label
                .chars()
                .filter(|c| *c >= ' ')
                .collect::<String>()
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            text.push_str(&format!("<marker><name>{escaped}</name><comment>{escaped}</comment><in>{}</in><out>{}</out></marker>\n",n.frame,n.end.saturating_add(1)));
        }
    }
    text.push_str(if ae {
        "}finally{app.endUndoGroup();}})();"
    } else {
        "</sequence></xmeml>"
    });
    deliver::publish(path, |out| {
        fs::File::create_new(out)?.write_all(text.as_bytes())
    })
}

type Progress = mpsc::Sender<Update>;
struct Plan {
    src: PathBuf,
    notes: Vec<Note>,
    size: (i64, i64),
    fps: f64,
    range: (u64, u64),
    opt: [usize; 4],
    off: [bool; 5],
    audio: Option<usize>,
}
#[derive(Debug, PartialEq)]
struct Part {
    start: u64,
    end: u64,
    hold: u64,
    offset: u64,
}
impl Plan {
    // Half-open intervals; one additional hold per distinct point, including
    // a point on the very last source frame. Adjacent snippets play only once.
    fn parts(&self) -> Vec<Part> {
        let (a, b) = self.range;
        let mut spans: Vec<(u64, u64)> = vec![];
        let pad = self.fps.round() as u64;
        if self.opt[1] == 1 {
            for n in &self.notes {
                let l = n.frame.saturating_sub(pad).max(a);
                let r = n.end.saturating_add(1 + pad).min(b);
                if l >= r {
                    continue;
                }
                if let Some(prev) = spans.last_mut()
                    && prev.1 >= l
                {
                    prev.1 = prev.1.max(r)
                } else {
                    spans.push((l, r))
                }
            }
        } else {
            spans.push((a, b))
        }
        let mut parts = Vec::new();
        let mut offset = 0;
        for (mut l, r) in spans {
            if self.opt[2] == 0 {
                for f in self
                    .notes
                    .iter()
                    .filter(|n| n.frame == n.end)
                    .map(|n| n.frame)
                {
                    if (l..r).contains(&f) {
                        let hold = (2. * self.fps).round() as u64;
                        parts.push(Part {
                            start: l,
                            end: f + 1,
                            hold,
                            offset,
                        });
                        offset += f + 1 - l + hold;
                        l = f + 1;
                    }
                }
            }
            if l < r {
                parts.push(Part {
                    start: l,
                    end: r,
                    hold: 0,
                    offset,
                });
                offset += r - l;
            }
        }
        parts
    }
    fn dims(&self) -> (i32, i32) {
        let (w, h) = self.size;
        let max = match self.opt[0] {
            0 => 1080.,
            1 => 720.,
            _ => f64::INFINITY,
        };
        let ratio = (max / w.min(h) as f64).min(1.);
        let even = |n: i64| ((n as f64 * ratio / 2.).round() as i32).max(1) * 2;
        (even(w), even(h))
    }
    fn prepare(&self, dir: &Path) -> io::Result<u64> {
        let (w, h) = self.dims();
        let fps = self.fps;
        let parts = self.parts();
        let last = parts
            .last()
            .ok_or_else(|| io::Error::other("该区间没有可用画面"))?;
        if last.start >= last.end {
            return Err(io::Error::other("区间不足一帧"));
        }
        let total = last.offset + last.end - last.start + last.hold;
        if parts.len() > 512 {
            return Err(io::Error::other("片段数过多，请分段导出或改用连续显示"));
        }
        let mut ass = fs::File::create_new(dir.join("notes.ass"))?;
        let size = (h / 24).min(w / 13).max(11);
        let meta = (size * 4 / 5).max(10);
        let pad = (size / 3).max(3);
        let margin = (w / 9).max(pad);
        let edge = (h / 20).max(pad);
        writeln!(
            ass,
            r#"[Script Info]
ScriptType: v4.00+
PlayResX: {w}
PlayResY: {h}
WrapStyle: 0
ScaledBorderAndShadow: yes
[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Microsoft YaHei UI,{size},&H00FFFFFF,&H00FFFFFF,&H001A120F,&H24251C13,0,0,0,0,100,100,0,0,4,0,{pad},2,{margin},{margin},{edge},1
Style: Mark,Microsoft YaHei UI,{size},&H00FFFFFF,&H00FFFFFF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,0,0,7,0,0,0,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text"#
        )?;
        let tc = pvplayer::timecode::Timeline::new(fps, "").ok_or(io::ErrorKind::InvalidInput)?;
        let mut captions = Vec::new();
        let mut count = 0;
        for (i, n) in self.notes.iter().enumerate() {
            let mut start = None;
            let mut end = 0;
            for p in &parts {
                let l = n.frame.max(p.start);
                let r = n.end.saturating_add(1).min(p.end);
                if l >= r {
                    continue;
                }
                start.get_or_insert(p.offset + (l - p.start));
                end = p.offset + (r - p.start) + if r == p.end { p.hold } else { 0 };
            }
            let Some(a) = start else { continue };
            if self.opt[2] == 1 && n.frame == n.end {
                end = (a + (fps * 2.).round() as u64).min(total)
            }
            let times = format!("{},{}", clock(a), clock(end));
            let mut tags = Vec::new();
            if !self.off[3] {
                tags.push(format!("{:02}", i + 1));
            }
            if !self.off[2] {
                let mut stamp = tc.format(tc.seconds(n.frame));
                if n.end > n.frame {
                    stamp.push_str(&format!(" – {}", tc.format(tc.seconds(n.end))))
                }
                tags.push(stamp);
            }
            let mut caption = String::new();
            if !tags.is_empty() {
                caption = format!(r"{{\fnConsolas\fs{meta}\1c&HFFD8AC&}}{}", tags.join("   "));
            }
            if !self.off[0] && !n.text.is_empty() {
                if !caption.is_empty() {
                    caption.push_str(r"\N{\rDefault}");
                }
                // Wrap even unbroken Latin text. Leave libass room to wrap CJK
                // and variable-width glyphs within the video safe area.
                let max = ((w - 2 * margin) / size).max(8) as usize;
                let mut run = 0;
                for ch in safe(&n.text).chars() {
                    if ch.is_ascii_graphic() {
                        run += 1;
                    } else {
                        run = 0;
                    }
                    if run > max {
                        caption.push_str(r"\N");
                        run = 1;
                    }
                    caption.push(ch);
                }
            }
            if !caption.is_empty() {
                let mut upper = false;
                let mut lower = false;
                for point in n.marks.iter().flat_map(|m| &m.points) {
                    upper |= point[1] < 2500;
                    lower |= point[1] > 7500;
                }
                captions.push(Caption {
                    start: a,
                    end,
                    text: caption,
                    move_up: lower && !upper,
                });
                count += 1;
            }
            for mark in &n.marks {
                if (mark.tool == ink::Tool::Text && self.off[0])
                    || (mark.tool != ink::Tool::Text && self.off[1])
                {
                    continue;
                }
                count += 1;
                let rgb = ink::COLORS[mark.ink];
                let bgr = (rgb & 255) << 16 | (rgb & 0xff00) | (rgb >> 16);
                let area = R(0, 0, w, h);
                let unit = ink::weight(area);
                let style = format!("Dialogue: 1,{times},Mark,,0,0,0,,");
                match mark.geometry(area, unit) {
                    ink::Geometry::Text { r, lines, size } => {
                        writeln!(
                            ass,
                            r"{style}{{\an7\pos({},{})\fs{size}\1c&H{bgr:06X}&}}{}",
                            r.0 + size / 2,
                            r.1 + 4,
                            safe(&lines.join("\n")).replace('\n', r"\N")
                        )?;
                    }
                    ink::Geometry::Lines { line, head } => {
                        if let Some(&(x, y)) = line.first() {
                            let mut path = format!("m {x} {y} l");
                            for (u, v) in line.iter().skip(1).chain(line.iter().rev().skip(1)) {
                                path.push_str(&format!(" {u} {v}"))
                            }
                            writeln!(
                                ass,
                                r"{style}{{\an7\pos(0,0)\p1\1a&HFF&\3c&H{bgr:06X}&\bord{:.2}}}{path}",
                                unit * 0.5
                            )?;
                        }
                        if let Some([(a, b), (c, d), (e, f)]) = head {
                            writeln!(
                                ass,
                                r"{style}{{\an7\pos(0,0)\p1\1c&H{bgr:06X}&}}m {a} {b} l {c} {d} {e} {f}"
                            )?;
                        }
                    }
                }
            }
        }
        write_captions(&mut ass, &captions)?;
        if count == 0 {
            return Err(io::Error::other("区间内没有可见批注，请检查导出内容"));
        }
        let mut graph = String::new();
        let pick = parts
            .iter()
            .map(|p| format!("between(n,{},{})", p.start, p.end - 1))
            .collect::<Vec<_>>()
            .join("+");
        let mut time = "N".to_owned();
        let mut frames = 0;
        for p in &parts {
            frames += p.end - p.start;
            if p.hold != 0 {
                time.push_str(&format!("+{}*gte(N,{frames})", p.hold))
            }
        }
        // Render libass at synthetic 25fps so a one-frame mark stays exact even
        // at 120fps. Sample the middle of each interval to avoid millisecond
        // truncation on event boundaries, then restore original output PTS.
        // AAC padding can make the container slightly longer than its video.
        // Hold the last decoded frame only for a short tail, before range selection.
        // The separate one-frame sentinel after scale closes intentional holds.
        let tail = (fps * 0.25).ceil() as u64;
        graph.push_str(&format!("[0:v:0]fps={fps},tpad=stop={tail}:stop_mode=clone,trim=end_frame={},select='{pick}',scale={w}:{h}:flags=bicubic,setsar=1,tpad=stop=1:stop_mode=clone,settb=AVTB,setpts='({time})/{fps}/TB',fps={fps},trim=end_frame={total},settb=AVTB,setpts=N*40000+20000,ass=notes.ass,setpts=N/{fps}/TB[v]",last.end));
        if let Some(track) = self.audio {
            let k = parts.len();
            graph.push_str(&format!(
                ";[0:a:{track}]aresample=48000:async=1:first_pts=0,asplit={k}"
            ));
            for i in 0..k {
                graph.push_str(&format!("[i{i}]"))
            }
            let sample = |n: u64| (n as f64 * 48000. / fps).round() as u64;
            for (i, p) in parts.iter().enumerate() {
                let start = sample(p.start);
                let end = sample(p.end);
                let len = sample(p.offset + p.end - p.start + p.hold) - sample(p.offset);
                graph.push_str(&format!(";[i{i}]atrim=start_sample={start}:end_sample={end},asetpts=PTS-STARTPTS,apad=whole_len={len},atrim=end_sample={len}[o{i}]"));
            }
            graph.push(';');
            for i in 0..k {
                graph.push_str(&format!("[o{i}]"))
            }
            graph.push_str(&format!("concat=n={k}:v=0:a=1[a]"));
        }
        fs::write(dir.join("graph.txt"), graph)?;
        Ok(total)
    }
}
struct Caption {
    start: u64,
    end: u64,
    text: String,
    move_up: bool,
}
// Use a single backing plate per interval. Separate ASS boxes have independent
// padding that can obscure adjacent glyphs when two ranges overlap.
fn write_captions(out: &mut impl Write, captions: &[Caption]) -> io::Result<()> {
    use std::collections::BTreeSet;
    let mut changes = Vec::with_capacity(captions.len() * 2);
    for (index, c) in captions.iter().enumerate() {
        changes.push((c.start, true, index));
        changes.push((c.end, false, index));
    }
    changes.sort_unstable();
    let mut active = BTreeSet::<usize>::new();
    let mut prev = 0;
    for (frame, add, index) in changes {
        if prev < frame && !active.is_empty() {
            let anchor = if active.iter().all(|&i| captions[i].move_up) {
                r"{\an8}"
            } else {
                ""
            };
            write!(
                out,
                "Dialogue: 2,{},{},Default,,0,0,0,,{anchor}",
                clock(prev),
                clock(frame)
            )?;
            for (j, &i) in active.iter().enumerate() {
                if j > 0 {
                    write!(out, r"\N{{\rDefault}}")?;
                }
                write!(out, "{}", captions[i].text)?;
            }
            writeln!(out)?;
        }
        if add {
            active.insert(index);
        } else {
            active.remove(&index);
        }
        prev = frame;
    }
    Ok(())
}
fn safe(s: &str) -> String {
    s.replace('\\', "＼")
        .replace('{', "｛")
        .replace('}', "｝")
        .replace('\r', " ")
}
fn clock(n: u64) -> String {
    format!(
        "{}:{:02}:{:02}.{:02}",
        n / 90000,
        n / 1500 % 60,
        n / 25 % 60,
        (n % 25) * 4
    )
}
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        for f in ["notes.ass", "graph.txt", "errors.txt"] {
            let _ = fs::remove_file(self.0.join(f));
        }
        let _ = fs::remove_dir(&self.0);
    }
}
impl Plan {
    fn encode(&self, path: &Path, stop: &AtomicBool, tx: &Progress) -> io::Result<()> {
        let exe = studio::ffmpeg().ok_or_else(|| io::Error::other("缺少 FFmpeg"))?;
        let dir = std::env::temp_dir().join(format!(
            "feedback-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir(&dir)?;
        let _temp = Temp(dir.clone());
        let total = self.prepare(&dir)?;
        let pro = self.opt[0] == 3;
        let encoders: &[&str] = if pro {
            &["prores_ks"]
        } else {
            &["h264_nvenc", "h264_qsv", "h264_amf", "libopenh264"]
        };
        let (w, h) = self.dims();
        let rate = (w as f64 * h as f64 * self.fps * 0.14).clamp(600000., 120000000.) as u64;
        let mut error = String::new();
        for &codec in encoders {
            if stop.load(Ordering::Acquire) {
                return Err(io::Error::other("视频导出已取消"));
            }
            let _ = tx.send(Update::Progress("准备中".into(), format!("初始化 {codec}")));
            let log = dir.join("errors.txt");
            let mut cmd = Command::new(&exe);
            cmd.creation_flags(0x08004000)
                .current_dir(&dir)
                .args([
                    "-nostdin",
                    "-hide_banner",
                    "-v",
                    "error",
                    "-n",
                    "-stats_period",
                    "0.25",
                    "-progress",
                    "pipe:1",
                    "-i",
                ])
                .arg(&self.src)
                .args([
                    "-/filter_complex",
                    "graph.txt",
                    "-map",
                    "[v]",
                    "-c:v",
                    codec,
                    "-r",
                    &self.fps.to_string(),
                ]);
            if pro {
                cmd.args(["-profile:v", "2", "-pix_fmt", "yuv422p10le"]);
            } else {
                cmd.args([
                    "-pix_fmt",
                    "yuv420p",
                    "-b:v",
                    &rate.to_string(),
                    "-movflags",
                    "+faststart",
                ]);
                if codec == "h264_nvenc" {
                    cmd.args(["-preset", "p2"]);
                }
            }
            if self.audio.is_some() {
                cmd.args(["-map", "[a]", "-c:a", if pro { "pcm_s16le" } else { "aac" }]);
            }
            let mut child = cmd
                .arg(path)
                .stdout(Stdio::piped())
                .stderr(fs::File::create(&log)?)
                .spawn()?;
            let out = child.stdout.take().unwrap();
            let start = Instant::now();
            let progress = tx.clone();
            let read = std::thread::spawn(move || {
                let mut frame = 0u64;
                for line in io::BufReader::new(out).lines().map_while(Result::ok) {
                    if let Some(value) = line.strip_prefix("frame=") {
                        frame = value.trim().parse().unwrap_or(0);
                    }
                    if line.starts_with("progress=") {
                        let speed = frame as f64 / start.elapsed().as_secs_f64().max(0.001);
                        let eta = total.saturating_sub(frame) as f64 / speed.max(1.);
                        let pct = (frame * 100 / total.max(1)).min(99);
                        let _ = progress.send(Update::Progress(
                            format!("{pct}% ▾"),
                            format!("{codec} · {pct}% · {speed:.0} fps · 剩余 {eta:.0}s"),
                        ));
                    }
                }
                frame
            });
            loop {
                if stop.load(Ordering::Acquire) {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = read.join();
                    return Err(io::Error::other("视频导出已取消"));
                }
                if let Some(status) = child.try_wait()? {
                    let frames = read.join().unwrap_or_default();
                    if status.success() && frames == total {
                        return Ok(());
                    }
                    error = fs::read_to_string(&log).unwrap_or_default();
                    if status.success() {
                        return Err(io::Error::other(format!("导出帧数不符 {frames}/{total}")));
                    }
                    let _ = fs::remove_file(path);
                    break;
                }
                std::thread::sleep(Duration::from_millis(60));
            }
        }
        Err(io::Error::other(format!(
            "视频编码失败 {}",
            error.chars().take(180).collect::<String>()
        )))
    }
}
pub fn start(s: &Session, path: PathBuf, opt: [usize; 4], off: [bool; 5]) -> io::Result<Job> {
    valid(&path, if opt[0] == 3 { "mov" } else { "mp4" })?;
    let st = &s.st;
    if !s.ready
        || s.seq.is_some()
        || s.single_image()
        || st.w <= 0
        || st.h <= 0
        || st.dur <= 0.
        || !(1.0..=240.).contains(&st.fps)
    {
        return Err(io::Error::other("请打开具有有效帧率的视频文件"));
    }
    if matches!(st.gamma.as_str(), "pq" | "hlg") {
        return Err(io::Error::other("当前反馈视频仅支持 SDR，请先转换 HDR"));
    }
    let fps = st.frame_rate();
    let total = (st.dur * fps).round() as u64;
    let range = if opt[1] == 2 {
        let (a, b) =
            st.a.zip(st.b)
                .filter(|(a, b)| a < b)
                .ok_or_else(|| io::Error::other("请先设置有效 A/B 区间"))?;
        (
            (a * fps).round() as u64,
            ((b * fps).round() as u64).min(total),
        )
    } else {
        (0, total)
    };
    let audio = if off[4] {
        None
    } else {
        let track = st
            .tracks
            .iter()
            .filter(|t| {
                t.get("type").and_then(Value::string) == Some("audio")
                    && !t.get("external").is_some_and(Value::flag)
            })
            .position(|t| t.get("selected").is_some_and(Value::flag));
        track.or_else(|| (!st.audio.is_empty()).then_some(0))
    };
    if range.0 >= range.1 {
        return Err(io::Error::other("区间不足一帧"));
    }
    let plan = Plan {
        src: s
            .queue
            .current()
            .ok_or(io::ErrorKind::NotFound)?
            .canonicalize()?,
        notes: s.notes.items.clone(),
        size: (st.w, st.h),
        fps,
        range,
        opt,
        off,
        audio,
    };
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let worker = std::thread::Builder::new()
        .name("feedback-video".into())
        .spawn(move || {
            let result = deliver::publish(&path, |out| plan.encode(out, &stop, &tx));
            let _ = tx.send(Update::Done(
                result.map(|()| path).map_err(|e| e.to_string()),
            ));
        })?;
    Ok(Job {
        worker: Some(worker),
        label: "准备中".into(),
        percent: 0,
        detail: "正在准备批注视频".into(),
        changed: true,
        cancel,
        rx,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_text_uses_one_plate_until_the_exclusive_end() {
        let caption = |start, end, text: &str| Caption {
            start,
            end,
            text: text.to_owned(),
            move_up: false,
        };
        let mut data = Vec::new();
        write_captions(
            &mut data,
            &[caption(0, 4, "a"), caption(2, 5, "b"), caption(5, 6, "c")],
        )
        .unwrap();
        let text = String::from_utf8(data).unwrap();
        let lines = text.lines().collect::<Vec<_>>();
        assert_eq!(lines.len(), 4);
        assert!(lines[0].ends_with(",,a"));
        assert!(lines[1].contains("0:00:00.08,0:00:00.16"));
        assert!(lines[1].ends_with(r"a\N{\rDefault}b"));
        assert!(lines[2].ends_with(",,b"));
        assert!(lines[3].ends_with(",,c"));
    }
    fn fixture() -> Plan {
        let mut book = notes::Notebook::default();
        book.update(12, "检查标题 {A} \\N 中文").unwrap();
        book.mark(12, notes::Region([1000, 1000, 7000, 7000]), "检查标题")
            .unwrap();
        book.range(34, 45, "第二段").unwrap();
        Plan {
            src: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples/h264-aac.mp4"),
            notes: book.items,
            size: (384, 216),
            fps: 24.,
            range: (0, 72),
            opt: [0; 4],
            off: [false; 5],
            audio: Some(0),
        }
    }
    #[test]
    fn freeze_and_trim() {
        let mut p = fixture();
        assert_eq!(
            p.parts(),
            [
                Part {
                    start: 0,
                    end: 13,
                    hold: 48,
                    offset: 0
                },
                Part {
                    start: 13,
                    end: 72,
                    hold: 0,
                    offset: 61
                }
            ]
        );
        p.opt[1] = 1;
        p.opt[2] = 2;
        assert_eq!(
            p.parts(),
            [Part {
                start: 0,
                end: 70,
                hold: 0,
                offset: 0
            }]
        );
        p.range = (45, 46);
        p.opt[1] = 2;
        assert_eq!(p.parts().len(), 1)
    }
    #[test]
    #[ignore = "local ffmpeg and test clips"]
    fn feedback_video() {
        let Some(dir) = std::env::var_os("PV_FEEDBACK_TEST") else {
            return;
        };
        let dir = PathBuf::from(dir);
        let (tx, _) = mpsc::channel();
        for i in 0..4 {
            let mut p = fixture();
            p.opt[0] = i;
            p.opt[1] = i % 3;
            p.opt[2] = i % 3;
            if i == 0 {
                p.range.1 += 2;
            }
            if i == 2 {
                p.range = (12, 45);
                p.audio = None;
            }
            let path = dir.join(format!("test{i}.{}", if i == 3 { "mov" } else { "mp4" }));
            let now = Instant::now();
            deliver::publish(&path, |out| p.encode(out, &AtomicBool::new(false), &tx)).unwrap();
            println!("{} {:?}", path.display(), now.elapsed());
        }
    }
}
