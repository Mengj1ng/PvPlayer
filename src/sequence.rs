//! Local image sequences. A bounded, seekable mpv image list references the originals.
use super::*;
use crate::inspect::{Channel, Interpretation};
use pvplayer::app::play_queue::PlayQueue;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};
// Dropping a receiver alone discards only the result. Stop enumerating as
// soon as the request is retired, even in a very large render directory.
pub(crate) struct DirectoryScan<T> {
    result: mpsc::Receiver<T>,
    cancel: Arc<AtomicBool>,
}
impl<T: Send + 'static> DirectoryScan<T> {
    pub(crate) fn start(work: impl FnOnce(&AtomicBool) -> T + Send + 'static) -> Self {
        let (tx, result) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            if !stop.load(Ordering::Acquire) {
                let _ = tx.send(work(&stop));
            }
        });
        Self { result, cancel }
    }
    pub(crate) fn try_recv(&self) -> Result<T, mpsc::TryRecvError> {
        self.result.try_recv()
    }
}
impl<T> Drop for DirectoryScan<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
pub struct IndexJob {
    target: Option<PathBuf>,
    result: DirectoryScan<Result<Sequence, String>>,
    resume: Option<Resume>,
}
#[derive(Clone, Copy)]
struct Resume {
    frame: usize,
    paused: bool,
    pass: Option<usize>,
}
pub fn image(path: &Path) -> bool {
    pvplayer::app::media_ext::is_sequence_image(path)
}

pub fn snapshot(file: &Path, mode: u8, stop: &AtomicBool) -> Option<u64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    let mut paths = Vec::new();
    if let Some((key, n)) = split_mode(file, mode >= 2) {
        for entry in fs::read_dir(&key.dir).ok()?.flatten() {
            if stop.load(Ordering::Acquire) {
                return None;
            }
            let path = entry.path();
            if let Some((k, i)) = split_mode(&path, mode >= 2)
                && key == k
                && (mode != 3 || i >= n)
                && entry.file_type().ok()?.is_file()
            {
                // Windows includes size and modification time in directory
                // enumeration. Avoid a separate file open for every frame.
                let meta = entry.metadata().ok()?;
                paths.push((path, meta.len(), meta.modified().ok()?));
                if paths.len() > 500000 {
                    return None;
                }
            }
        }
        paths.sort_unstable();
    } else {
        let m = fs::metadata(file).ok()?;
        paths.push((file.to_owned(), m.len(), m.modified().ok()?))
    }
    if paths.is_empty() {
        return None;
    }
    for (p, len, modified) in paths {
        if len == 0 {
            return None;
        }
        p.hash(&mut h);
        len.hash(&mut h);
        modified.hash(&mut h)
    }
    Some(h.finish())
}
// A folder snapshot belongs to a single browsing session. Keep it separate
// from the playlist so opening one photo doesn't enqueue a whole image cache.
pub struct PhotoFolder {
    scan: DirectoryScan<std::io::Result<PlayQueue>>,
    files: Option<PlayQueue>,
    delta: isize,
    last: isize,
    skips: u8,
    created: Instant,
}
impl PhotoFolder {
    fn index(file: &Path, stop: &AtomicBool) -> std::io::Result<PlayQueue> {
        let dir = file.parent().ok_or(std::io::ErrorKind::NotFound)?;
        let paths = fs::read_dir(dir)?
            .take_while(|_| !stop.load(Ordering::Acquire))
            .filter_map(|e| {
                let entry = e.ok()?;
                let path = entry.path();
                (image(&path) && entry.file_type().ok()?.is_file()).then_some(path)
            });
        let mut q = PlayQueue::from_paths(paths);
        let i = q
            .items()
            .iter()
            .position(|p| p.as_os_str().eq_ignore_ascii_case(file.as_os_str()))
            .ok_or(std::io::ErrorKind::NotFound)?;
        q.select(i);
        Ok(q)
    }
    pub fn new(file: PathBuf) -> Self {
        let scan = DirectoryScan::start(move |stop| Self::index(&file, stop));
        Self {
            scan,
            files: None,
            delta: 0,
            last: 0,
            skips: 0,
            created: Instant::now(),
        }
    }
    pub fn expired(&self) -> bool {
        self.created.elapsed().as_secs() >= 10 && !self.pending()
    }
    pub fn skip_broken(&mut self) -> bool {
        if self.last == 0 || self.skips >= 12 || self.pending() {
            return false;
        }
        let Some(q) = self.indexed() else {
            return false;
        };
        if q.cursor()
            .checked_add_signed(self.last)
            .is_none_or(|i| i >= q.len())
        {
            return false;
        }
        self.skips += 1;
        self.delta = self.last;
        true
    }
    pub fn step(&mut self, next: bool) {
        self.skips = 0;
        self.delta = self.delta.saturating_add(if next { 1 } else { -1 });
    }
    pub fn pending(&self) -> bool {
        self.delta != 0
    }
    pub fn position(&self) -> Option<(usize, usize)> {
        let q = self.files.as_ref()?;
        Some((q.cursor() + 1, q.len()))
    }
    pub fn indexed(&self) -> Option<&PlayQueue> {
        self.files.as_ref()
    }
    pub fn poll(&mut self) -> Result<Option<PathBuf>, &'static str> {
        if self.files.is_none() {
            match self.scan.try_recv() {
                Ok(Ok(q)) => self.files = Some(q),
                Err(mpsc::TryRecvError::Empty) => return Ok(None),
                _ => return Err("无法读取图片所在的文件夹"),
            }
        }
        if !self.pending() {
            return Ok(None);
        }
        let q = self.files.as_mut().unwrap();
        let delta = std::mem::take(&mut self.delta);
        self.last = delta.signum();
        let i = q.cursor().saturating_add_signed(delta).min(q.len() - 1);
        if i == q.cursor() {
            return Err(if delta > 0 {
                "已经是最后一张"
            } else {
                "已经是第一张"
            });
        }
        q.select(i);
        Ok(q.current().map(Path::to_owned))
    }
}

#[derive(Debug, PartialEq, Eq, Hash)]
struct Pattern {
    dir: PathBuf,
    prefix: String,
    suffix: String,
    pad: usize,
}
fn split(path: &Path) -> Option<(Pattern, u64)> {
    split_mode(path, false)
}
fn split_mode(path: &Path, force: bool) -> Option<(Pattern, u64)> {
    if path.extension().is_some_and(|e| {
        ["heic", "heif", "avif", "webp"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    }) {
        return None;
    }
    if !image(path) {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    let end = stem.rfind(|c: char| c.is_ascii_digit())? + 1;
    let start = stem[..end]
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .len();
    let number = &stem[start..end];
    // Chat caches use timestamps, UUIDs, hashes, and "(1)" duplicates. A
    // frame token must end the stem or precede a delimited pass name.
    if number.len() > 8
        || (end < stem.len() && !stem[end..].starts_with(['.', '_', '-']))
        || (stem.len() >= 16 && stem.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
    {
        return None;
    }
    let prefix = stem[..start].to_lowercase();
    let suffix = path.file_name()?.to_str()?[end..].to_lowercase();
    let render_format = suffix.ends_with(".exr") || suffix.ends_with(".dpx");
    if !force
        && !render_format
        && ([
            "attachment-",
            "attachment_",
            "cache-",
            "cache_",
            "imagecache",
            "mmexport",
            "wxid_",
            "wechat",
            "weixin",
            "screenshot",
            "screen shot",
            "qq截图",
            "微信图片",
            "微信截图",
            "img_",
            "dsc_",
            "pxl_",
            "mvimg_",
        ]
        .iter()
        .any(|p| prefix.starts_with(p))
            || (number.len() == 8
                && (number.starts_with("19") || number.starts_with("20"))
                && (1..=12).contains(&number[4..6].parse::<u8>().ok()?)
                && (1..=31).contains(&number[6..].parse::<u8>().ok()?)))
    {
        return None;
    }
    Some((
        Pattern {
            dir: path.parent()?.to_owned(),
            prefix,
            suffix,
            pad: number.len(),
        },
        number.parse().ok()?,
    ))
}
// Read only metadata, never decode pixels to decide whether to group frames.
fn dimensions(path: &Path, ext: &str) -> Option<(u32, u32)> {
    use std::io::{Seek as _, SeekFrom};
    let mut file = fs::File::open(path).ok()?;
    if matches!(ext, "jpg" | "jpeg") {
        use zune_jpeg::{JpegDecoder, zune_core::bytestream::ZCursor};
        let mut data = Vec::new();
        file.take(65536).read_to_end(&mut data).ok()?;
        let mut decoder = JpegDecoder::new(ZCursor::new(data.as_slice()));
        decoder.decode_headers().ok()?;
        let info = decoder.info()?;
        return Some((info.width as u32, info.height as u32));
    }
    let mut b = [0; 26];
    let count = match ext {
        "tga" => 18,
        "bmp" => 26,
        "tif" | "tiff" => 8,
        _ => 24,
    };
    file.read_exact(&mut b[..count]).ok()?;
    match ext {
        "png" if &b[..16] == b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR" => Some((
            u32::from_be_bytes(b[16..20].try_into().ok()?),
            u32::from_be_bytes(b[20..24].try_into().ok()?),
        )),
        "tga" => Some((
            u16::from_le_bytes([b[12], b[13]]) as u32,
            u16::from_le_bytes([b[14], b[15]]) as u32,
        )),
        "bmp" if &b[..2] == b"BM" => Some((
            u32::from_le_bytes(b[18..22].try_into().ok()?),
            i32::from_le_bytes(b[22..26].try_into().ok()?).unsigned_abs(),
        )),
        "tif" | "tiff" => {
            let little = match &b[..4] {
                b"II*\0" => true,
                b"MM\0*" => false,
                _ => return None,
            };
            let short = |a| {
                if little {
                    u16::from_le_bytes(a)
                } else {
                    u16::from_be_bytes(a)
                }
            };
            let long = |a| {
                if little {
                    u32::from_le_bytes(a)
                } else {
                    u32::from_be_bytes(a)
                }
            };
            file.seek(SeekFrom::Start(long(b[4..8].try_into().ok()?) as u64))
                .ok()?;
            let mut buf = std::io::BufReader::with_capacity(1024, file);
            buf.read_exact(&mut b[..2]).ok()?;
            let mut dims = [0; 2];
            for _ in 0..short([b[0], b[1]]).min(64) {
                buf.read_exact(&mut b[..12]).ok()?;
                let tag = short([b[0], b[1]]);
                if matches!(tag, 256 | 257) && long(b[4..8].try_into().ok()?) == 1 {
                    dims[(tag - 256) as usize] = match short([b[2], b[3]]) {
                        3 => short([b[8], b[9]]) as u32,
                        4 => long(b[8..12].try_into().ok()?),
                        _ => return None,
                    };
                    let [w, h] = dims;
                    if w > 0 && h > 0 {
                        return Some((w, h));
                    }
                }
            }
            None
        }
        _ => None,
    }
}
impl Pattern {
    fn incompatible<'a>(
        &self,
        run: &[(u64, usize)],
        chosen: &Path,
        path: impl Fn((u64, usize)) -> &'a Path,
    ) -> bool {
        let Some((_, ext)) = self.suffix.rsplit_once('.') else {
            return false;
        };
        if matches!(ext, "exr" | "dpx") {
            return false;
        }
        // Small groups need a complete check. Spread a bounded number of
        // probes across long shots, always including the selected file.
        let count = run.len().min(16);
        let mut first = dimensions(chosen, ext);
        for idx in 0..count {
            let p = path(run[idx * (run.len() - 1) / (count - 1)]);
            if p != chosen
                && let Some(dims) = dimensions(p, ext)
                && *first.get_or_insert(dims) != dims
            {
                return true;
            }
        }
        false
    }
    fn render(&self) -> bool {
        self.suffix.ends_with(".exr")
            || self.suffix.ends_with(".dpx")
            || self.pad >= 3
                && (self.prefix.ends_with(['.', '_', '-'])
                    || self.prefix.ends_with("frame")
                    || self.prefix.ends_with("render"))
    }
    fn max_step(&self) -> u64 {
        if self.render() { 8 } else { 1 }
    }
    fn runs(&self, sorted: &[(u64, usize)], mut emit: impl FnMut(&[(u64, usize)])) {
        let mut first = 0;
        for end in 1..=sorted.len() {
            if end == sorted.len()
                || sorted[end].0.saturating_sub(sorted[end - 1].0) > self.max_step()
            {
                let run = &sorted[first..end];
                let span = run.last().unwrap().0 - run[0].0;
                let strong = self.render() && run.len() >= 2 && span <= 2 * (run.len() - 1) as u64;
                if strong || run.len() >= 3 && span == (run.len() - 1) as u64 {
                    emit(run);
                }
                first = end;
            }
        }
    }
}
pub fn group(paths: impl Iterator<Item = PathBuf>, enabled: bool) -> Vec<PathBuf> {
    let mut files: Vec<_> = paths.collect();
    if !enabled || files.len() < 2 {
        return files;
    }
    let mut keys = HashMap::<Pattern, Vec<(u64, usize)>>::new();
    for (i, path) in files.iter().enumerate() {
        if let Some((key, n)) = split(path) {
            keys.entry(key).or_default().push((n, i));
        }
    }
    let mut keep = vec![true; files.len()];
    for (key, mut set) in keys {
        set.sort_unstable();
        set.dedup_by_key(|p| p.0);
        key.runs(&set, |run| {
            let lead = run.iter().map(|p| p.1).min().unwrap();
            if key.incompatible(run, &files[lead], |(_, i)| &files[i]) {
                return;
            }
            for &(_, i) in run {
                keep[i] = i == lead;
            }
        });
    }
    let mut flags = keep.into_iter();
    files.retain(|_| flags.next().unwrap());
    files
}
// Indices are persisted in the INI and in temporary preview paths. Append only.
macro_rules! rates {
    ($($label:literal => $fps:expr),+ $(,)?) => {
        pub const RATE_LABELS: &[&str] = &[$($label),+];
        pub const RATES: &[f64] = &[$($fps),+];
    }
}
rates! {
    "23.976" => 24000. / 1001., "24" => 24., "25" => 25.,
    "29.97" => 30000. / 1001., "30" => 30., "48" => 48., "50" => 50.,
    "59.94" => 60000. / 1001., "60" => 60., "120" => 120.,
    "12" => 12., "15" => 15., "47.952" => 48000. / 1001., "119.88" => 120000. / 1001.,
}
pub const DEFAULT_RATE: usize = 8; // 60 fps, distinct from 60000/1001.
// Columns from OCIO 2.6 cg-config-v4.0.0_aces-v2.0_ocio-v2.5.
// Scene-linear to linear Rec.709, including the D60 to D65 adaptation.
// No display rendering transform or clamp is involved at this stage.
pub(crate) const PRIMARIES: [[f32; 9]; 6] = [
    [1., 0., 0., 0., 1., 0., 0., 0., 1.],
    [
        1.705051,
        -0.13025641,
        -0.024003357,
        -0.62179214,
        1.1408048,
        -0.12896897,
        -0.083258875,
        -0.010548319,
        1.1529723,
    ],
    [
        2.521686,
        -0.2764799,
        -0.015378065,
        -1.134131,
        1.372719,
        -0.15297534,
        -0.3875552,
        -0.09623917,
        1.1683534,
    ],
    [
        1.2249402,
        -0.042056955,
        -0.019637555,
        -0.22494018,
        1.0420569,
        -0.07863604,
        0.,
        0.,
        1.0982736,
    ],
    [
        1.660491,
        -0.12455048,
        -0.018150764,
        -0.5876411,
        1.1328999,
        -0.1005789,
        -0.07284986,
        -0.008349422,
        1.1187297,
    ],
    [
        1.3983557,
        0.,
        0.,
        -0.39835575,
        1.,
        -0.04292899,
        0.,
        0.,
        1.0429289,
    ],
];
pub(crate) const EV: [f32; 19] = [
    -10., -8., -6., -5., -4., -3., -2., -1., -0.5, 0., 0.5, 1., 2., 3., 4., 5., 6., 8., 10.,
];

#[test]
fn aces_neutral_axis_and_exposure() {
    for m in PRIMARIES {
        for i in 0..3 {
            assert!((m[i] + m[i + 3] + m[i + 6] - 1.).abs() < 0.000002);
        }
    }
    assert_eq!(EV[prefs::Prefs::default()[prefs::img_ev]], 0.);
    for i in 0..EV.len() {
        assert_eq!(EV[i], -EV[EV.len() - i - 1]);
    }
}
pub struct Sequence {
    color: crate::exr_color::Source,
    pub(crate) explicit_frame: bool,
    pub(crate) ev: f32,
    pub path: PathBuf,
    pub layers: Option<layers::Layers>,
    pub files: Vec<PathBuf>,
    pub fps: f64,
    pub first: u64,
    pub gaps: usize,
    pub transfer: &'static str,
    pub premul: bool,
    gray_float: bool,
    ext: String,
    cache: usize,
    pub(crate) linear: bool,
    shaders: Vec<PathBuf>,
}
impl Drop for Sequence {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        for path in &self.shaders {
            let _ = fs::remove_file(path);
        }
    }
}
#[cfg(test)]
fn build(file: PathBuf, c: prefs::Prefs) -> Result<Sequence, String> {
    build_mode(file, c, 0)
}

fn index_path(timestamp: u128, rate: usize, ext: &str) -> PathBuf {
    // Several workers can start in one Windows clock tick. Keep rate and
    // extension last, since the preview decoder reads them from the suffix.
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!(
        "PvSeq-{}-{timestamp}-{}-{rate}-{ext}.pvframes",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed),
    ))
}

#[cfg(test)]
fn build_mode(file: PathBuf, c: prefs::Prefs, mode: u8) -> Result<Sequence, String> {
    build_index(file, c, mode, &AtomicBool::new(false))
}
fn build_index(
    file: PathBuf,
    c: prefs::Prefs,
    mode: u8,
    stop: &AtomicBool,
) -> Result<Sequence, String> {
    let forced = mode >= 2;
    let file = std::path::absolute(file).map_err(|e| e.to_string())?;
    let ext = file
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let exr = ext == "exr";
    let mut entries = BTreeMap::new();
    if (forced || mode == 0 && c.flag(prefs::img_detect))
        && let Some((key, n)) = split_mode(&file, forced)
    {
        entries.insert(n, file.clone());
        // A single numbered picture must remain viewable even without permission
        // to enumerate the directory. Avoid scanning for common cache names.
        for e in fs::read_dir(&key.dir).into_iter().flatten().flatten() {
            if stop.load(Ordering::Acquire) {
                return Err("已取消序列索引".into());
            }
            let p = e.path();
            if let Some((k, i)) = split_mode(&p, forced)
                && k == key
                && e.file_type().is_ok_and(|f| f.is_file())
            {
                entries.entry(i).or_insert(p);
                if entries.len() > 500000 {
                    return Err("序列超过 50 万帧，请分段打开".into());
                }
            }
        }
        let sorted: Vec<_> = entries.keys().map(|&i| (i, 0)).collect();
        if stop.load(Ordering::Acquire) {
            return Err("已取消序列索引".into());
        }
        let mut range = n..=n;
        key.runs(&sorted, |run| {
            let candidate = run[0].0..=run.last().unwrap().0;
            if candidate.contains(&n) && !key.incompatible(run, &file, |(i, _)| &entries[&i]) {
                range = candidate;
            }
        });
        if forced && entries.len() > 1 {
            let mut first = n;
            let mut last = n;
            for &i in entries.range(..n).rev().map(|(i, _)| i) {
                if first - i > 8 {
                    break;
                }
                first = i
            }
            for &i in entries.range(n..).map(|(i, _)| i) {
                if i - last > 8 {
                    break;
                }
                last = i
            }
            range = first..=last;
        }
        entries.retain(|index, _| range.contains(index) && (mode != 3 || *index >= n));
    } else {
        entries.insert(0, file);
    }
    let first = *entries.keys().next().unwrap();
    let last = *entries.keys().next_back().unwrap();
    let gap = last
        .saturating_sub(first)
        .saturating_sub(entries.len() as u64 - 1) as usize;
    let mut files = Vec::with_capacity(entries.len());
    let mut prev = first;
    if gap > 0 && c[prefs::img_gap] == 2 {
        return Err(format!("序列缺失 {gap} 帧 · 请检查文件编号"));
    }
    let hold = c[prefs::img_gap] == 0;
    if hold && gap > 10000 {
        return Err("编号跨度过大，可在设置中选择跳过缺帧".into());
    }
    for (num, p) in entries {
        if hold && num > prev {
            for _ in 1..(num - prev) {
                files.push(files.last().cloned().unwrap());
            }
        }
        files.push(p);
        prev = num;
    }
    let fps = RATES[c[prefs::img_rate]];
    let premul = match c[prefs::img_alpha] {
        1 => false,
        2 => true,
        _ => exr,
    };
    let cache = if c[prefs::workload] == 3 {
        96
    } else {
        [96, 256, 512, 1024][c[prefs::img_cache]]
    };
    let tmp = index_path(
        std::time::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default()
            .as_nanos(),
        c[prefs::img_rate],
        &ext,
    );
    if stop.load(Ordering::Acquire) {
        return Err("已取消序列索引".into());
    }
    let layers::ExrSource {
        layers,
        gray_float,
        color,
    } = if exr {
        layers::Layers::detect(&tmp, &files, fps, cache)?
    } else {
        Default::default()
    };
    let transfer = match c[prefs::img_space] {
        1 => "linear",
        2 => "srgb",
        _ if exr && !color.srgb => "linear",
        _ => "srgb",
    };
    let color = if exr || transfer == "linear" {
        color.apply(c[prefs::img_prim])
    } else {
        color
    };
    let ev = if transfer == "linear" {
        EV[c[prefs::img_ev]]
    } else {
        0.
    };
    let handle = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let linear = (gray_float && transfer == "linear")
        || color.prim != 0
        || ev != 0.
        || match c[prefs::img_blend] {
            0 => transfer == "linear",
            1 => true,
            _ => false,
        };
    let mut seq = Sequence {
        color,
        explicit_frame: false,
        shaders: Vec::new(),
        ev,
        path: tmp,
        layers,
        gray_float,
        files,
        fps,
        first,
        gaps: gap,
        transfer,
        premul,
        ext,
        cache,
        linear,
    };
    if linear {
        seq.write_shaders().map_err(|e| e.to_string())?;
    }
    let mut out = BufWriter::new(handle);
    for p in &seq.files {
        if stop.load(Ordering::Acquire) {
            return Err("已取消序列索引".into());
        }
        let name = p.to_str().ok_or("序列路径无法转换为 UTF-8")?;
        if name.len() > 510 || name.contains(['\r', '\n']) {
            return Err("序列单帧路径过长或含换行".into());
        }
        writeln!(&mut out, "{name}").map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())?;
    Ok(seq)
}
pub fn scan(file: PathBuf, c: prefs::Prefs, mode: u8) -> IndexJob {
    IndexJob {
        result: DirectoryScan::start(move |stop| build_index(file, c, mode, stop)),
        resume: None,
        target: None,
    }
}
impl Sequence {
    // An explicit frame selection takes precedence over saved playback
    // seconds, even when selecting the first frame or changing frame rate.
    fn restore_frame(&mut self, resume: Resume, target: Option<&Path>) -> usize {
        self.explicit_frame = true;
        if let (Some(layers), Some(n)) = (&mut self.layers, resume.pass) {
            layers.switch(n);
        }
        let i = resume.frame.min(self.files.len() - 1);
        target
            .filter(|file| self.files[i] != **file)
            .and_then(|file| self.files.iter().position(|p| p == file))
            .unwrap_or(i)
    }
    fn data_pass(&self) -> bool {
        self.gray_float
            || self
                .layers
                .as_ref()
                .is_some_and(|l| l.list[l.selected].is_data())
    }
    fn separate_data_shader(&self) -> bool {
        self.color.prim != 0
            && (self.gray_float
                || self
                    .layers
                    .as_ref()
                    .is_some_and(|l| l.list.iter().any(layers::Pass::is_data)))
    }
    pub(crate) fn primaries(&self) -> usize {
        if self.data_pass() { 0 } else { self.color.prim }
    }
    pub(crate) fn exr_input(&self) -> Option<String> {
        if self.ext != "exr" {
            return None;
        }
        if self.data_pass() {
            return Some(format!("Data · {}", self.transfer));
        }
        Some(format!(
            "{} · {} · {}",
            crate::exr_color::NAMES[self.color.prim],
            self.transfer,
            self.color.origin.label()
        ))
    }
    fn shader(&self, back: Backdrop, prim: usize) -> PathBuf {
        self.path
            .with_extension(format!("{}-{prim}-{}.glsl", back as u8, self.ev.to_bits()))
    }
    fn write_shaders(&mut self) -> std::io::Result<()> {
        for back in Backdrop::ALL {
            let bg = match back {
                Backdrop::Black => "vec3(0.0)",
                Backdrop::White => "vec3(1.0)",
                Backdrop::Green => "vec3(0.,1.,0.)",
                Backdrop::Tiles => {
                    "mix(vec3(85.,88.,96.),vec3(133.,136.,148.),mod(dot(floor(HOOKED_pos*HOOKED_size/16.0),vec2(1.0)),2.0))/255.0"
                }
            };
            let variants = [
                Some(self.color.prim),
                self.separate_data_shader().then_some(0),
            ];
            for prim in variants.into_iter().flatten() {
                let path = self.shader(back, prim);
                if self.shaders.contains(&path) {
                    continue;
                }
                let mut file = fs::File::create_new(&path)?;
                if let Err(e) = file.write_all(self.matte_code(bg, prim).as_bytes()) {
                    drop(file);
                    let _ = fs::remove_file(path);
                    return Err(e);
                }
                self.shaders.push(path);
            }
        }
        Ok(())
    }
    pub fn background_shader(&self, rgb: u32) -> Option<String> {
        if !self.linear {
            return None;
        }
        let bg = if rgb >> 24 == 1 {
            format!(
                "mix(vec3(85.,88.,96.),vec3(133.,136.,148.),mod(dot(floor(HOOKED_pos*HOOKED_size/{}.0),vec2(1.0)),2.0))/255.0",
                rgb & 255
            )
        } else {
            format!(
                "vec3({}.0,{}.0,{}.0)/255.0",
                rgb >> 16 & 255,
                rgb >> 8 & 255,
                rgb & 255
            )
        };
        Some(self.matte_code(&bg, self.primaries()))
    }
    // Keep each published shader immutable for gpu-next. Reuse it when
    // revisiting an EV, and retain the stream, decoder and selected layer.
    pub(crate) fn update_exposure(&mut self, index: usize) -> bool {
        if self.transfer != "linear" {
            return true;
        }
        if !self.linear {
            return false;
        }
        let prev = self.ev;
        self.ev = EV[index];
        if self.write_shaders().is_err() {
            self.ev = prev;
            return false;
        }
        true
    }
    fn matte_code(&self, bg: &str, prim: usize) -> String {
        include_str!("linear.glsl")
            .replace("PV_EXR", if self.ext == "exr" { "1" } else { "0" })
            .replace(
                "PV_LINEAR",
                if self.transfer == "linear" {
                    "true"
                } else {
                    "false"
                },
            )
            .replace(
                "PV_SCENE",
                &format!(
                    "mat3({})",
                    PRIMARIES[prim]
                        .iter()
                        .map(|n| format!("{n:.9}"))
                        .collect::<Vec<_>>()
                        .join(",")
                ),
            )
            .replace("PV_GAIN", &format!("{:.9}", self.ev.exp2()))
            .replace("PV_BACKGROUND", bg)
    }
    pub fn composite(&self, s: &Session) {
        if self.linear {
            let value = if s.monitor.channel == Channel::Composite
                || self.ext == "exr" && s.monitor.channel == Channel::Rgb
            {
                self.shader(s.back, self.primaries())
                    .to_string_lossy()
                    .into_owned()
            } else {
                String::new()
            };
            s.m.set("glsl-shaders", &Value::Str(value));
        }
    }

    pub fn index(&self, t: f64) -> usize {
        ((t * self.fps).round() as usize).min(self.files.len() - 1)
    }
    pub fn source(&self, t: f64) -> &Path {
        &self.files[self.index(t)]
    }
    pub fn filter(&self, ch: Channel, mode: Interpretation) -> String {
        let a = if self.premultiplied(mode) {
            "premul"
        } else {
            "straight"
        };
        // A single float Y plane is image data. Copy Y unchanged to G, B, R
        // before the automatic YUV range/matrix converter can alter it.
        if self.gray_float && ch != Channel::AlphaOnly {
            return format!(
                "lavfi=[mergeplanes=format=gbrpf32le],format=gamma={}:primaries=bt.709:colorlevels=full:colormatrix=rgb",
                self.transfer
            );
        }
        match ch {
            Channel::AlphaOnly => "lavfi=[alphaextract,format=gray16le],format=gamma=srgb:primaries=bt.709:colorlevels=full".into(),
            Channel::Rgb => format!("lavfi=[format={}],format=gamma={}:primaries=bt.709:colorlevels=full",if self.ext=="exr"{"gbrpf32le"}else{"gbrp16le"},self.transfer),
            Channel::Composite => format!("format=gamma={}:primaries=bt.709:alpha={a}",self.transfer)
        }
    }
    pub(crate) fn premultiplied(&self, mode: Interpretation) -> bool {
        match mode {
            Interpretation::Straight => false,
            Interpretation::Premul => true,
            Interpretation::Auto => self.premul,
        }
    }
    pub fn label(&self, t: f64) -> String {
        if self.files.len() == 1 {
            return self.ext.to_uppercase();
        }
        let i = self.index(t);
        // A forced camera or cache sequence has already passed grouping.
        let no = split_mode(&self.files[i], true).map_or(self.first, |(_, n)| n);
        format!(
            "{}  #{no}  ·  {}/{}   {}{}{}",
            self.ext.to_uppercase(),
            i + 1,
            self.files.len(),
            if self.primaries() != 0 {
                crate::exr_color::NAMES[self.primaries()]
            } else if self.transfer == "linear" {
                "线性"
            } else {
                "sRGB"
            },
            if self.gaps > 0 {
                format!("   缺 {} 帧", self.gaps)
            } else {
                String::new()
            },
            self.layers.as_ref().map_or_else(String::new, |l| format!(
                "    缓存 {}/{}",
                l.cached(),
                self.files.len()
            ))
        )
    }
    pub fn gray_float(&self) -> bool {
        self.gray_float
    }
    fn display_options(&self, follow_profile: bool) -> String {
        if follow_profile {
            return String::new();
        }
        let mut options = String::from(
            ",target-prim=bt.709,target-trc=srgb,treat-srgb-as-power22=no,sdr-adjust-gamma=no,target-colorspace-hint=no,icc-profile-auto=no",
        );
        if self.ext == "exr" && self.transfer == "linear" {
            // Keep scene white at 1.0. Otherwise gpu-next can rescale linear
            // light by the ratio of its reference white to the SDR target.
            options.push_str(",hdr-reference-white=203,target-peak=203,target-contrast=inf");
        }
        options
    }
    pub fn load_at(&self, s: &Session, pos: f64) {
        self.composite(s);
        let gamma = self.display_options(s.audio_cfg[prefs::img_display] != 0);
        if self.files.len() == 1 && matches!(self.ext.as_str(), "avif" | "heif" | "heic" | "webp") {
            let opts = format!(
                "image-display-duration=inf,keep-open=yes,hwdec=no,sub-auto=no,audio=no,vf=[{}]{}",
                self.filter(Channel::Composite, Interpretation::Auto),
                gamma
            );
            s.m.command(
                101,
                &[
                    "loadfile",
                    &self.files[0].to_string_lossy(),
                    "replace",
                    "-1",
                    &opts,
                ],
            );
            return;
        }
        let (url, source) = self.layers.as_ref().map_or_else(
            || {
                (
                    format!("mf://@{}", self.path.display()),
                    format!("mf-type={},mf-fps={}", self.ext, self.fps),
                )
            },
            |layers| {
                let (url, opts) = layers.source();
                (url, format!("{opts},framedrop=no,cache=no"))
            },
        );
        let opts = format!(
            "{source},start={pos:.9},hwdec=no,sub-auto=no,demuxer-readahead-secs=3,demuxer-max-bytes={}MiB,demuxer-max-back-bytes={}MiB,vd-lavc-threads=4,vd-queue-enable=yes,vd-queue-max-bytes=192MiB,vd-queue-max-samples=4,vf=[{}]{}",
            self.cache,
            self.cache / 2,
            self.filter(Channel::Composite, Interpretation::Auto),
            gamma
        );
        s.m.command(101, &["loadfile", &url, "replace", "-1", &opts]);
    }
}
pub fn preview(m: &pvplayer::mpv::Mpv, path: &Path) -> bool {
    if path.extension().is_none_or(|e| e != "pvframes") {
        return false;
    }
    if layers::preview(m, path) {
        return true;
    }
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
        return false;
    };
    let mut parts = stem.rsplit('-');
    let Some(ext) = parts.next() else {
        return false;
    };
    let Some(rate) = parts
        .next()
        .and_then(|i| i.parse::<usize>().ok())
        .and_then(|k| RATES.get(k))
    else {
        return false;
    };
    m.command(
        81,
        &[
            "loadfile",
            &format!("mf://@{}", path.display()),
            "replace",
            "-1",
            &format!("mf-type={ext},mf-fps={rate}"),
        ],
    );
    true
}
impl Session {
    pub fn reindex(&mut self, mode: u8, latest: bool) {
        let Some(q) = &self.seq else { return };
        let n = q.index(self.st.time());
        let file = q.files[n].clone();
        if mode == 1 || mode == 3 && self.image_mode != 3 {
            let i = if let Some(i) = self.queue.items().iter().position(|p| p == &file) {
                i
            } else {
                self.queue.append(PlayQueue::single(file.clone()));
                self.queue_revision = self.queue_revision.wrapping_add(1);
                self.queue.len() - 1
            };
            self.queue.select(i);
        }
        self.image_mode = mode;
        self.reload_sequence();
        if let Some(job) = self.scan.as_mut()
            && let Some(r) = job.resume.as_mut()
        {
            if latest {
                r.frame = usize::MAX;
                r.paused = true
            } else {
                job.target = Some(file)
            }
        }
    }
    pub fn reload_sequence(&mut self) {
        // Carry the source frame, not elapsed seconds. Store it on this scan
        // only, so opening a different clip cannot inherit a pending resume.
        let resume = self
            .seq
            .as_ref()
            .map(|q| Resume {
                frame: q.index(self.st.time()),
                paused: self.st.pause || self.st.eof,
                pass: q.layers.as_ref().map(|l| l.selected),
            })
            .or_else(|| self.scan.as_ref().and_then(|job| job.resume));
        let target = self.scan.as_mut().and_then(|job| job.target.take());
        let mode = self.image_mode;
        self.restart_images(mode);
        if let Some(job) = self.scan.as_mut() {
            job.resume = resume;
            job.target = target;
        }
    }
    pub fn select_pass(&mut self, n: usize) {
        if !self.ready || self.loading {
            return;
        }
        let Some(mut seq) = self.seq.take() else {
            return;
        };
        if let Some(layers) = &mut seq.layers
            && layers.switch(n)
        {
            self.generation += 1;
            self.monitor.reset_source(&self.m);
            self.scopes.reset();
            self.loading = true;
            self.ready = false;
            let pos = self.st.time();
            seq.explicit_frame = true;
            self.m
                .set("pause", &Value::Flag(self.st.pause || self.st.eof));
            seq.load_at(self, pos);
        }
        self.seq = Some(seq);
    }
    pub fn playback_path(&self) -> Option<&Path> {
        self.seq
            .as_ref()
            .map(|q| q.path.as_path())
            .or_else(|| self.queue.current())
    }
    pub fn sequence_poll(&mut self) -> bool {
        if let Some(error) = self
            .seq
            .as_ref()
            .and_then(|s| s.layers.as_ref())
            .and_then(|l| l.error())
        {
            self.error = error;
            return true;
        }
        let Some(scan) = &self.scan else { return false };
        let resume = scan.resume;
        let result = match scan.result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err("序列索引已中止".into()),
            Ok(v) => v,
        };
        let target = self.scan.take().and_then(|j| j.target);
        match result {
            Ok(mut seq) => {
                if seq.gaps > 0 {
                    self.notice = Some(format!("检测到 {} 个缺帧位置", seq.gaps));
                }
                let frame = if let Some(r) = resume {
                    self.m
                        .set("pause", &Value::Flag(r.paused || seq.files.len() == 1));
                    seq.restore_frame(r, target.as_deref())
                } else {
                    if seq.files.len() == 1 {
                        self.m.set("pause", &Value::Flag(true));
                    }
                    0
                };
                seq.load_at(self, frame as f64 / seq.fps);
                self.seq = Some(seq);
            }
            Err(msg) => {
                self.loading = false;
                self.photo_error(msg);
            }
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simultaneous_sequence_indexes_do_not_share_preview_files() {
        let paths: std::collections::HashSet<_> = (0..64)
            .map(|_| index_path(1234, DEFAULT_RATE, "exr"))
            .collect();
        assert_eq!(paths.len(), 64);
        assert!(
            paths
                .iter()
                .all(|path| path.to_string_lossy().ends_with("-8-exr.pvframes"))
        );
    }

    #[test]
    fn retiring_a_directory_scan_cancels_in_flight_work() {
        let (started, ready) = mpsc::channel();
        let (resume, wait) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        let job = DirectoryScan::start(move |stop| {
            started.send(()).unwrap();
            wait.recv().unwrap();
            done.send(stop.load(Ordering::Acquire)).unwrap();
        });
        ready.recv_timeout(Duration::from_secs(2)).unwrap();
        drop(job);
        resume.send(()).unwrap();
        assert!(finished.recv_timeout(Duration::from_secs(2)).unwrap());
    }

    #[test]
    fn explicit_sequence_frame_survives_rate_changes_and_new_renders() {
        let dir = std::env::temp_dir().join(format!("pv-resume-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let files = ["v.1001.exr", "v.1002.exr", "v.1003.exr"].map(|f| dir.join(f));
        for file in &files {
            fs::write(file, []).unwrap();
        }
        let mut cfg = prefs::Prefs::default();
        let mut seq = build(files[0].clone(), cfg).unwrap();
        assert!(!seq.explicit_frame);
        let mut r = Resume {
            frame: 1,
            paused: true,
            pass: None,
        };
        assert_eq!(seq.restore_frame(r, None), 1);
        assert!(seq.explicit_frame);
        let seconds = 1. / seq.fps;
        drop(seq);
        // At 24 fps the previous 60 fps timestamp rounds back to frame 0.
        cfg[prefs::img_rate] = RATES.iter().position(|fps| *fps == 24.).unwrap();
        let mut seq = build(files[0].clone(), cfg).unwrap();
        assert_eq!(seq.index(seconds), 0);
        assert_eq!(seq.restore_frame(r, None), 1);
        assert_eq!(seq.restore_frame(r, Some(&files[0])), 0);
        r.frame = usize::MAX;
        assert_eq!(seq.restore_frame(r, None), 2);
        assert!(seq.explicit_frame);
        drop(seq);
        for file in files {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn forced_camera_sequence_labels_each_source_and_respects_still_mode() {
        let dir = std::env::temp_dir().join(format!("pv-camera-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let files = ["IMG_1001.png", "IMG_1002.png"].map(|f| dir.join(f));
        for file in &files {
            fs::write(file, []).unwrap();
        }
        let cfg = prefs::Prefs::default();
        let seq = build_mode(files[0].clone(), cfg, 2).unwrap();
        assert!(seq.label(0.).contains("#1001"));
        assert!(seq.label(1. / seq.fps).contains("#1002"));
        drop(seq);
        let still = build_mode(files[1].clone(), cfg, 1).unwrap();
        assert_eq!(still.files, [files[1].clone()]);
        drop(still);
        for file in files {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn large_photo_folder_keeps_one_index_for_repeated_keys() {
        let dir = std::env::temp_dir().join(format!(
            "pv-photos-{}-{}",
            std::process::id(),
            std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let path = |i| dir.join(format!("图像{i}.PNG"));
        for i in 1..=2048 {
            fs::File::create_new(path(i)).unwrap();
        }
        let started = std::time::Instant::now();
        let mut folder = PhotoFolder::new(path(2));
        for _ in 0..100 {
            folder.step(true);
        }
        while folder.pending() {
            if let Some(next) = folder.poll().unwrap() {
                assert_eq!(next, path(102));
            }
            assert!(started.elapsed().as_secs() < 10);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(folder.position(), Some((102, 2048)));
        eprintln!("Photo index 2048 images {:?}", started.elapsed());
        let started = std::time::Instant::now();
        for i in 103..=2048 {
            folder.step(true);
            assert_eq!(folder.poll().unwrap(), Some(path(i)));
        }
        eprintln!("Photo cursor 1946 cached steps {:?}", started.elapsed());
        folder.step(true);
        assert!(folder.poll().is_err());
        assert!(!folder.pending());
        for i in 1..=2048 {
            fs::remove_file(path(i)).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn float_y_is_full_range_and_the_inspector_keeps_source_values() {
        use exr::prelude::{Image, SpecificChannels, WritableImage};
        let path = std::env::temp_dir().join(format!("pv-y32-{}.exr", std::process::id()));
        let samples = [0.18f32, -0.5, 2.0, 1e12, f32::INFINITY, f32::NAN];
        let plane = SpecificChannels::build()
            .with_channel("Y")
            .with_pixel_fn(|pos| (samples[pos.0],));
        Image::from_channels((samples.len(), 8), plane)
            .write()
            .to_file(&path)
            .unwrap();
        let mut cfg = prefs::Prefs::default();
        let seq = build(path.clone(), cfg).unwrap();
        assert!(seq.gray_float() && seq.linear && seq.layers.is_none());
        let filter = seq.filter(Channel::Composite, Interpretation::Auto);
        assert!(filter.contains("mergeplanes") && filter.contains("colorlevels=full"));
        let srgb = seq.display_options(false);
        assert!(srgb.contains("target-peak=203") && srgb.contains("hdr-reference-white=203"));
        assert!(seq.display_options(true).is_empty());
        cfg[prefs::img_space] = 2;
        let encoded = build(path.clone(), cfg).unwrap();
        assert!(!encoded.display_options(false).contains("target-peak"));
        let raw = layers::FloatFrame::read(&path, None).unwrap();
        for (x, value) in samples.into_iter().enumerate() {
            assert_eq!(raw.rgba(x, 0)[0].to_bits(), value.to_bits());
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn gaps_and_cleanup() {
        let dir = std::env::temp_dir().join(format!("pv-check-gaps-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let first = dir.join("a.1001.exr");
        let last = dir.join("a.1003.exr");
        fs::write(&first, []).unwrap();
        fs::write(&last, []).unwrap();
        let mut cfg = prefs::Prefs::default();
        let seq = build(last.clone(), cfg).unwrap();
        let path = seq.path.clone();
        assert_eq!(seq.files, [first.clone(), first.clone(), last.clone()]);
        assert_eq!(seq.gaps, 1);
        assert_eq!(seq.fps, 60.);
        assert_eq!(seq.source(1. / seq.fps), first);
        assert_eq!(seq.source(2. / seq.fps), last);
        drop(seq);
        assert!(!path.exists());
        cfg[prefs::img_gap] = 1;
        assert_eq!(build(first.clone(), cfg).unwrap().files.len(), 2);
        cfg[prefs::img_gap] = 2;
        assert!(build(first.clone(), cfg).is_err());
        fs::remove_file(first).unwrap();
        fs::remove_file(last).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn grouping() {
        let f = [
            "C:/片段/场景2.0001.exr",
            "C:/片段/场景2.0002.EXR",
            "C:/片段/场景2.0003.png",
            "C:/片段/场景2.0001.a.exr",
            "C:/片段/场景2.0002.a.exr",
            "C:/片段/单图.png",
        ]
        .map(PathBuf::from);
        assert_eq!(group(f.clone().into_iter(), true).len(), 4);
        assert_eq!(group(f.into_iter(), false).len(), 6);
    }
    #[test]
    fn cache_files_stay_independent_and_groups_preserve_outliers() {
        let mut files: Vec<_> = (0..5000u64)
            .map(|i| PathBuf::from(format!("asset-{:08}.png", 30000000 + i * 113)))
            .collect();
        files.extend(
            [
                "wxid_0001.png",
                "wxid_0002.png",
                "wxid_0003.png",
                "20260102.png",
                "20260103.png",
                "20260104.png",
                "chat(1).jpg",
                "chat(2).jpg",
                "scene.1001.exr",
                "scene.1002.exr",
                "scene.1004.exr",
                "scene.9001.exr",
            ]
            .map(PathBuf::from),
        );
        let output = group(files.into_iter(), true);
        assert_eq!(output.len(), 5010);
        assert!(output.ends_with(&[
            PathBuf::from("scene.1001.exr"),
            PathBuf::from("scene.9001.exr")
        ]));
    }
    #[test]
    fn camera_and_attachment_names_do_not_hide_professional_renders() {
        for prefix in ["IMG_", "attachment-", "screenshot_"] {
            for (ext, count) in [("jpg", 3), ("png", 3), ("exr", 1), ("dpx", 1)] {
                let paths = (1..=3).map(|i| PathBuf::from(format!("{prefix}{i:04}.{ext}")));
                assert_eq!(group(paths, true).len(), count);
            }
        }
    }
    #[test]
    fn inconsistent_middle_frame_keeps_batch_and_single_open_in_sync() {
        let dir = std::env::temp_dir().join(format!(
            "pv-size-check-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        for ext in ["png", "bmp", "tga"] {
            let paths: Vec<_> = (1..=6)
                .map(|i| dir.join(format!("inbox.{i:04}.{ext}")))
                .collect();
            for (i, path) in paths.iter().enumerate() {
                let mut header = [0u8; 26];
                let width: u32 = if i == 3 { 560 } else { 440 };
                match ext {
                    "bmp" => {
                        header[..2].copy_from_slice(b"BM");
                        header[18..22].copy_from_slice(&width.to_le_bytes());
                        header[22..26].copy_from_slice(&180u32.to_le_bytes());
                    }
                    "tga" => {
                        header[12..14].copy_from_slice(&(width as u16).to_le_bytes());
                        header[14..16].copy_from_slice(&180u16.to_le_bytes());
                    }
                    _ => {
                        header[..16].copy_from_slice(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
                        header[16..20].copy_from_slice(&width.to_be_bytes());
                        header[20..24].copy_from_slice(&180u32.to_be_bytes());
                    }
                }
                fs::write(path, header).unwrap();
            }
            assert_eq!(group(paths.clone().into_iter(), true), paths);
            for p in &paths {
                assert_eq!(
                    build(p.clone(), prefs::Prefs::default()).unwrap().files,
                    std::slice::from_ref(p)
                );
            }
            for p in paths {
                fs::remove_file(p).unwrap();
            }
        }
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn opening_sparse_cache_preserves_selected_image() {
        let dir = std::env::temp_dir().join(format!(
            "pv-cache-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let names = ["a.00000001.png", "a.00000002.png", "a.88621301.png"].map(|s| dir.join(s));
        for file in &names {
            fs::write(file, []).unwrap();
        }
        for mode in 0..=2 {
            let mut cfg = prefs::Prefs::default();
            cfg[prefs::img_gap] = mode;
            let seq = build(names[2].clone(), cfg).unwrap();
            assert_eq!(seq.files, &names[2..]);
            assert_eq!(seq.gaps, 0);
        }
        for (index, file) in names[..2].iter().enumerate() {
            let mut header = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
            header.extend((640 + index as u32).to_be_bytes());
            header.extend(360u32.to_be_bytes());
            fs::write(file, header).unwrap();
        }
        assert_eq!(group(names.clone().into_iter(), true), names);
        assert_eq!(
            build(names[1].clone(), prefs::Prefs::default())
                .unwrap()
                .files,
            &names[1..2]
        );
        for file in names {
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}

#[cfg(test)]
proptest::proptest! {
    #[test]
    fn frame_scrub_is_idempotent_and_clamped(frames in 1u32..10_000_000,rate_index in 0usize..RATES.len(),percent in -1000i32..20000) {
        let fps=RATES[rate_index];
        let s=session::Status{fps,dur:f64::from(frames)/fps,..Default::default()};
        let pos=s.snap(s.dur*f64::from(percent)/10000.);
        proptest::prop_assert!(pos>=0. && pos<s.dur);
        proptest::prop_assert!((s.snap(pos)-pos).abs()<1e-8);
        proptest::prop_assert!((pos*fps-(pos*fps).round()).abs()<1e-7);
        proptest::prop_assert_eq!((s.snap(s.dur)*fps).round() as u32,frames-1);
    }
    #[test]
    fn numbered_layers_are_grouped_once(n in 0u32..9999,count in 1u32..20){
        let paths=(n..n+count).map(|i|PathBuf::from(format!("场景.图层.{i:05}.exr"))).collect::<Vec<_>>();
        let grouped=group(paths.clone().into_iter(),true);
        proptest::prop_assert_eq!(&grouped[..],&paths[..1]);
        proptest::prop_assert_eq!(group(paths.clone().into_iter(),false),paths);
    }
}
