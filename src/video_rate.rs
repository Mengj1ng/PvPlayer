//! Video payload per media second. Never use file throughput (includes audio,
//! subtitles and read-ahead), and never run a second decoder for this panel.
use super::{Status, Value};
#[path = "sparse.rs"]
pub(crate) mod sparse;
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
    pub(crate) fn sync_samples(&self) -> Option<&sparse::Samples> {
        self.index.as_ref()?.samples.as_ref()
    }
    #[cfg(test)]
    pub fn indexed(&self) -> bool {
        self.kbps.is_some()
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
        fast_drag: bool,
    ) -> bool {
        // Share one bounded moov read with the bitrate meter. Skip all media
        // payloads, including for multigigabyte files with moov at the end.
        let stream = (path.is_some() && (visible || fast_drag))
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
    samples: Option<sparse::Samples>,
    sync: Vec<f64>,
    bins: Vec<u64>,
    duration: f64,
}
impl Index {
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

// Only a small prefix is available for decoder selection. A container may
// extend beyond the prefix, but every field used below must be present.
fn prefix<'a>(mut data: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    while !data.is_empty() {
        let (size, skip) = header(data, u64::MAX)?;
        let end = usize::try_from(size).ok()?;
        if data.get(4..8)? == tag {
            return data.get(skip as usize..end.min(data.len()));
        }
        data = data.get(end..)?;
    }
    None
}

// Read only the metadata prefix, never scan media packets looking for a
// codec tag. Ignore ambiguous descriptions, remote paths and tiny clips.
pub(super) fn production_mov(path: &Path) -> Option<super::drive::Movie> {
    if !path.extension()?.eq_ignore_ascii_case("mov") || !local_disk(path) {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let bytes = file.metadata().ok()?.len();
    if bytes < 96 << 20 {
        return None;
    }
    let mut data = [0; 16384];
    let n = moov(&mut file, bytes, 12)?.min(data.len());
    file.read_exact(&mut data[..n]).ok()?;
    movie_header(&data[..n], bytes)
}

fn movie_header(mut data: &[u8], bytes: u64) -> Option<super::drive::Movie> {
    // Audio / timecode tracks can precede the video.
    while !data.is_empty() {
        let (size, skip) = header(data, u64::MAX)?;
        let end = usize::try_from(size).ok()?;
        if data.get(4..8)? == b"trak" {
            let track = data.get(skip as usize..end.min(data.len()))?;
            let mdia = prefix(track, b"mdia")?;
            if child(mdia, b"hdlr")?.get(8..12)? == b"vide" {
                let mdhd = child(mdia, b"mdhd")?;
                let (scale, ticks) = match mdhd.first()? {
                    0 => (u32_at(mdhd, 12)?, u32_at(mdhd, 16)? as u64),
                    1 => (
                        u32_at(mdhd, 20)?,
                        u64::from_be_bytes(mdhd.get(24..32)?.try_into().ok()?),
                    ),
                    _ => return None,
                };
                let seconds = ticks as f64 / scale as f64;
                let table = prefix(prefix(mdia, b"minf")?, b"stbl")?;
                let desc = child(table, b"stsd")?;
                if u32_at(desc, 4)? != 1 || !(1.0..=86400.).contains(&seconds) {
                    return None;
                }
                let (codec, entry) = children(desc.get(8..)?).next()?;
                let size = u32_at(entry, 24)?;
                let pixels = (size >> 16) as u64 * (size & 65535) as u64;
                let cine = match codec {
                    b"CFHD" | b"cfhd" => true,
                    b"ap4h" | b"ap4x" | b"apch" | b"apcn" | b"apcs" | b"apco" | b"AVdn"
                    | b"AVdh" | b"rle " => false,
                    _ => return None,
                };
                let rate = bytes as f64 / seconds / 1048576.;
                return (pixels >= 2560 * 1440 && rate >= 48.).then_some(super::drive::Movie {
                    cine,
                    prores: codec.starts_with(b"ap"),
                    pixels,
                    seconds,
                    rate,
                });
            }
        }
        data = data.get(end..)?;
    }
    None
}

fn baseline_gop(data: &[u8]) -> Option<bool> {
    let mdia = prefix(prefix(data, b"trak")?, b"mdia")?;
    let mdhd = child(mdia, b"mdhd")?;
    let scale = u32_at(
        mdhd,
        match mdhd.first()? {
            0 => 12,
            1 => 20,
            _ => return None,
        },
    )?;
    let table = prefix(prefix(mdia, b"minf")?, b"stbl")?;
    let avc = child(child(table, b"stsd")?.get(8..)?, b"avc1")?;
    let size = u32_at(avc, 24)?;
    let width = size >> 16;
    let height = size & 65535;
    let stts = child(table, b"stts")?;
    let delta = u32_at(stts, 12)?;
    let sync = prefix(table, b"stss")?;
    let gap = u32_at(sync, 12)?.checked_sub(u32_at(sync, 8)?)?;
    Some(
        child(avc.get(78..)?, b"avcC")?.get(..2)? == [1, 66]
            && (2560..=4096).contains(&width)
            && (720..=2160).contains(&height)
            && u32_at(stts, 4)? == 1
            && delta > 0
            && scale > 0
            && scale as f64 / delta as f64 <= 30.
            && gap >= 120
            && u32_at(sync, 4)? >= 2,
    )
}

// Long reference chains in 4K AVC Baseline are expensive to feed one
// packet at a time through D3D11. Select frame threading before load only.
pub(super) fn threaded_seek(path: &Path) -> bool {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
        || !std::thread::available_parallelism().is_ok_and(|n| n.get() >= 16)
    {
        return false;
    }
    if !local_disk(path) {
        return false;
    }
    let probe = || {
        let mut file = File::open(path).ok()?;
        let len = file.metadata().ok()?.len();
        if len < 512 << 20 {
            return None;
        }
        let mut head = [0; 8192];
        let n = moov(&mut file, len, 6)?.min(head.len());
        file.read_exact(&mut head[..n]).ok()?;
        baseline_gop(&head[..n])
    };
    probe() == Some(true)
}

fn local_disk(path: &Path) -> bool {
    let Some(std::path::Component::Prefix(p)) = path.components().next() else {
        return false;
    };
    let (std::path::Prefix::Disk(letter) | std::path::Prefix::VerbatimDisk(letter)) = p.kind()
    else {
        return false;
    };
    let root = [letter as u16, 58, 92, 0];
    unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) == 3 }
}

// Skip mdat even for multi-GB ProRes files. Bound allocations and parsing
// work on untrusted inputs. Unsupported or incomplete tables fall back to mpv.
fn read_index(path: &Path, stream: usize) -> Option<Index> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut data = vec![0; moov(&mut file, len, 256)?];
    file.read_exact(&mut data).ok()?;
    parse(&data, stream)
}
fn moov(file: &mut File, len: u64, limit: usize) -> Option<usize> {
    let mut offset = 0;
    for _ in 0..limit {
        let mut buf = [0; 16];
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.read_exact(&mut buf).ok()?;
        let (size, skip) = header(&buf, len - offset)?;
        if &buf[4..8] == b"moov" {
            if size > 32 * 1024 * 1024 {
                return None;
            }
            file.seek(SeekFrom::Start(offset + skip)).ok()?;
            return Some((size - skip) as usize);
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
    // Some muxers add the same composition offset to every sample and
    // subtract it again through a single edit. No reordering in that case.
    let aligned = match ctts {
        None => origin == 0,
        Some(c) => u32_at(c, 4) == Some(1) && u32_at(c, 12).map(i64::from) == Some(origin),
    };
    let samples = (aligned && fixed == 0 && (2..=512).contains(&sync.len()))
        .then(|| sparse::Samples::parse(table, sizes, count, &sync))
        .flatten();
    Some(Index {
        samples,
        bins,
        duration,
        sync,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn atom(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&((body.len() + 8) as u32).to_be_bytes()[..], name, body].concat()
    }
    #[test]
    fn only_complete_high_rate_video_descriptions_get_mov_policy() {
        let sample = |codec: &[u8; 4]| {
            let mut entry = vec![0; 78];
            entry[24..28].copy_from_slice(&[15, 0, 8, 112]);
            let mut desc = vec![0; 8];
            desc[7] = 1;
            desc.extend(atom(codec, &entry));
            let mut media = atom(
                b"mdhd",
                &[0u32, 0, 0, 30, 240].map(u32::to_be_bytes).concat(),
            );
            media.extend(atom(b"hdlr", b"12345678vide"));
            media.extend(atom(b"minf", &atom(b"stbl", &atom(b"stsd", &desc))));
            atom(b"trak", &atom(b"mdia", &media))
        };
        let data = sample(b"ap4h");
        let bytes = 3u64 << 30;
        for n in 0..data.len() {
            assert!(movie_header(&data[..n], bytes).is_none());
        }
        let m = movie_header(&data, bytes).unwrap();
        assert!(m.prores && !m.cine && m.seconds == 8. && m.rate == 384.);
        assert!(movie_header(&sample(b"CFHD"), bytes).unwrap().cine);
        assert!(movie_header(&sample(b"avc1"), bytes).is_none());
        assert!(movie_header(&data, 100 << 20).is_none());
    }
    #[test]
    fn decode_hint_requires_complete_baseline_timing_and_sync_entries() {
        let sample = |profile, key: u32, width: u16| {
            let mut avc = vec![0; 78];
            avc[24..26].copy_from_slice(&width.to_be_bytes());
            avc[26..28].copy_from_slice(&1740u16.to_be_bytes());
            avc.extend(atom(b"avcC", &[1, profile]));
            let mut desc = vec![0; 8];
            desc.extend(atom(b"avc1", &avc));
            let mut table = atom(b"stsd", &desc);
            table.extend(atom(
                b"stts",
                &[0u32, 1, 90000, 1001].map(u32::to_be_bytes).concat(),
            ));
            table.extend(atom(
                b"stss",
                &[0u32, 2, 1, key].map(u32::to_be_bytes).concat(),
            ));
            let mut media = atom(b"mdhd", &[0u32, 0, 0, 24000].map(u32::to_be_bytes).concat());
            media.extend(atom(b"minf", &atom(b"stbl", &table)));
            atom(b"trak", &atom(b"mdia", &media))
        };
        let data = sample(66, 251, 3840);
        assert_eq!(baseline_gop(&data), Some(true));
        for n in 0..data.len() {
            assert_ne!(baseline_gop(&data[..n]), Some(true));
        }
        for other in [
            sample(100, 251, 3840),
            sample(66, 31, 3840),
            sample(66, 251, 1920),
        ] {
            assert_ne!(baseline_gop(&other), Some(true));
        }
    }
    #[test]
    fn window_uses_actual_span_and_rewinds() {
        let i = Index {
            samples: None,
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
    fn long_gop_drag_preview_uses_nearby_keys() {
        let i = Index {
            samples: None,
            bins: Vec::new(),
            duration: 33.,
            sync: vec![0., 10.427, 20.854, 31.281],
        };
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
