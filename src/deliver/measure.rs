//! Single-pass video and first-track audio analysis, with bounded output.
//! Images use uncomposited samples. No display LUT or player adjustments.
use super::{
    Audit, Ordering, Path, Stdio, direct, io, layers, review_tools, sequence, spec, studio,
};
use spec::Metric::{self, *};
use std::{io::Read, sync::atomic::AtomicU64};

type Progress<'a> = &'a mut dyn FnMut(Option<f64>) -> io::Result<()>;

pub(super) fn inspect(
    path: &Path,
    fps: Option<f64>,
    pass: Option<&layers::Pass>,
    progress: Progress<'_>,
) -> Audit {
    let mut audit = Audit::default();
    let still = sequence::image(path);
    let result = if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exr"))
    {
        exr_pixels(path, pass, &mut audit, progress)
    } else {
        spec::metadata(path).and_then(|raw| {
            audit.facts = spec::parse_metadata(&raw, still)?;
            audit.raw = raw;
            if still {
                image_pixels(path, &mut audit, progress)
            } else {
                av(path, &mut audit, progress)
            }
        })
    };
    if let Err(e) = result {
        audit.review.push(format!("未完成检查 · {e}"));
    }
    if let Some(rate) = fps {
        audit.facts.insert(Fps, rate.to_string());
    }
    audit
}

#[derive(Default)]
struct Hit {
    count: usize,
    first: (usize, usize),
}
impl Hit {
    fn add(&mut self, x: usize, y: usize) {
        if self.count == 0 {
            self.first = (x, y)
        }
        self.count += 1;
    }
    fn label(&self, name: &str) -> String {
        if self.count == 0 {
            return format!("{name} 0");
        }
        format!(
            "{name} {}，首处 ({}, {})",
            self.count, self.first.0, self.first.1
        )
    }
}

#[derive(Default)]
struct Counts {
    bad: Hit,
    low: Hit,
    high: Hit,
    alpha_out: Hit,
    residue: Hit,
    semi: usize,
    clear: usize,
}
impl Counts {
    fn pixel(&mut self, x: usize, y: usize, [r, g, b, a]: [f32; 4]) {
        if !(r.is_finite() && g.is_finite() && b.is_finite() && a.is_finite()) {
            self.bad.add(x, y);
            return;
        }
        if a == 0. {
            self.clear += 1;
            if r != 0. || g != 0. || b != 0. {
                self.residue.add(x, y)
            }
        } else if !(0. ..=1.).contains(&a) {
            self.alpha_out.add(x, y)
        } else if a < 1. {
            self.semi += 1
        }
        if r < 0. || g < 0. || b < 0. {
            self.low.add(x, y)
        }
        if r > 1. || g > 1. || b > 1. {
            self.high.add(x, y)
        }
    }
    fn record(&self, audit: &mut Audit, data: bool) {
        for (name, hit, needs_review) in [
            ("非有限值", &self.bad, true),
            ("Alpha 越界", &self.alpha_out, true),
            ("透明区 RGB 残留", &self.residue, true),
            ("负值", &self.low, !data),
            ("RGB 超过 1 的像素", &self.high, false),
        ] {
            let text = hit.label(name);
            if hit.count != 0 && needs_review {
                audit.review.push(text);
            } else {
                audit.notes.push(text);
            }
        }
        audit
            .notes
            .push(format!("全透明 {} · 半透明 {}", self.clear, self.semi));
    }
}

fn exr_pixels(
    path: &Path,
    selected: Option<&layers::Pass>,
    audit: &mut Audit,
    progress: Progress<'_>,
) -> io::Result<()> {
    use crate::exr_color::{Origin, Source};
    use exr::prelude::{MetaData, SampleType};
    let meta = MetaData::read_from_file(path, false)
        .map_err(|_| io::Error::other("无法读取 EXR 文件头"))?;
    let passes = layers::passes(&meta.headers);
    let pass = match selected {
        Some(s) => passes.iter().find(|p| p.part == s.part && p.name == s.name),
        None => passes.first(),
    }
    .ok_or_else(|| io::Error::other("EXR 缺少所选图层或通道不支持"))?;
    let header = &meta.headers[pass.part];
    let alpha = pass.channels.len() == 4;
    let mut types = Vec::new();
    for channel in &pass.channels {
        let c = header
            .channels
            .list
            .iter()
            .find(|c| c.name.to_string() == *channel)
            .ok_or(io::ErrorKind::InvalidData)?;
        types.push(match c.sample_type {
            SampleType::F16 => "16f",
            SampleType::F32 => "32f",
            SampleType::U32 => "32u",
        });
    }
    let format = if pass.is_data() {
        "data"
    } else if alpha {
        "rgba"
    } else {
        "rgb"
    };
    let depth = if types.iter().all(|x| *x == types[0]) {
        types[0].to_owned()
    } else {
        types.join("/")
    };
    audit.facts.extend([
        (Width, pass.size.x().to_string()),
        (Height, pass.size.y().to_string()),
        (Codec, "exr".into()),
        (Format, format!("{format}{depth}")),
        (Alpha, if alpha { "yes" } else { "no" }.into()),
    ]);
    audit.notes.push(format!(
        "EXR · Part {} · 图层 {} · 通道 {}",
        pass.part + 1,
        pass.name,
        pass.channels.join(" / ")
    ));
    let source = Source::header(header);
    match source.origin {
        Origin::Id | Origin::Chroma => {
            let name = [
                "bt709",
                "acescg",
                "aces2065-1",
                "smpte432",
                "bt2020",
                "adobe-rgb",
            ][source.prim];
            audit.facts.insert(Primaries, name.into());
            if source.origin == Origin::Id {
                audit.facts.insert(
                    Transfer,
                    if source.srgb {
                        "iec61966-2-1"
                    } else {
                        "linear"
                    }
                    .into(),
                );
            }
        }
        Origin::Conflicting => audit.review.push("EXR 色彩 ID 与原色坐标冲突".into()),
        Origin::Unknown => audit.review.push("EXR 含未识别的色彩标记".into()),
        _ => {}
    }
    let frame = layers::FloatFrame::read(path, Some(pass))
        .ok_or_else(|| io::Error::other("EXR 图层解码失败或超过 256 MiB"))?;
    let mut counts = Counts::default();
    for y in 0..frame.height {
        if y % 64 == 0 {
            progress(None)?
        }
        for x in 0..frame.width {
            counts.pixel(x, y, frame.rgba(x, y))
        }
    }
    counts.record(audit, pass.is_data());
    Ok(())
}

fn image_pixels(path: &Path, audit: &mut Audit, progress: Progress<'_>) -> io::Result<()> {
    let dimension = |metric| {
        audit
            .facts
            .get(&metric)
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| (1..=65536).contains(n))
            .ok_or_else(|| io::Error::other("图片尺寸无效或过大"))
    };
    let (w, h) = (dimension(Width)?, dimension(Height)?);
    let pix = audit.facts.get(&Format).map(String::as_str).unwrap_or("");
    // Keep native PNG integer words, including the least significant bit of alpha.
    let (out, stride) = match pix {
        "rgba64be" => ("+rgba64be", 8),
        "rgb48be" => ("+rgb48be", 6),
        "ya16be" => ("+ya16be", 4),
        "gray16be" => ("+gray16be", 2),
        _ => ("rgba", 4),
    };
    let mut child = direct()?
        .args(["-xerror", "-noautorotate", "-filter_threads", "1", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-an",
            "-sn",
            "-pix_fmt",
            out,
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut counts = Counts::default();
    let mut row = vec![0u8; w * stride];
    let mut first_residue = None;
    let mut alpha_limits = (u16::MAX, 0);
    let mut pipe = child.stdout.take().unwrap();
    let read = (|| -> io::Result<()> {
        for y in 0..h {
            if y % 64 == 0 {
                progress(None)?
            }
            pipe.read_exact(&mut row)?;
            for (x, p) in row.chunks_exact(stride).enumerate() {
                let rgba = if out == "rgba" {
                    [p[0], p[1], p[2], p[3]].map(|v| v as f32 / 255.)
                } else {
                    let n = |i: usize| u16::from_be_bytes([p[i], p[i + 1]]);
                    let raw = match stride {
                        8 => [n(0), n(2), n(4), n(6)],
                        6 => [n(0), n(2), n(4), u16::MAX],
                        4 => [n(0), n(0), n(0), n(2)],
                        _ => [n(0), n(0), n(0), u16::MAX],
                    };
                    alpha_limits.0 = alpha_limits.0.min(raw[3]);
                    alpha_limits.1 = alpha_limits.1.max(raw[3]);
                    if first_residue.is_none() && raw[3] == 0 && raw[..3] != [0, 0, 0] {
                        first_residue = Some(raw)
                    }
                    raw.map(|word| word as f32 / 65535.)
                };
                counts.pixel(x, y, rgba);
            }
        }
        if pipe.read(&mut [0])? != 0 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(())
    })();
    drop(pipe);
    if read.is_err() {
        let _ = child.kill();
    }
    if !child.wait()?.success() || read.is_err() {
        return Err(io::Error::other("图像解码失败或像素不完整"));
    }
    if pix == "pal8" && (counts.clear > 0 || counts.semi > 0) {
        audit.facts.insert(Alpha, "yes".into());
    }
    if matches!(out, "+rgba64be" | "+ya16be") {
        audit.notes.push(format!(
            "Alpha 原始范围 {} ~ {} / 65535",
            alpha_limits.0, alpha_limits.1
        ));
    }
    if let Some(raw) = first_residue {
        audit
            .notes
            .push(format!("首处透明残留 RGBA 原始值 {raw:?}"));
    }
    audit.notes.push(
        if out == "rgba" {
            "8 位 RGBA 采样"
        } else {
            "16 位原始整数采样"
        }
        .into(),
    );
    counts.record(audit, false);
    Ok(())
}

fn levels(log: &str) -> Option<[(Metric, String); 3]> {
    let (_, summary) = log.rsplit_once("Summary:")?;
    let read = |key: &str| {
        let s = summary
            .lines()
            .find_map(|l| l.trim().strip_prefix(key))?
            .split_whitespace()
            .next()?;
        let v = s.parse::<f64>().ok()?;
        (v.is_finite() || key == "Peak:" && v == f64::NEG_INFINITY).then(|| s.to_string())
    };
    Some([
        (Loudness, read("I:")?),
        (Lra, read("LRA:")?),
        (Peak, read("Peak:")?),
    ])
}

fn log_tail(mut pipe: impl Read) -> io::Result<String> {
    let mut log = Vec::with_capacity(32768);
    let mut buf = [0u8; 8192];
    loop {
        let n = pipe.read(&mut buf)?;
        if n == 0 {
            return Ok(String::from_utf8_lossy(&log).into_owned());
        }
        log.extend_from_slice(&buf[..n]);
        if log.len() > 24576 {
            log.drain(..8192);
        }
    }
}

#[derive(Default)]
struct Scan {
    count: usize,
    events: Vec<review_tools::Issue>,
}
fn detect(mut reader: impl Read, fps: f64, frames: &AtomicU64) -> io::Result<Scan> {
    let mut scan = Scan::default();
    let mut detector = review_tools::Detector::default();
    let mut frame = [0u8; 2304];
    let mut i = 0;
    loop {
        let size = reader.read(&mut frame)?;
        if size == 0 {
            break;
        }
        reader.read_exact(&mut frame[size..])?;
        if let Some(issue) = detector.push(&frame, i, fps) {
            scan.count += 1;
            if scan.events.len() < 200 {
                scan.events.push(issue)
            }
        }
        i += 1;
        frames.store(i, Ordering::Relaxed);
    }
    if i == 0 {
        return Err(io::Error::other("未读到视频帧"));
    }
    Ok(scan)
}

fn av(path: &Path, audit: &mut Audit, progress: Progress<'_>) -> io::Result<()> {
    let fps = audit
        .facts
        .get(&Fps)
        .and_then(|s| spec::rate(s))
        .filter(|n| (0.1..=240.).contains(n));
    let audio = audit.facts.get(&Audio).is_some_and(|a| a == "yes");
    let mut cmd = studio::command(path)?;
    cmd.args(["-xerror", "-nostats"]);
    if let Some(rate) = fps {
        cmd.args([
            "-map",
            "0:V:0",
            "-an",
            "-sn",
            "-vf",
            &format!("setpts=PTS-STARTPTS,fps={rate:.8},scale=64:36:flags=area,format=gray"),
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ]);
    } else if audit.facts.contains_key(&Width) {
        audit
            .review
            .push("帧率未知或不在 0.1–240 fps 范围内，未检测黑帧和闪变".into());
    }
    if audio {
        cmd.args([
            "-loglevel",
            "info",
            "-map",
            "0:a:0",
            "-af",
            "ebur128=peak=true:framelog=verbose",
            "-f",
            "null",
            "-",
        ])
        .stderr(Stdio::piped());
    } else if fps.is_none() {
        return Ok(());
    }
    let mut child = cmd.spawn()?;
    let frames = AtomicU64::new(0);
    // Drain both streams while polling cancellation, including long audio-only
    // tails, corrupt input and videos waiting for their first decoded frame.
    let (scan, log) = std::thread::scope(|scope| -> io::Result<_> {
        let scan = fps.map(|rate| {
            let pipe = child.stdout.take().unwrap();
            let frames = &frames;
            scope.spawn(move || detect(pipe, rate, frames))
        });
        let log = child
            .stderr
            .take()
            .map(|pipe| scope.spawn(move || log_tail(pipe)));
        loop {
            let time = fps.map(|v| frames.load(Ordering::Relaxed) as f64 / v);
            match progress(time).and_then(|()| child.try_wait()) {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => return Err(io::Error::other("音视频解码失败，无法完整测量")),
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(e);
                }
            }
        }
        let scan = scan
            .map(|s| s.join().map_err(|_| io::Error::other("画面分析失败"))?)
            .transpose()?;
        let log = log
            .map(|s| s.join().map_err(|_| io::Error::other("响度分析失败"))?)
            .transpose()?;
        Ok((scan, log))
    })?;
    if let Some(scan) = scan {
        let n = frames.load(Ordering::Relaxed);
        audit
            .notes
            .push(format!("黑帧与闪变 · {n} 个采样帧 · {} 处候选", scan.count));
        for (seconds, kind) in scan.events {
            let ms = (seconds * 1000.).round() as u64;
            audit.review.push(format!(
                "{:02}:{:02}:{:02}.{:03}　{kind}",
                ms / 3600000,
                ms / 60000 % 60,
                ms / 1000 % 60,
                ms % 1000
            ));
        }
        if scan.count > 200 {
            audit
                .review
                .push(format!("共 {} 处，仅列出前 200 处", scan.count))
        }
    }
    if let Some(log) = log {
        record_levels(audit, &log);
    }
    Ok(())
}

fn record_levels(audit: &mut Audit, log: &str) {
    let Some(values) = levels(log) else {
        audit.review.push("未取得第一音轨的完整响度和真峰值".into());
        return;
    };
    // EBU R128 returns the same -70 sentinel for silence and for clips
    // without a qualifying 400 ms block. Do not grade that as a reading.
    let unavailable = values[0].1 == "-70.0"
        && log
            .rsplit_once("Summary:")
            .and_then(|(_, s)| s.lines().find_map(|l| l.trim().strip_prefix("Threshold:")))
            .and_then(|s| s.split_whitespace().next())
            == Some("0.0");
    audit.facts.extend(values);
    if unavailable {
        audit.facts.remove(&Loudness);
        audit.facts.remove(&Lra);
        audit.review.push(
            if audit.facts[&Peak] == "-inf" {
                "第一音轨为静音，无法测量综合响度"
            } else {
                "第一音轨过短或低于测量门限，无法测量综合响度"
            }
            .into(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_and_short_audio_are_not_graded_at_minus_seventy() {
        for (peak, reason) in [("-inf", "静音"), ("-18.0", "过短")] {
            let mut audit = Audit::default();
            record_levels(
                &mut audit,
                &format!(
                    "Summary:\n I: -70.0 LUFS\n Threshold: 0.0 LUFS\n LRA: 0.0 LU\n Peak: {peak} dBFS"
                ),
            );
            assert!(!audit.facts.contains_key(&Loudness));
            assert_eq!(audit.facts[&Peak], peak);
            assert!(audit.review[0].contains(reason))
        }
    }

    #[test]
    fn partial_frame_cannot_pass_and_event_storage_is_bounded() {
        let frames = AtomicU64::default();
        assert!(detect(&[0; 2305][..], 24., &frames).is_err());
        let alternating = [0u8, 255].map(|v| [v; 2304]).concat().repeat(220);
        let scan = detect(alternating.as_slice(), 24., &frames).unwrap();
        assert!(scan.count > 200);
        assert_eq!(scan.events.len(), 200);
        assert_eq!(frames.load(Ordering::Relaxed), 440);
    }
}
