//! Standalone local review. Keep one decoded frame in flight. Nothing in the
//! report references the source path, remote resources, or executable scripts.
use crate::{
    App, R, Session,
    ink::{self, COLORS, Geometry},
    locale::tr,
    notes::{self, Note},
    studio,
};
use pvplayer::timecode::Timeline;
use std::{
    io::{self, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

fn escape(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn base64(bytes: &[u8]) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0] as usize;
        let b = chunk.get(1).copied().unwrap_or(0) as usize;
        let c = chunk.get(2).copied().unwrap_or(0) as usize;
        out.push(CHARS[a >> 2] as char);
        out.push(CHARS[(a & 3) << 4 | b >> 4] as char);
        out.push(if chunk.len() > 1 {
            CHARS[(b & 15) << 2 | c >> 6] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            CHARS[c & 63] as char
        } else {
            '='
        });
    }
    out
}
struct Still {
    w: i32,
    h: i32,
    bytes: Vec<u8>,
}
impl Still {
    fn render(&self, out: &mut impl Write, note: &Note) -> io::Result<()> {
        let (w, h) = (self.w, self.h);
        let id = note.frame;
        write!(
            out,
            r##"<figure><button class="thumb" type="button" popovertarget="zoom-{id}" aria-label="{} #{id}"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" aria-hidden="true"><image id="pic-{id}" width="{w}" height="{h}" href="data:image/jpeg;base64,{}"/><g id="marks-{id}" class="ink">"##,
            tr("放大截图"),
            base64(&self.bytes)
        )?;
        let unit = ink::weight(R(0, 0, w, h));
        for m in &note.marks {
            let color = COLORS[m.ink];
            match m.geometry(R(0, 0, w, h), unit) {
                Geometry::Lines { line, head } => {
                    let width = unit;
                    write!(
                        out,
                        r##"<polyline fill="none" stroke="#{color:06x}" stroke-width="{width:.2}" stroke-linejoin="round" stroke-linecap="round" points=""##
                    )?;
                    for (x, y) in &line {
                        write!(out, "{x},{y} ")?;
                    }
                    write!(out, "\"/>")?;
                    if let Some([(a, b), (c, d), (e, f)]) = head {
                        write!(
                            out,
                            r##"<polygon points="{a},{b} {c},{d} {e},{f}" fill="#{color:06x}" stroke="#{color:06x}" stroke-width="{:.2}" stroke-linejoin="round"/>"##,
                            ink::head_width(unit)
                        )?;
                    }
                }
                Geometry::Text {
                    r: R(x, y, width, height),
                    lines,
                    size,
                } => {
                    let bg = ink::LABEL;
                    let fg = ink::LABEL_TEXT;
                    write!(
                        out,
                        r##"<rect x="{x}" y="{y}" width="{width}" height="{height}" rx="{}" fill="#{bg:06x}"/><rect x="{}" y="{}" width="{}" height="{}" rx="{}" fill="#{color:06x}"/>"##,
                        (size / 3).max(4),
                        x + size / 5,
                        y + size / 4,
                        (size / 7).max(2),
                        height - size / 2,
                        size / 12
                    )?;
                    for (i, line) in lines.iter().enumerate() {
                        write!(
                            out,
                            r##"<text x="{}" y="{}" fill="#{fg:06x}" font-size="{size}" font-weight="600">{}</text>"##,
                            x + size / 2,
                            y + size + 3 + i as i32 * (size + 4),
                            escape(line)
                        )?;
                    }
                }
            }
        }
        write!(
            out,
            r##"</g></svg></button><div popover="auto" id="zoom-{id}"><button type="button" popovertarget="zoom-{id}" popovertargetaction="hide" aria-label="{}"><svg viewBox="0 0 {w} {h}" aria-hidden="true"><use href="#pic-{id}"/><use class="ink" href="#marks-{id}"/></svg><span>#{id} &nbsp; · &nbsp; {} &nbsp; Esc</span></button></div></figure>"##,
            tr("关闭预览"),
            tr("关闭")
        )
    }
}
// Reports have a black matte. Preserve the order of operations in linear.glsl:
// interpreting pre-multiplied RGB after sRGB encoding darkens soft edges.
#[derive(Clone, Copy)]
struct ExrTransform {
    mat: [f32; 9],
    gain: f32,
    premul: bool,
    linear: bool,
    scene_blend: bool,
}
impl ExrTransform {
    fn black(&self, [r, g, b, a]: [f32; 4]) -> [u8; 3] {
        let a = a.clamp(0., 1.);
        let [r, g, b] = [r, g, b].map(|v| {
            if self.linear && self.scene_blend {
                return if self.premul { v } else { v * a };
            }
            let v = if self.premul { v / a.max(1e-7) } else { v };
            if !self.scene_blend {
                return v;
            }
            a * if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        std::array::from_fn(|i| {
            let v = (self.mat[i] * r + self.mat[i + 3] * g + self.mat[i + 6] * b) * self.gain;
            let encoded = if !(self.linear || self.scene_blend) {
                v
            } else if v <= 0.0031308 {
                v * 12.92
            } else {
                1.055 * v.powf(1. / 2.4) - 0.055
            };
            let alpha = if self.scene_blend { 1. } else { a };
            (encoded * alpha * 255. + 0.5) as u8
        })
    }
}
#[cfg(test)]
pub(crate) fn verify_exr_black(s: &Session, reference: [[u8; 3]; 3]) {
    let (w, h, rgb) = Source::for_note(s, 0, 0.).unwrap().exr().unwrap();
    for (band, expected) in reference.iter().enumerate() {
        let off = ((h / 2) * w + (2 * band + 1) * w / 6) * 3;
        let actual = &rgb[off..off + 3];
        assert!(
            actual
                .iter()
                .zip(expected)
                .all(|(v, e)| v.abs_diff(*e) <= 1),
            "{actual:?} != {expected:?}"
        );
    }
}

#[derive(Clone)]
struct Source {
    file: PathBuf,
    seconds: f64,
    pass: Option<crate::layers::Pass>,
    sequence: Option<ExrTransform>,
    rotate: i64,
    track: Option<i64>,
}
#[cfg(test)]
pub(crate) fn verify_temporal_code(file: &Path, fps: f64) {
    use zune_jpeg::{JpegDecoder, zune_core::bytestream::ZCursor};
    // Same 59.94p temporal luma code as the scrub test, including the last frame.
    for i in [0, 1, 119, 120, 121, 1802, 3603] {
        let shot = Source {
            file: file.into(),
            seconds: seek_time(i as f64 / fps, fps),
            pass: None,
            track: Some(0),
            sequence: None,
            rotate: 0,
        }
        .extract()
        .unwrap_or_else(|| panic!("missing report frame {i}"));
        let pixels = JpegDecoder::new(ZCursor::new(&shot.bytes))
            .decode()
            .unwrap();
        let expected = ((i * 47 % 210) as f64 * 255. / 219.).round() as u8;
        assert!(
            pixels[0].abs_diff(expected) <= 4,
            "report frame {i}: {} != {expected}",
            pixels[0]
        );
    }
}

fn seek_time(time: f64, fps: f64) -> f64 {
    (time - 0.25 / fps).max(0.)
}

impl Source {
    fn for_note(s: &Session, frame: u64, time: f64) -> Option<Self> {
        let mut file = s.queue.current()?.to_owned();
        let mut seconds = seek_time(time, s.st.fps);
        let mut pass = None;
        let mut sequence = None;
        let mut track =
            s.st.tracks
                .iter()
                .find(|t| {
                    t.get("type").and_then(crate::Value::string) == Some("video")
                        && t.get("selected").is_some_and(crate::Value::flag)
                })
                .and_then(|t| t.get("ff-index")?.int())
                .filter(|n| *n >= 0);
        if let Some(q) = &s.seq {
            file = q.files.get(usize::try_from(frame).ok()?)?.clone();
            pass = q
                .layers
                .as_ref()
                .and_then(|l| l.list.get(l.selected).cloned());
            sequence = Some(ExrTransform {
                mat: crate::sequence::PRIMARIES[q.primaries()],
                gain: q.ev.exp2(),
                linear: q.transfer == "linear",
                scene_blend: q.linear,
                premul: q.premultiplied(s.monitor.interpretation),
            });
            track = None;
            seconds = 0.;
        } else if !seconds.is_finite() || s.st.dur > 0. && seconds >= s.st.dur {
            return None;
        }
        Some(Self {
            file,
            seconds,
            pass,
            sequence,
            rotate: s.st.rotation,
            track,
        })
    }
    // Read the actual selected multi-layer pass. Full-size source floats live
    // only during this conversion; reports contain bounded SDR illustrations.
    fn exr(&self) -> Option<(usize, usize, Vec<u8>)> {
        let src = crate::layers::FloatFrame::read(&self.file, self.pass.as_ref())?;
        let transform = self.sequence?;
        let scale = (1280. / src.width as f64)
            .min(900. / src.height as f64)
            .min(1.);
        let w = (src.width as f64 * scale).max(1.) as usize;
        let h = (src.height as f64 * scale).max(1.) as usize;
        let mut pixels = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                pixels.extend(transform.black(src.rgba(x * src.width / w, y * src.height / h)));
            }
        }
        Some((w, h, pixels))
    }
    fn extract(&self) -> Option<Still> {
        if !self.file.is_file() {
            return None;
        }
        let mut cmd = Command::new(studio::ffmpeg()?);
        cmd.creation_flags(0x08004000)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .args([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-threads",
                "2",
                "-filter_threads",
                "1",
                "-protocol_whitelist",
                "file,pipe",
                "-noautorotate",
            ]);
        let rgb = if self
            .file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exr"))
        {
            let (w, h, data) = self.exr()?;
            cmd.stdin(Stdio::piped()).args([
                "-f",
                "rawvideo",
                "-pixel_format",
                "rgb24",
                "-video_size",
                &format!("{w}x{h}"),
                "-i",
                "pipe:0",
            ]);
            Some(data)
        } else {
            if self.seconds > 0. {
                cmd.args(["-ss", &format!("{:.9}", self.seconds)]);
            }
            cmd.arg("-i").arg(&self.file);
            None
        };
        let rotate = match self.rotate.rem_euclid(360) {
            90 => "transpose=clock,",
            180 => "hflip,vflip,",
            270 => "transpose=cclock,",
            _ => "",
        };
        let filter = format!(
            "{rotate}scale=1280:900:flags=lanczos:force_original_aspect_ratio=decrease:force_divisible_by=2:reset_sar=1"
        );
        let stream = self
            .track
            .map_or_else(|| "0:V:0".into(), |i| format!("0:{i}"));
        cmd.args([
            "-map",
            &stream,
            "-an",
            "-sn",
            "-frames:v",
            "1",
            "-vf",
            &filter,
            "-threads",
            "1",
            "-pix_fmt",
            "yuvj444p",
            "-q:v",
            "3",
            "-c:v",
            "mjpeg",
            "-f",
            "image2pipe",
            "pipe:1",
        ]);
        let mut child = cmd.spawn().ok()?;
        if let Some(bytes) = rgb {
            let mut stdin = child.stdin.take()?;
            if stdin.write_all(&bytes).is_err() {
                drop(stdin);
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
        let output = child.wait_with_output().ok()?;
        if !output.status.success() || !output.stdout.ends_with(&[255, 217]) {
            return None;
        }
        use zune_jpeg::{JpegDecoder, zune_core::bytestream::ZCursor};
        let mut jpg = JpegDecoder::new(ZCursor::new(&output.stdout));
        jpg.decode_headers().ok()?;
        let info = jpg.info()?;
        Some(Still {
            w: info.width as i32,
            h: info.height as i32,
            bytes: output.stdout,
        })
    }
}

pub struct Job {
    done: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
    pub total: usize,
    pub count: usize,
    rx: std::sync::mpsc::Receiver<String>,
}
impl Job {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed)
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel()
    }
}
pub struct Report {
    title: String,
    tc: Timeline,
    fps: f64,
    items: Vec<Note>,
    sources: Vec<Option<Source>>,
}
impl Report {
    pub fn new(s: &Session) -> Option<Self> {
        let tc = s.st.timeline()?;
        let items = s.notes.items.clone();
        let sources = items
            .iter()
            .map(|n| Source::for_note(s, n.frame, tc.seconds(n.frame)))
            .collect();
        Some(Self {
            title: s.title.clone(),
            tc,
            fps: s.st.fps,
            items,
            sources,
        })
    }
    fn write(
        &self,
        out: &mut impl Write,
        done: &AtomicUsize,
        cancel: &AtomicBool,
    ) -> io::Result<usize> {
        let tc = self.tc;
        let total = self.items.len();
        let mut missing = 0;
        let lang = ["zh-CN", "en", "ja", "ko"][crate::locale::language()];
        let title = escape(&self.title);
        write!(
            out,
            r##"<!doctype html><html lang="{lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:; base-uri 'none'; form-action 'none'"><title>{title} · PvPlayer</title><style>{}</style></head><body>
<header><div><svg viewBox="0 0 32 32"><rect width="32" height="32" rx="10" fill="#113e76"/><path d="M12 8L24 16L12 24Z" fill="white" stroke="white" stroke-linejoin="round" stroke-width="2"/></svg><b>PvPlayer</b><small>{}</small></div>
<h1>{title}</h1><div class="meta"><span>{:.3} fps</span><span>{} {total}</span></div></header>
<nav><label><input id="raw" type="checkbox">{}</label><span>{}</span><span>Ctrl + P &nbsp;·&nbsp; {}</span></nav><main>"##,
            include_str!("review.css"),
            tr("审片报告"),
            self.fps,
            tr("批注"),
            tr("隐藏标记"),
            tr("单击截图放大"),
            tr("打印全部或另存为 PDF")
        )?;
        for (i, n) in self.items.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消"));
            }
            let at = tc.seconds(n.frame);
            let end = tc.seconds(n.end);
            let range = if n.frame == n.end {
                String::new()
            } else {
                format!(" – {}", tc.relative().format(end))
            };
            let span = if n.frame == n.end {
                String::new()
            } else {
                format!(" – #{}", n.end)
            };
            write!(out, "<article>")?;
            if let Some(snapshot) = self
                .sources
                .get(i)
                .and_then(Option::as_ref)
                .and_then(Source::extract)
            {
                snapshot.render(out, n)?;
            } else {
                missing += 1;
                write!(
                    out,
                    "<div class=\"missing\">{}</div>",
                    tr("此帧提取失败，保留批注")
                )?;
            }
            write!(
                out,
                r#"<section><div class="stamp"><b>{:02}</b><time>{}{range}</time><small>#{}{span}</small></div><h2>{}</h2>"#,
                i + 1,
                tc.relative().format(at),
                n.frame,
                escape(n.summary())
            )?;
            if tc.sourced || !n.marks.is_empty() {
                write!(out, "<small>")?;
                if tc.sourced {
                    write!(out, "{} {}", tr("源时码"), tc.format(at))?;
                }
                if !n.marks.is_empty() {
                    if tc.sourced {
                        write!(out, " &nbsp; · &nbsp; ")?;
                    }
                    write!(out, "{} {}", tr("标记"), n.marks.len())?;
                }
                write!(out, "</small>")?;
            }
            for (j, reply) in n.replies.iter().enumerate() {
                write!(
                    out,
                    "<p><span>{} {}</span>{}</p>",
                    tr("跟进"),
                    j + 1,
                    escape(reply)
                )?;
            }
            write!(out, "</section></article>")?;
            done.store(i + 1, Ordering::Relaxed);
        }
        write!(
            out,
            "</main><footer><b>PvPlayer</b><small>{}</small></footer></body></html>",
            tr("区间显示起始帧 · 截图仅供定位")
        )?;
        Ok(missing)
    }
    fn save(&self, path: &Path, done: &AtomicUsize, cancel: &AtomicBool) -> io::Result<usize> {
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("html"))
        {
            return Err(io::Error::other("请使用 .html 后缀"));
        }
        notes::atomic_file(path, |file| {
            let mut out = io::BufWriter::new(file);
            let missing = self.write(&mut out, done, cancel)?;
            out.flush()?;
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "已取消"));
            }
            Ok(missing)
        })
    }
    pub fn start(self, path: PathBuf) -> io::Result<Job> {
        let (tx, rx) = std::sync::mpsc::channel();
        let job = Job {
            rx,
            total: self.items.len(),
            count: 0,
            cancel: Arc::default(),
            done: Arc::default(),
        };
        let (done, cancel) = (job.done.clone(), job.cancel.clone());
        std::thread::Builder::new()
            .name("review-export".into())
            .spawn(move || {
                let message = match self.save(&path, &done, &cancel) {
                    Ok(0) => "已导出图文报告 · Ctrl+P 可保存 PDF".into(),
                    Ok(n) => format!("已导出报告 · {n} 张截图提取失败"),
                    Err(e) => e.to_string(),
                };
                let _ = tx.send(message);
            })?;
        Ok(job)
    }
    #[cfg(test)]
    pub fn text_only(title: &str, s: &crate::session::Status, items: &[Note]) -> Option<String> {
        let report = Self {
            title: title.into(),
            tc: s.timeline()?,
            fps: s.fps,
            items: items.to_vec(),
            sources: vec![],
        };
        let mut page = Vec::new();
        report
            .write(&mut page, &AtomicUsize::new(0), &AtomicBool::new(false))
            .ok()?;
        String::from_utf8(page).ok()
    }
}
impl App {
    pub fn report_tick(&mut self) -> bool {
        let Some(job) = self.v.report.as_mut() else {
            return false;
        };
        let count = job.done.load(Ordering::Relaxed);
        let changed = count != job.count;
        job.count = count;
        let msg = match job.rx.try_recv() {
            Ok(msg) => msg,
            Err(std::sync::mpsc::TryRecvError::Empty) => return changed,
            Err(_) => "导出中断".to_string(),
        };
        self.v.report = None;
        self.session.notice = Some(msg);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ink::{Mark, Tool},
        notes::Notebook,
    };
    #[test]
    fn safe_single_file_export() {
        assert_eq!(base64(b"hello"), "aGVsbG8=");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"foo"), "Zm9v");
        let mut b = Notebook::default();
        let mut mark = Mark::new(Tool::Text, 1, [9900, 9900]);
        mark.text = "标题 </text><script>bad()</script>".into();
        b.annotate(1, mark, "意见").unwrap();
        let mut bytes = Vec::new();
        Still {
            w: 960,
            h: 540,
            bytes: b"abc".to_vec(),
        }
        .render(&mut bytes, &b.items[0])
        .unwrap();
        let page = String::from_utf8(bytes).unwrap();
        assert!(
            page.contains("base64,YWJj")
                && page.contains("&lt;script&gt;")
                && !page.contains("<script>")
                && page.contains("popovertarget=\"zoom-1\"")
                && page.matches("data:image/jpeg;base64,").count() == 1
        );
        let temp = std::env::temp_dir().join(format!("pv-cancel-{}.html", std::process::id()));
        std::fs::write(&temp, b"old").unwrap();
        let r = Report {
            title: "Local".into(),
            items: b.items,
            sources: vec![None],
            tc: Timeline::new(24., "").unwrap(),
            fps: 24.,
        };
        assert!(
            r.save(&temp, &AtomicUsize::new(0), &AtomicBool::new(true))
                .is_err()
        );
        assert_eq!(std::fs::read(&temp).unwrap(), b"old");
        assert_eq!(
            r.save(&temp, &AtomicUsize::new(0), &AtomicBool::new(false))
                .unwrap(),
            1
        );
        std::fs::remove_file(temp).unwrap();
    }
    fn source(file: PathBuf, seconds: f64) -> Source {
        Source {
            file,
            seconds,
            pass: None,
            track: None,
            sequence: None,
            rotate: 0,
        }
    }
    #[test]
    #[ignore = "requires FFmpeg and reference media"]
    fn report_media() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples");
        for name in [
            "h264-aac.mp4",
            "alpha-4444.mov",
            "sequence/渲染, shot.png8.1001.png",
            "sequence/渲染, shot.half.1001.exr",
            "sequence/渲染, shot.float.1001.exr",
        ] {
            let mut src = source(root.join(name), 0.);
            src.sequence = Some(ExrTransform {
                mat: crate::sequence::PRIMARIES[0],
                gain: 1.,
                linear: true,
                scene_blend: true,
                premul: true,
            });
            let still = src
                .extract()
                .unwrap_or_else(|| panic!("failed to extract {name}"));
            assert!(still.w <= 1280 && still.h <= 900 && still.bytes.len() > 256);
        }
    }
    #[test]
    #[ignore = "set PV_REPORT_DEMO and PV_REPORT_CLIP to write a local sample"]
    fn report_demo() {
        let Some(dir) = std::env::var_os("PV_REPORT_DEMO").map(PathBuf::from) else {
            return;
        };
        let file = PathBuf::from(std::env::var_os("PV_REPORT_CLIP").unwrap());
        std::fs::create_dir_all(&dir).unwrap();
        let mut b = Notebook::default();
        b.range(1755, 1800, "镜头衔接 · 核对动作落点与边缘过渡")
            .unwrap();
        b.update(3160, "角色轮廓 · 检查亮部细节").unwrap();
        b.update(4986, "画面节奏 · 检查前后帧的亮度变化").unwrap();
        for (f, t, c, pts, label) in [
            (1755, Tool::Box, 1, vec![[2900, 1800], [6650, 8200]], ""),
            (1755, Tool::Arrow, 0, vec![[8500, 3000], [6450, 4250]], ""),
            (1755, Tool::Text, 1, vec![[7110, 1920]], "检查轮廓"),
            (3160, Tool::Oval, 2, vec![[3100, 2100], [6260, 7650]], ""),
            (3160, Tool::Text, 2, vec![[6400, 3850]], "亮部层次"),
            (
                4986,
                Tool::Pen,
                3,
                vec![
                    [2150, 6250],
                    [2410, 5980],
                    [2900, 6030],
                    [3320, 6200],
                    [4100, 6600],
                    [4540, 6620],
                    [5120, 6420],
                    [5720, 6000],
                ],
                "",
            ),
            (4986, Tool::Arrow, 1, vec![[7650, 3600], [5900, 5800]], ""),
        ] {
            b.annotate(
                f,
                Mark {
                    tool: t,
                    ink: c,
                    points: pts,
                    text: label.into(),
                },
                "",
            )
            .unwrap();
        }
        b.reply(1755, "请循环查看这段动作，重点看箭头指向的区域。")
            .unwrap();
        b.reply(3160, "对照前后两帧，保留发丝上的高光层次。")
            .unwrap();
        let sources = b
            .items
            .iter()
            .map(|n| Some(source(file.clone(), (n.frame as f64 - 0.25) / 60.)))
            .collect();
        let r = Report {
            title: "《原神》茜特菈莉 · 审片标注示例".into(),
            tc: Timeline::new(60., "").unwrap(),
            fps: 60.,
            items: b.items,
            sources,
        };
        assert_eq!(
            r.save(
                &dir.join("review-demo.html"),
                &AtomicUsize::new(0),
                &AtomicBool::new(false)
            )
            .unwrap(),
            0
        );
    }
}
