//! Video payload per media second. Never use file throughput (includes audio,
//! subtitles and read-ahead), and never run a second decoder for this panel.
use super::{Status, Value};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::mpsc::{Receiver, TryRecvError, channel},
};

#[derive(Default)]
pub struct Meter {
    stream: Option<usize>,
    pending: Option<Receiver<Option<Index>>>,
    index: Option<Index>,
    kbps: Option<u64>,
}

impl Meter {
    #[cfg(test)]
    pub fn indexed(&self) -> bool {
        self.kbps.is_some()
    }
    pub fn sync_point(&self, base: f64, target: f64) -> Option<f64> {
        self.index.as_ref()?.sync_point(base, target)
    }
    pub fn drag_point(&self, t: f64) -> Option<f64> {
        let keys = &self.index.as_ref()?.sync;
        let i = keys.partition_point(|&p| p <= t);
        let lo = *keys.get(i.checked_sub(1)?)?;
        let hi = keys
            .get(i)
            .copied()
            .unwrap_or(self.index.as_ref()?.duration);
        // Leave short GOPs and local fine adjustments on the original frames.
        if hi - lo < 1. || hi - lo > 24. {
            return None;
        }
        Some(if i < keys.len() && hi - t < t - lo {
            hi
        } else {
            lo
        })
    }
    pub fn tick(
        &mut self,
        visible: bool,
        path: Option<&Path>,
        st: &Status,
        dragging: bool,
        fast_jump: bool,
    ) -> bool {
        // Share one bounded moov read with the bitrate meter. Skip all media
        // payloads, including for multigigabyte files with moov at the end.
        let stream = (path.is_some() && (visible || fast_jump))
            .then(|| {
                st.tracks
                    .iter()
                    .find(|t| {
                        t.get("type").and_then(Value::string) == Some("video")
                            && t.get("selected").is_some_and(Value::flag)
                            && !t.get("external").is_some_and(Value::flag)
                            && !t.get("image").is_some_and(Value::flag)
                    })?
                    .get("ff-index")?
                    .int()?
                    .try_into()
                    .ok()
            })
            .flatten();
        let old = self.kbps;
        // Session resets the meter at every file change. Dropping the receiver
        // also prevents late results for a previous track from being applied.
        if self.stream != stream {
            *self = Self::default();
        }
        if let Some(id) = stream
            && self.stream.is_none()
            && !dragging
            && let Some(path) = path
        {
            self.stream = stream;
            if path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| {
                    ["mp4", "mov", "m4v", "3gp", "3g2", "qt"]
                        .iter()
                        .any(|x| ext.eq_ignore_ascii_case(x))
                })
            {
                let path = path.to_owned();
                let (tx, rx) = channel();
                if std::thread::Builder::new()
                    .name("video-rate".into())
                    .spawn(move || {
                        let _ = tx.send(read_index(&path, id));
                    })
                    .is_ok()
                {
                    self.pending = Some(rx);
                }
            }
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(index) => {
                    self.pending = None;
                    self.index = index;
                }
                Err(TryRecvError::Disconnected) => self.pending = None,
                Err(TryRecvError::Empty) => (),
            }
        }
        self.kbps = self
            .index
            .as_ref()
            .filter(|_| visible)
            .and_then(|idx| idx.at(st.time()));
        old != self.kbps
    }

    pub fn label(&self, st: &Status) -> String {
        self.kbps
            .map_or_else(|| st.bitrate(0), |n| format!("{n} Kbps"))
    }
}

// 100 ms steps, up to 500 ms of packets. Bin by presentation time so
// frames reordered by a B-frame codec end up at the right playhead position.
struct Index {
    sync: Vec<f64>,
    bins: Vec<u64>,
    duration: f64,
}
impl Index {
    // Direction matters when the entire configured step fits in one GOP.
    // Never land on the same sync sample twice or bounce to the wrong side.
    fn sync_point(&self, base: f64, target: f64) -> Option<f64> {
        if target <= 0. || !base.is_finite() || !target.is_finite() || target == base {
            return None;
        }
        let margin = 0.25f64.min((target - base).abs() * 0.5);
        let k = if target > base {
            &self.sync[self.sync.partition_point(|&t| t <= base + margin)..]
        } else {
            &self.sync[..self.sync.partition_point(|&t| t < base - margin)]
        };
        let i = k.partition_point(|&t| t < target);
        [i.checked_sub(1).and_then(|n| k.get(n)), k.get(i)]
            .into_iter()
            .flatten()
            .copied()
            .min_by(|a, b| (a - target).abs().total_cmp(&(b - target).abs()))
            .filter(|&t| (t - target).abs() <= 12.)
    }
    fn at(&self, seconds: f64) -> Option<u64> {
        if !seconds.is_finite() || seconds < 0. || seconds > self.duration + 0.001 {
            return None;
        }
        let end = ((seconds * 10.).floor() as usize + 1).min(self.bins.len());
        let start = end.saturating_sub(5);
        let bytes: u64 = self.bins.get(start..end)?.iter().sum();
        let span = self.duration.min(end as f64 / 10.) - start as f64 / 10.;
        (span > 0. && bytes > 0).then(|| (bytes as f64 * 0.008 / span).round() as u64)
    }
}

fn u32_at(s: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(s.get(i..i + 4)?.try_into().ok()?))
}

fn header(s: &[u8], remaining: u64) -> Option<(u64, u64)> {
    let (size, skip) = match u32_at(s, 0)? {
        0 => (remaining, 8),
        1 => (u64::from_be_bytes(s.get(8..16)?.try_into().ok()?), 16),
        n => (n as u64, 8),
    };
    (skip <= size && size <= remaining).then_some((size, skip))
}

fn children(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let (size, skip) = header(data, data.len() as u64)?;
        let (b, rest) = data.split_at(size as usize);
        data = rest;
        Some((&b[4..8], &b[skip as usize..]))
    })
}
fn child<'a>(data: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    children(data)
        .find(|(name, _)| *name == tag)
        .map(|(_, payload)| payload)
}

// Skip mdat even for multi-GB ProRes files. Bound allocations and parsing
// work on untrusted inputs. Unsupported or incomplete tables fall back to mpv.
fn read_index(path: &Path, stream: usize) -> Option<Index> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut offset = 0;
    for _ in 0..256 {
        let mut buf = [0; 16];
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.read_exact(&mut buf).ok()?;
        let (size, skip) = header(&buf, len - offset)?;
        if &buf[4..8] == b"moov" {
            if size > 32 * 1024 * 1024 {
                return None;
            }
            file.seek(SeekFrom::Start(offset + skip)).ok()?;
            let mut data = vec![0; (size - skip) as usize];
            file.read_exact(&mut data).ok()?;
            return parse(&data, stream);
        }
        offset += size;
    }
    None
}

fn runs(table: &[u8], samples: usize) -> Option<impl Iterator<Item = u32> + '_> {
    let n = u32_at(table, 4)? as usize;
    let entries = table
        .get(8..8 + n.min(samples) * 8)?
        .as_chunks::<8>()
        .0
        .iter();
    if n > samples
        || entries
            .clone()
            .map(|r| u32_at(r, 0).unwrap() as u64)
            .sum::<u64>()
            != samples as u64
    {
        return None;
    }
    Some(
        entries.flat_map(|r| {
            std::iter::repeat_n(u32_at(r, 4).unwrap(), u32_at(r, 0).unwrap() as usize)
        }),
    )
}

fn parse(moov: &[u8], stream: usize) -> Option<Index> {
    if child(moov, b"mvex").is_some() {
        return None;
    }
    let (_, track) = children(moov)
        .filter(|(tag, _)| *tag == b"trak")
        .nth(stream)?;
    let media = child(track, b"mdia")?;
    if child(media, b"hdlr")?.get(8..12)? != b"vide" {
        return None;
    }
    let mdhd = child(media, b"mdhd")?;
    let scale = u32_at(
        mdhd,
        match mdhd.first()? {
            0 => 12,
            1 => 20,
            _ => return None,
        },
    )? as i64;
    if scale == 0 {
        return None;
    }
    let origin = if let Some(edits) = child(track, b"edts").and_then(|v| child(v, b"elst")) {
        // Complex edits may repeat or shift the timeline. Leave those to mpv.
        if u32_at(edits, 4)? != 1 {
            return None;
        }
        let (start, rate) = match edits.first()? {
            0 => (u32_at(edits, 12)? as i32 as i64, 16),
            1 => (i64::from_be_bytes(edits.get(16..24)?.try_into().ok()?), 24),
            _ => return None,
        };
        if start < 0 || u32_at(edits, rate)? != 65536 {
            return None;
        }
        start
    } else {
        0
    };
    let table = child(child(media, b"minf")?, b"stbl")?;
    let sizes = child(table, b"stsz")?;
    let fixed = u32_at(sizes, 4)?;
    let count = u32_at(sizes, 8)? as usize;
    if !(1..=4_000_000).contains(&count) {
        return None;
    }
    let durations = runs(child(table, b"stts")?, count)?;
    let ctts = child(table, b"ctts");
    let mut offsets = match ctts {
        Some(s) if matches!(s.first(), Some(0 | 1)) => Some(runs(s, count)?),
        Some(_) => return None,
        None => None,
    };
    let signed = ctts.is_some_and(|s| s[0] == 1);
    let mut sync = Vec::new();
    let mut samples = child(table, b"stss").and_then(|stss| {
        let n = u32_at(stss, 4)? as usize;
        if n > count || n > 250_000 {
            return None;
        }
        let values = stss
            .get(8..8 + n * 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_be_bytes(*b) as usize);
        let mut prev = 0;
        values
            .clone()
            .all(|v| {
                let ok = v > prev && v <= count;
                prev = v;
                ok
            })
            .then_some(values.peekable())
    });
    let mut bins = Vec::new();
    let (mut dts, mut end) = (0i64, 0i64);
    for (i, delta) in durations.enumerate() {
        let offset = match &mut offsets {
            Some(it) => it.next()?,
            None => 0,
        };
        let pts =
            dts + if signed {
                offset as i32 as i64
            } else {
                offset as i64
            } - origin;
        dts += delta as i64;
        if let Some(list) = &mut samples
            && list.peek() == Some(&(i + 1))
        {
            list.next();
            if pts >= 0 {
                sync.push(pts as f64 / scale as f64);
            }
        }
        if pts < 0 {
            continue;
        }
        let bin = pts * 10 / scale;
        if bin >= 864_000 {
            return None;
        }
        let size = if fixed > 0 {
            fixed
        } else {
            u32_at(sizes, 12 + 4 * i)?
        };
        if bin as usize >= bins.len() {
            bins.resize(bin as usize + 1, 0u64);
        }
        bins[bin as usize] += size as u64;
        end = end.max(pts + delta as i64);
    }
    let duration = end as f64 / scale as f64;
    if duration <= 0. || duration > 86400. {
        return None;
    }
    bins.resize(((end * 10 + scale - 1) / scale) as usize, 0);
    if !sync.is_sorted() {
        sync.clear();
    }
    Some(Index {
        bins,
        duration,
        sync,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_uses_actual_span_and_rewinds() {
        let i = Index {
            bins: vec![10_000, 20_000, 30_000, 40_000, 50_000, 60_000, 70_000],
            duration: 0.65,
            sync: Vec::new(),
        };
        assert_eq!(i.at(0.), Some(800));
        assert_eq!(i.at(0.4), Some(2400));
        assert_eq!(i.at(0.5), Some(3200));
        assert_eq!(i.at(0.65), Some(4444));
        assert_eq!(i.at(0.19), Some(1200));
        assert_eq!(i.at(f64::NAN), None);
        assert_eq!(i.at(3.), None);
    }

    #[test]
    fn long_gop_navigation_is_directional_and_bounded() {
        let i = Index {
            bins: Vec::new(),
            duration: 33.,
            sync: vec![0., 10.427, 20.854, 31.281],
        };
        assert_eq!(i.sync_point(0., 5.), Some(10.427));
        assert_eq!(i.sync_point(10.428, 5.428), Some(0.));
        assert_eq!(i.sync_point(31.281, 32.), None);
        let m = Meter {
            index: Some(i),
            ..Default::default()
        };
        assert_eq!(m.drag_point(4.), Some(0.));
        assert_eq!(m.drag_point(6.), Some(10.427));
        assert_eq!(m.drag_point(32.8), Some(31.281));
    }
    #[test]
    fn invalid_indexes_fall_back() {
        assert!(header(&[0, 0, 0, 4, 0, 0, 0, 0], 8).is_none());
        assert!(header(&[0, 0, 0, 1, 0, 0, 0, 0], 8).is_none());
        assert!(runs(&[0, 0, 0, 0, 0, 0, 0, 1, 255, 255, 255, 255, 0, 0, 0, 1], 1).is_none());
        let st = Status {
            rates: [2_000_000., 0.],
            ..Default::default()
        };
        let mut meter = Meter {
            stream: Some(0),
            kbps: Some(123),
            ..Default::default()
        };
        assert!(meter.tick(false, None, &st, false, false));
        assert_eq!(meter.label(&st), "2000 Kbps");
    }

    #[test]
    #[ignore = "requires sample MP4/MOV and ffprobe"]
    fn compare_to_video_packets() {
        use std::process::Command;
        for file in [
            "stress/scrub60.mp4",
            "stress/scrub60.mov",
            "h264-aac.mp4",
            "alpha-4444.mov",
            "stress/pv98.mp4",
        ] {
            let path = Path::new("samples").join(file);
            let started = std::time::Instant::now();
            let idx = read_index(&path, 0).unwrap_or_else(|| panic!("no index {file}"));
            let elapsed = started.elapsed();
            let out = Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    "v:0",
                    "-show_entries",
                    "packet=pts_time,size",
                    "-of",
                    "csv=p=0",
                ])
                .arg(path)
                .output()
                .unwrap();
            assert!(out.status.success());
            let mut expected = vec![0u64; idx.bins.len()];
            for row in std::str::from_utf8(&out.stdout).unwrap().lines() {
                let Some((pts, tail)) = row.split_once(',') else {
                    continue;
                };
                let pts = pts.parse::<f64>().unwrap();
                if pts < 0. {
                    continue;
                }
                expected[(pts * 10.).floor() as usize] +=
                    tail.split(',').next().unwrap().parse::<u64>().unwrap();
            }
            let changes = (1..expected.len())
                .filter(|&n| idx.at(n as f64 / 10.) != idx.at((n - 1) as f64 / 10.))
                .count();
            eprintln!(
                "{file}: {elapsed:?} for {} bins, {changes} rate changes",
                expected.len()
            );
            for (n, &bytes) in expected.iter().enumerate() {
                assert_eq!(bytes, idx.bins[n], "{file} bucket {n}");
            }
        }
    }
}
