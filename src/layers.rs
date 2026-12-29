//! EXR parts and dot-delimited passes. Decode only the selected part and
//! largest resolution, retaining scene-linear float samples for libmpv.
use exr::meta::header::Header;
use exr::{
    block::reader::ChunksReader,
    prelude::{MetaData, SampleType, Vec2, f16},
};
use pvplayer::mpv::{Mpv, frames::Ticket};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, Weak},
};

#[derive(Clone, Debug)]
pub struct Pass {
    pub name: String,
    pub(crate) part: usize,
    pub(crate) size: Vec2<usize>,
    // Planar mpv order G B R [A]. Resolve names again on each frame as
    // renderers can add, remove or reorder unrelated passes during a shot.
    pub(crate) channels: Vec<String>,
    priority: u8,
}
impl Pass {
    pub(crate) fn is_data(&self) -> bool {
        self.priority >= 4
    }
    fn bytes(&self) -> usize {
        self.size.area() * self.channels.len() * 4
    }
    fn options(&self, fps: f64) -> String {
        let fmt = if self.channels.len() == 4 {
            "gbrapf32le"
        } else {
            "gbrpf32le"
        };
        format!(
            "demuxer=rawvideo,demuxer-rawvideo-w={},demuxer-rawvideo-h={},demuxer-rawvideo-fps={fps},demuxer-rawvideo-mp-format={fmt},demuxer-rawvideo-size={}",
            self.size.x(),
            self.size.y(),
            self.bytes()
        )
    }
}
pub(crate) fn passes(headers: &[Header]) -> Vec<Pass> {
    let mut out = vec![];
    for (part, h) in headers.iter().enumerate() {
        let size = h.layer_size;
        if h.deep
            || size.x() == 0
            || size.y() == 0
            || size.x() > 32768
            || size.y() > 32768
            || size.area() > 64 * 1024 * 1024
        {
            continue;
        }
        let part_name = h
            .own_attributes
            .layer_name
            .as_ref()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let mut groups = BTreeMap::<String, BTreeMap<String, String>>::new();
        for c in &h.channels.list {
            if c.sampling != Vec2(1, 1) {
                continue;
            }
            let name = c.name.to_string();
            let (prefix, suffix) = name.rsplit_once('.').unwrap_or(("", &name));
            groups
                .entry(prefix.into())
                .or_default()
                .insert(suffix.to_ascii_uppercase(), name);
        }
        for (prefix, mut map) in groups {
            let label = match (part_name.is_empty(), prefix.is_empty()) {
                (true, true) => "RGBA".to_string(),
                (false, true) => part_name.clone(),
                (true, false) => prefix.clone(),
                _ => format!("{part_name}.{prefix}"),
            };
            let mut emit = |name: String, channels: Vec<String>, priority: u8| {
                out.push(Pass {
                    name,
                    part,
                    size,
                    channels,
                    priority,
                });
            };
            let combined = map.contains_key("R") && map.contains_key("G") && map.contains_key("B");
            if let (Some(r), Some(g), Some(b)) = (map.get("R"), map.get("G"), map.get("B")) {
                let mut channels = vec![g.clone(), b.clone(), r.clone()];
                channels.extend(map.get("A").cloned());
                let priority = match label
                    .rsplit('.')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "image" | "combined" | "beauty" => 0,
                    "rgba" | "rgb" | "main" => 1,
                    _ if prefix.is_empty() => 2,
                    _ => 3,
                };
                emit(label.clone(), channels, priority);
                for used in ["R", "G", "B", "A"] {
                    map.remove(used);
                }
            }
            if let (Some(x), Some(y), Some(z)) = (map.get("X"), map.get("Y"), map.get("Z")) {
                let title = if label == "RGBA" {
                    "XYZ".into()
                } else if combined {
                    format!("{label}.XYZ")
                } else {
                    label
                };
                emit(title, vec![y.clone(), z.clone(), x.clone()], 4);
                for used in ["X", "Y", "Z"] {
                    map.remove(used);
                }
            }
            // A pass can have both RGBA and auxiliary scalar channels such as
            // Z or object IDs. Keep their original names for the depth tool.
            for key in map.values() {
                let title = if part_name.is_empty() {
                    key.clone()
                } else {
                    format!("{part_name}.{key}")
                };
                emit(title, vec![key.clone(); 3], 5);
            }
        }
    }
    out.sort_by_key(|p| p.priority);
    out
}
// The half crate dispatches to vectorized conversion where supported. EXR
// tiles can be unaligned, so only use typed slices when both casts succeed.
fn expand_half(src: &[u8], dst: &mut [u8]) {
    #[cfg(target_endian = "little")]
    if let (Ok(bits), Ok(floats)) = (
        bytemuck::try_cast_slice::<u8, u16>(src),
        bytemuck::try_cast_slice_mut::<u8, f32>(dst),
    ) {
        use half::slice::{HalfBitsSliceExt, HalfFloatSliceExt};
        bits.reinterpret_cast::<f16>().convert_to_f32_slice(floats);
        return;
    }
    scalar_half(src, dst)
}
fn scalar_half(src: &[u8], dst: &mut [u8]) {
    for (target, sample) in dst
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(src.as_chunks::<2>().0)
    {
        *target = f16::from_le_bytes(*sample).to_f32().to_le_bytes();
    }
}
// Interpolate invalid spans before resampling or converting to half floats.
// One-row GPU neighbours cannot bridge multi-row gaps. Never treat zero as
// missing, and keep the inspector's original f32 samples intact.
fn repair_depth(data: &mut [u8], width: usize) {
    let samples = data.as_chunks_mut::<4>().0;
    for i in 0..samples.len() {
        let value = f32::from_le_bytes(samples[i]);
        if value.is_finite() {
            continue;
        }
        // Positive infinity is a conventional far-plane / background value.
        // Do not extend a foreground object's depth into that background.
        if value == f32::INFINITY {
            samples[i] = 65504f32.to_le_bytes();
            continue;
        }
        let mut end = i + width;
        while end < samples.len() && !f32::from_le_bytes(samples[end]).is_finite() {
            if f32::from_le_bytes(samples[end]) == f32::INFINITY {
                samples[end] = 65504f32.to_le_bytes();
                break;
            }
            end += width;
        }
        let before = i.checked_sub(width).map(|j| f32::from_le_bytes(samples[j]));
        let after = samples.get(end).copied().map(f32::from_le_bytes);
        let a = before.or(after).unwrap_or(65504.) as f64;
        let b = after.unwrap_or(a as f32) as f64;
        for j in (i..end).step_by(width) {
            let t = (j + width - i) as f64 / (end + width - i) as f64;
            samples[j] = ((a + (b - a) * t) as f32).to_le_bytes();
        }
    }
}

fn decode(file: &Path, pass: &Pass, display: bool) -> io::Result<Vec<u8>> {
    let reader =
        exr::block::read(BufReader::new(File::open(file)?), false).map_err(io::Error::other)?;
    let h = reader
        .headers()
        .get(pass.part)
        .ok_or_else(|| io::Error::other("缺少 EXR Part"))?;
    if h.deep || h.layer_size != pass.size || h.max_block_byte_size() > 512 * 1024 * 1024 {
        return Err(io::Error::other("EXR 尺寸变化、深度像素或数据块过大"));
    }
    let mut planes = vec![None; h.channels.list.len()];
    for (plane, key) in pass.channels.iter().enumerate().rev() {
        let ch = h
            .channels
            .list
            .iter()
            .position(|c| c.name.to_string() == *key && c.sampling == Vec2(1, 1))
            .ok_or_else(|| io::Error::other(format!("缺少通道 {key}")))?;
        planes[ch] = Some((plane, h.channels.list[ch].sample_type));
    }
    let mut result = vec![0; pass.bytes()];
    let pixels = pass.size.area();
    let reader = reader
        .filter_chunks(false, |_, tile, index| {
            index.layer == pass.part && tile.is_largest_resolution_level()
        })
        .map_err(io::Error::other)?;
    let mut done = 0;
    reader
        .decompress_parallel(false, |meta, block| {
            for line in block.lines(&meta.headers[pass.part].channels) {
                let l = line.location;
                let Some((plane, ty)) = planes[l.channel] else {
                    continue;
                };
                let start = plane * pixels + l.position.y() * pass.size.x() + l.position.x();
                let target = &mut result[start * 4..(start + l.sample_count) * 4];
                match ty {
                    SampleType::F32 => target.copy_from_slice(line.value),
                    SampleType::F16 => expand_half(line.value, target),
                    SampleType::U32 => {
                        for (dst, src) in target
                            .as_chunks_mut::<4>()
                            .0
                            .iter_mut()
                            .zip(line.value.as_chunks::<4>().0)
                        {
                            dst.copy_from_slice(&(u32::from_le_bytes(*src) as f32).to_le_bytes());
                        }
                    }
                }
                done += l.sample_count;
            }
            Ok(())
        })
        .map_err(io::Error::other)?;
    if pass.channels[0] == pass.channels[1] {
        if display {
            repair_depth(&mut result[..pixels * 4], pass.size.x());
        }
        result.copy_within(..pixels * 4, pixels * 4);
        result.copy_within(..pixels * 4, pixels * 8);
        done += pixels * 2;
    }
    if done * 4 != result.len() {
        return Err(io::Error::other("EXR 数据块不完整"));
    }
    Ok(result)
}

// Cold reads are expensive for interleaved DWA passes. Keep a small hot set,
// then spool non-zero spans to a bounded delete-on-close file for repeat play.
#[derive(Default)]
struct Cache {
    spool: Option<File>,
    // None denotes contiguous full planes, Some stores the packed row length.
    index: HashMap<usize, (u64, Option<usize>)>,
    end: u64,
}
impl Cache {
    fn save(&mut self, key: usize, bytes: &[u8], stride: usize) {
        let Some(file) = &mut self.spool else { return };
        if self.index.contains_key(&key)
            || self.end + (bytes.len() + 8 * (bytes.len() / stride)) as u64 > 4 << 30
        {
            return;
        }
        // A dense 4K float frame already occupies 126.6 MiB. Decide from the
        // row endpoints first, without copying the planes into a second buffer.
        let mut bounds = Vec::with_capacity(bytes.len() / stride);
        let mut size = 0;
        for row in bytes.chunks_exact(stride) {
            let first = row
                .as_chunks::<32>()
                .0
                .iter()
                .position(|s| *s != [0u8; 32])
                .unwrap_or(row.len() / 32)
                * 32;
            let end = row
                .rchunks_exact(32)
                .position(|s| s != [0u8; 32])
                .map_or(row.len() % 32, |i| row.len() - i * 32)
                .max(first);
            bounds.push((first, end));
            size += 8 + end - first;
        }
        let mut spans;
        let (data, packed) = if size < bytes.len() - bytes.len() / 8 {
            spans = Vec::with_capacity(size);
            for (row, (first, end)) in bytes.chunks_exact(stride).zip(bounds) {
                spans.extend_from_slice(&(first as u32).to_le_bytes());
                spans.extend_from_slice(&((end - first) as u32).to_le_bytes());
                spans.extend_from_slice(&row[first..end]);
            }
            (spans.as_slice(), Some(size))
        } else {
            (bytes, None)
        };
        if file
            .seek(SeekFrom::Start(self.end))
            .and_then(|_| file.write_all(data))
            .is_ok()
        {
            self.index.insert(key, (self.end, packed));
            self.end += data.len() as u64;
        } else {
            self.spool = None;
            self.index.clear();
        }
    }
    fn restore(&mut self, key: usize, len: usize, stride: usize) -> Option<Vec<u8>> {
        let (pos, size) = *self.index.get(&key)?;
        let file = self.spool.as_mut()?;
        file.seek(SeekFrom::Start(pos)).ok()?;
        let Some(size) = size else {
            let mut bytes = vec![0; len];
            file.read_exact(&mut bytes).ok()?;
            return Some(bytes);
        };
        let mut spans = vec![0; size];
        file.read_exact(&mut spans).ok()?;
        let mut src = &spans[..];
        let mut bytes = vec![0; len];
        for row in bytes.chunks_exact_mut(stride) {
            let first = u32::from_le_bytes(src.get(..4)?.try_into().ok()?) as usize;
            let count = u32::from_le_bytes(src.get(4..8)?.try_into().ok()?) as usize;
            row.get_mut(first..first + count)?
                .copy_from_slice(src.get(8..8 + count)?);
            src = &src[8 + count..];
        }
        Some(bytes)
    }
}
type Plane = Arc<Vec<u8>>;
type Pending = (usize, Weak<Vec<u8>>);

// Queue weak references only. A slow or full disk can never pin a backlog of
// 4K frames. The writer owns no playback state and exits when the stream ends.
struct Spill {
    disk: Arc<Mutex<Cache>>,
    count: Arc<std::sync::atomic::AtomicUsize>,
    writer: Option<std::sync::mpsc::SyncSender<Pending>>,
}
impl Spill {
    fn new(file: File, stride: usize, limit: usize) -> Self {
        let disk = Arc::new(Mutex::new(Cache {
            spool: Some(file),
            ..Cache::default()
        }));
        let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        // When only one frame fits, keep the old synchronous path. Otherwise
        // reserve a frame for the active write, including after LRU eviction.
        let writer = (limit > 1)
            .then(|| {
                let (tx, rx) = std::sync::mpsc::sync_channel::<Pending>(1);
                let file = disk.clone();
                let total = count.clone();
                std::thread::Builder::new()
                    .name("exr-spool".into())
                    .spawn(move || {
                        while let Ok((key, pending)) = rx.recv() {
                            let Some(data) = pending.upgrade() else {
                                continue;
                            };
                            let Ok(mut cache) = file.lock() else { break };
                            cache.save(key, &data, stride);
                            total.store(cache.index.len(), std::sync::atomic::Ordering::Relaxed);
                            if cache.spool.is_none() {
                                break;
                            }
                        }
                    })
                    .ok()
                    .map(|_| tx)
            })
            .flatten();
        Self {
            disk,
            count,
            writer,
        }
    }
    fn offer(&self, key: usize, data: &Plane, stride: usize) {
        if let Some(writer) = &self.writer {
            let _ = writer.try_send((key, Arc::downgrade(data)));
        } else if let Ok(mut disk) = self.disk.lock() {
            disk.save(key, data, stride);
            self.count
                .store(disk.index.len(), std::sync::atomic::Ordering::Relaxed);
        }
    }
    fn read(&self, key: usize, len: usize, stride: usize) -> Option<Vec<u8>> {
        // Never wait behind a write on an unrelated frame.
        self.disk.try_lock().ok()?.restore(key, len, stride)
    }
}
struct Frames {
    files: Arc<[PathBuf]>,
    pass: Pass,
    limit: usize,
    hot: Mutex<VecDeque<(usize, Plane)>>,
    miss: Mutex<()>,
    spill: Option<Spill>,
    error: Mutex<Option<String>>,
}
impl Frames {
    fn resident(&self, n: usize) -> Option<Plane> {
        let mut hot = self.hot.lock().ok()?;
        let i = hot.iter().position(|item| item.0 == n)?;
        let hit = hot.remove(i)?;
        let data = hit.1.clone();
        hot.push_back(hit);
        Some(data)
    }
    fn frame(&self, n: usize) -> io::Result<Plane> {
        if let Some(data) = self.resident(n) {
            return Ok(data);
        }
        // A preview and playback may have separate cursors. Serialize misses
        // only, so either cursor can seek a hot frame during a long DWA decode.
        let _miss = self
            .miss
            .lock()
            .map_err(|_| io::Error::other("EXR 缓存中断"))?;
        if let Some(data) = self.resident(n) {
            return Ok(data);
        }
        let stride = self.pass.size.x() * 4;
        let data = if let Some(bytes) = self
            .spill
            .as_ref()
            .and_then(|s| s.read(n, self.pass.bytes(), stride))
        {
            Arc::new(bytes)
        } else {
            let data = Arc::new(decode(&self.files[n], &self.pass, true).inspect_err(|e| {
                *self.error.lock().unwrap() = Some(format!("EXR 第 {} 帧 · {e}", n + 1));
            })?);
            if let Some(s) = &self.spill {
                s.offer(n, &data, stride);
            }
            data
        };
        let mut hot = self
            .hot
            .lock()
            .map_err(|_| io::Error::other("EXR 缓存中断"))?;
        if hot.len() >= self.limit {
            hot.pop_front();
        }
        hot.push_back((n, data.clone()));
        Ok(data)
    }
}
struct Cursor {
    frames: Arc<Frames>,
    at: u64,
    current: Option<(usize, Arc<Vec<u8>>)>,
}
impl Seek for Cursor {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let len = self.frames.pass.bytes() as u64 * self.frames.files.len() as u64;
        let pos = match from {
            SeekFrom::End(d) => len.checked_add_signed(d),
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(d) => self.at.checked_add_signed(d),
        };
        self.at = pos
            .filter(|&n| n <= len)
            .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}
impl Read for Cursor {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        let size = self.frames.pass.bytes();
        let n = self.at as usize / size;
        if n >= self.frames.files.len() || dst.is_empty() {
            return Ok(0);
        }
        if self.current.as_ref().is_none_or(|v| v.0 != n) {
            self.current = Some((n, self.frames.frame(n)?));
        }
        let data = &self.current.as_ref().unwrap().1[self.at as usize % size..];
        let len = data.len().min(dst.len());
        dst[..len].copy_from_slice(&data[..len]);
        self.at += len as u64;
        Ok(len)
    }
}

static ACTIVE: LazyLock<Mutex<HashMap<PathBuf, Weak<LayerStream>>>> =
    LazyLock::new(Default::default);
struct LayerStream {
    ticket: Ticket,
    frames: Arc<Frames>,
    opts: String,
}
pub struct FloatFrame {
    pub width: usize,
    pub height: usize,
    pub(crate) data: Vec<u8>,
}
impl FloatFrame {
    pub fn read(file: &Path, selected: Option<&Pass>) -> Option<Self> {
        let default;
        let pass = if let Some(p) = selected {
            p
        } else {
            default = passes(&MetaData::read_from_file(file, false).ok()?.headers);
            default.first()?
        };
        // Keep the inspector independent of the playback cache and cap
        // the extra allocation for large renders.
        if pass.bytes() > 256 * 1024 * 1024 {
            return None;
        }
        Some(Self {
            width: pass.size.x(),
            height: pass.size.y(),
            data: decode(file, pass, false).ok()?,
        })
    }
    pub fn rgba(&self, x: usize, y: usize) -> [f32; 4] {
        let at = |plane: usize| {
            let i = ((plane * self.height + y) * self.width + x) * 4;
            self.data
                .get(i..i + 4)
                .map(|b| f32::from_le_bytes(b.try_into().unwrap()))
                .unwrap_or(1.)
        };
        [at(2), at(0), at(1), at(3)]
    }
}
pub struct Layers {
    pub list: Vec<Pass>,
    pub selected: usize,
    key: PathBuf,
    stream: Arc<LayerStream>,
    fps: f64,
    mb: usize,
}
impl Drop for Layers {
    fn drop(&mut self) {
        ACTIVE.lock().unwrap().remove(&self.key);
    }
}
#[derive(Default)]
pub struct ExrSource {
    pub layers: Option<Layers>,
    pub gray_float: bool,
    pub color: crate::exr_color::Source,
}

fn direct_channels(h: &Header) -> bool {
    // OpenEXR channel lists are sorted by name. FFmpeg's RGB and gray
    // decoders need complete planes. Route isolated A, R, etc. via passes.
    let mut names = h.channels.list.iter().map(|c| c.name.to_string());
    let expected: &[&str] = match names.len() {
        1 => &["Y"],
        3 => &["B", "G", "R"],
        4 => &["A", "B", "G", "R"],
        _ => return false,
    };
    h.channels.list.iter().all(|c| c.sampling == Vec2(1, 1))
        && names.by_ref().eq(expected.iter().copied())
}
impl Layers {
    pub fn detect(key: &Path, files: &[PathBuf], fps: f64, mb: usize) -> Result<ExrSource, String> {
        let Ok(meta) = MetaData::read_from_file(&files[0], false) else {
            return Ok(ExrSource::default());
        };
        let Some(h) = meta.headers.first() else {
            return Err("EXR 缺少图像头".into());
        };
        let color = crate::exr_color::Source::header(h);
        let scalar_piz = h.compression == exr::prelude::Compression::PIZ
            && h.channels.list.len() == 1
            && h.channels.list[0].sample_type == SampleType::F32;
        if meta.headers.len() == 1
            && !scalar_piz
            && !h.deep
            && !matches!(
                h.compression,
                exr::prelude::Compression::DWAA(_) | exr::prelude::Compression::DWAB(_)
            )
            && direct_channels(h)
        {
            let gray_float = h.channels.list.len() == 1
                && h.channels.list[0].name.to_string() == "Y"
                && h.channels.list[0].sample_type == SampleType::F32;
            return Ok(ExrSource {
                layers: None,
                gray_float,
                color,
            });
        }
        let list = passes(&meta.headers);
        let first = list
            .first()
            .ok_or("没有可读的平面 EXR 图层，暂不支持 Deep EXR")?;
        let stream = Self::make(key, first, files.into(), fps, mb);
        Ok(ExrSource {
            layers: Some(Self {
                list,
                selected: 0,
                key: key.to_owned(),
                stream,
                fps,
                mb,
            }),
            gray_float: false,
            color,
        })
    }
    fn make(
        key: &Path,
        pass: &Pass,
        files: Arc<[PathBuf]>,
        fps: f64,
        mb: usize,
    ) -> Arc<LayerStream> {
        let limit = ((mb << 20) / pass.bytes()).clamp(1, 64);
        let spool = if files.len() <= limit {
            None
        } else {
            File::options()
                .read(true)
                .write(true)
                .create_new(true)
                .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE)
                .open(key.with_extension(format!(
                    "{}.{}.cache",
                    pass.part,
                    std::time::UNIX_EPOCH
                        .elapsed()
                        .unwrap_or_default()
                        .as_nanos()
                )))
                .ok()
        };
        let spill = spool.map(|file| Spill::new(file, pass.size.x() * 4, limit));
        let writing = spill.as_ref().is_some_and(|s| s.writer.is_some());
        let frames = Arc::new(Frames {
            files,
            pass: pass.clone(),
            limit: limit - usize::from(writing),
            spill,
            hot: Mutex::default(),
            miss: Mutex::default(),
            error: Mutex::default(),
        });
        let owner = frames.clone();
        let ticket = Ticket::new(move || {
            Box::new(Cursor {
                frames: owner.clone(),
                at: 0,
                current: None,
            })
        });
        let stream = Arc::new(LayerStream {
            ticket,
            frames,
            opts: pass.options(fps),
        });
        ACTIVE
            .lock()
            .unwrap()
            .insert(key.to_owned(), Arc::downgrade(&stream));
        stream
    }
    pub fn switch(&mut self, n: usize) -> bool {
        if n == self.selected || n >= self.list.len() {
            return false;
        }
        self.stream = Self::make(
            &self.key,
            &self.list[n],
            self.stream.frames.files.clone(),
            self.fps,
            self.mb,
        );
        self.selected = n;
        true
    }
    pub fn cached(&self) -> usize {
        let f = &self.stream.frames;
        let disk = f
            .spill
            .as_ref()
            .map_or(0, |s| s.count.load(std::sync::atomic::Ordering::Relaxed));
        disk.max(f.hot.try_lock().map_or(0, |hot| hot.len()))
    }
    pub fn error(&self) -> Option<String> {
        self.stream.frames.error.lock().ok()?.take()
    }
    pub fn source(&self) -> (String, &str) {
        (self.stream.ticket.url(), &self.stream.opts)
    }
}
pub fn preview(m: &Mpv, path: &Path) -> bool {
    let stream = ACTIVE.lock().unwrap().get(path).and_then(Weak::upgrade);
    if let Some(s) = stream {
        m.command(
            81,
            &[
                "loadfile",
                &s.ticket.url(),
                "replace",
                "-1",
                &format!("{},cache=no,demuxer-readahead-secs=0", s.opts),
            ],
        );
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    fn fresh(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "pv-{}-{}-{name}",
            std::process::id(),
            std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos()
        ))
    }
    #[test]
    fn depth_reconstruction_preserves_valid_values_and_column_boundaries() {
        let nan = f32::NAN;
        let source = [
            nan, 0., nan, 1., nan, nan, nan, nan, nan, 3., 6., nan, nan, 65536., nan,
        ];
        let mut bytes = source
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect::<Vec<_>>();
        repair_depth(&mut bytes, 3);
        let restored = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect::<Vec<_>>();
        assert_eq!(
            restored,
            [
                1., 0., 65504., 1., 2., 65504., 2., 4., 65504., 3., 6., 65504., 3., 65536., 65504.
            ]
        );
    }
    #[test]
    fn color_pass_keeps_sibling_depth_and_ids_and_isolated_planes() {
        use exr::prelude::ChannelDescription;
        let header = |names: &[&str]| {
            Header::new(
                "View".into(),
                (12, 8),
                names
                    .iter()
                    .map(|&n| ChannelDescription::named(n, SampleType::F32))
                    .collect(),
            )
        };
        for names in [&["B", "G", "R"][..], &["A", "B", "G", "R"], &["Y"]] {
            assert!(direct_channels(&header(names)));
        }
        for name in ["A", "R", "G", "B", "Z"] {
            let h = header(&[name]);
            assert!(!direct_channels(&h));
            assert_eq!(passes(&[h])[0].channels, [name; 3]);
        }
        let h = header(&["A", "B", "G", "ID", "R", "Z"]);
        let list = passes(&[h]);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].channels, ["G", "B", "R", "A"]);
        assert_eq!(list[1].channels, ["ID"; 3]);
        assert_eq!(list[2].channels, ["Z"; 3]);
    }
    #[test]
    fn stalled_spool_does_not_block_decode_or_pin_a_backlog() {
        use std::time::{Duration, Instant};
        let path = fresh("spill");
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE)
            .open(&path)
            .unwrap();
        let spill = Spill::new(file, 256, 3);
        assert!(spill.writer.is_some());
        let data = Arc::new(vec![92u8; 3072]);
        let lock = spill.disk.lock().unwrap();
        spill.offer(1, &data, 256);
        let start = Instant::now();
        while Arc::strong_count(&data) == 1 && start.elapsed() < Duration::from_secs(5) {
            std::thread::yield_now();
        }
        assert_eq!(Arc::strong_count(&data), 2);
        let pending = Arc::new(vec![64u8; 3072]);
        let weak = Arc::downgrade(&pending);
        for n in 2..10_000 {
            spill.offer(n, &pending, 256);
        }
        assert!(spill.read(1, data.len(), 256).is_none());
        drop(pending);
        assert!(weak.upgrade().is_none());
        drop(lock);
        let start = Instant::now();
        let restored = loop {
            if let Some(bytes) = spill.read(1, data.len(), 256) {
                break bytes;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(&restored, data.as_ref());
        drop(spill);
        let start = Instant::now();
        while !matches!(path.try_exists(), Ok(false)) {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    #[test]
    fn preview_hits_resident_frames_during_another_cursor_miss() {
        let frame = Arc::new(vec![0; 60]);
        let frames = Frames {
            files: vec![PathBuf::new(); 2].into(),
            pass: Pass {
                part: 0,
                size: Vec2(5, 1),
                channels: vec![String::new(); 3],
                name: "rgb".into(),
                priority: 0,
            },
            limit: 2,
            hot: Mutex::new(VecDeque::from([
                (0, frame.clone()),
                (1, Arc::new(vec![1; 60])),
            ])),
            miss: Mutex::default(),
            spill: None,
            error: Mutex::default(),
        };
        let _miss = frames.miss.lock().unwrap();
        assert!(Arc::ptr_eq(&frames.frame(0).unwrap(), &frame));
        assert_eq!(frames.hot.lock().unwrap().front().unwrap().0, 1);
    }
    proptest! {
        #[test]
        fn named_exr_pass_beats_auxiliary_channels(
            pass in prop::sample::select(vec!["Beauty","Combined","Image"]),
            half in any::<bool>(),alpha in any::<bool>(),width in 1usize..8193) {
            use exr::prelude::ChannelDescription;
            let mut names=vec!["depth.Z".to_string(),"normal.X".to_string()];
            let mut expected=vec![format!("{pass}.G"),format!("{pass}.B"),format!("{pass}.R")];
            if alpha {expected.push(format!("{pass}.A"));}
            names.extend(expected.clone());
            names.sort();
            let channels=names.iter().map(|s|ChannelDescription::named(s.as_str(),if half {SampleType::F16}else{SampleType::F32})).collect();
            let h=Header::new("View".into(),(width,8),channels);
            let selected=passes(&[h]);
            prop_assert_eq!(&selected[0].channels,&expected);
            prop_assert_eq!(selected[0].bytes(),width*8*4*expected.len());
        }

        #[test]
        fn cache_preserves_every_bit(width in 1usize..361,rows in 1usize..12,samples in prop::collection::vec((0usize..65536,any::<u8>()),0..160)){
            let stride=width*4;
            let mut bytes=vec![0u8;rows*stride];
            for (pos,value) in samples{bytes[pos%(rows*stride)]=value}
            let file=fresh("spans");
            let spool=File::options().read(true).write(true).create_new(true)
                .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE).open(&file).unwrap();
            let mut cache=Cache{spool:Some(spool),..Cache::default()};
            cache.save(0,&bytes,stride);
            cache.save(1,&vec![0;bytes.len()],stride);
            prop_assert_eq!(cache.restore(0,bytes.len(),stride),Some(bytes));
            drop(cache);
            // A directory entry can outlive our last handle briefly on Windows.
            // Check disappearance, never treat a permission error as deletion.
            let since=std::time::Instant::now();
            while !matches!(file.try_exists(),Ok(false)) && since.elapsed()<std::time::Duration::from_secs(1){
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            prop_assert!(matches!(file.try_exists(),Ok(false)));
        }
        #[test]
        fn arbitrary_reads_and_seeks_match_flat_frames(n in 1usize..5,offset in 0usize..400,len in 0usize..176) {
            let size=5*12;
            let mut hot=VecDeque::new();
            let mut flat=Vec::new();
            for i in 0..n {
                let frame=vec![i as u8+1;size];
                flat.extend_from_slice(&frame);
                hot.push_back((i,Arc::new(frame)));
            }
            let pass=Pass{part:0,size:Vec2(5,1),channels:vec![String::new();3],name:"rgb".into(),priority:0};
            let frames=Arc::new(Frames{files:vec![PathBuf::new();n].into(),pass,limit:n,hot:Mutex::new(hot),miss:Mutex::default(),spill:None,error:Mutex::default()});
            let mut cur=Cursor{frames,at:0,current:None};
            let ok=cur.seek(SeekFrom::Start(offset as u64)).is_ok();
            prop_assert_eq!(ok,offset<=flat.len());
            if ok{
                let mut actual=vec![];
                cur.by_ref().take(len as u64).read_to_end(&mut actual).unwrap();
                prop_assert_eq!(actual.as_slice(),&flat[offset..(offset+len).min(flat.len())]);
            }
        }
    }
    #[test]
    fn multipart_prefers_beauty_preserving_half_float_and_alpha() {
        use exr::prelude::*;
        let path = fresh("layers.exr");
        let size = Vec2(19, 17);
        let other = Layer::new(
            size,
            LayerAttributes::named("AO"),
            Encoding::FAST_LOSSLESS,
            SpecificChannels::rgb(|_| (0.1f32, 0.2f32, 0.3f32)),
        );
        let image = Layer::new(
            size,
            LayerAttributes::named("Combined"),
            Encoding::FAST_LOSSLESS,
            SpecificChannels::rgba(|_| (2.25f32, f16::from_f32(0.25), -0.5f32, f16::from_f32(0.5))),
        );
        Image::empty(ImageAttributes::new(IntegerBounds::from_dimensions(size)))
            .with_layer(other)
            .with_layer(image)
            .write()
            .to_file(&path)
            .unwrap();
        let list = passes(&MetaData::read_from_file(&path, false).unwrap().headers);
        assert_eq!(list[0].name, "Combined");
        let data = decode(&path, &list[0], false).unwrap();
        let raw = FloatFrame::read(&path, Some(&list[0])).unwrap();
        assert_eq!(raw.rgba(7, 9), [2.25, 0.25, -0.5, 0.5]);
        for (plane, sample) in [0.25f32, -0.5, 2.25, 0.5].iter().enumerate() {
            assert!(
                data[plane * size.area() * 4..][..size.area() * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|x| *x == sample.to_le_bytes())
            );
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn all_half_values_match_scalar_on_aligned_and_offset_tiles() {
        let bits: Vec<u8> = (0..=u16::MAX).flat_map(u16::to_le_bytes).collect();
        let mut reference = vec![0; bits.len() * 2];
        scalar_half(&bits, &mut reference);
        for offset in 0..=1 {
            let mut src = vec![0u8; offset];
            src.extend_from_slice(&bits);
            let mut dst = vec![0; reference.len() + offset];
            expand_half(&src[offset..], &mut dst[offset..]);
            for (got, want) in dst[offset..]
                .as_chunks::<4>()
                .0
                .iter()
                .zip(reference.as_chunks::<4>().0)
            {
                assert!(
                    got == want
                        || f32::from_le_bytes(*got).is_nan() && f32::from_le_bytes(*want).is_nan()
                );
            }
        }
    }
    #[test]
    fn cache_4k_throughput() {
        if std::env::var_os("PV_CACHE_BENCH").is_none() {
            return;
        }
        let mut dense = vec![0x3fu8; 3840 * 2160 * 4 * 4];
        let input = vec![0x37u8; 3840 * 2];
        for (label, expand) in [
            ("scalar", scalar_half as fn(&[u8], &mut [u8])),
            ("slice", expand_half),
        ] {
            let mut samples = Vec::new();
            for _ in 0..5 {
                let start = std::time::Instant::now();
                for row in dense.as_chunks_mut::<{ 3840 * 4 }>().0 {
                    expand(std::hint::black_box(&input), row);
                }
                std::hint::black_box(&dense);
                samples.push(start.elapsed().as_micros());
            }
            samples.sort_unstable();
            eprintln!("HALF {label} us={}", samples[2]);
        }
        dense.fill(0x3f);
        for (name, sparse) in [("dense", false), ("sparse", true)] {
            if sparse {
                for row in dense.as_chunks_mut::<{ 3840 * 4 }>().0 {
                    row[..1680 * 4].fill(0);
                    row[2160 * 4..].fill(0);
                }
            }
            let file = fresh("cachebench");
            let spool = File::options()
                .read(true)
                .write(true)
                .create_new(true)
                .custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE)
                .open(file)
                .unwrap();
            let mut cache = Cache {
                spool: Some(spool),
                ..Cache::default()
            };
            let mut save = Vec::new();
            let mut read = Vec::new();
            for key in 0..5 {
                let t = std::time::Instant::now();
                cache.save(key, &dense, 3840 * 4);
                save.push(t.elapsed().as_micros());
                let t = std::time::Instant::now();
                let copy = cache.restore(key, dense.len(), 3840 * 4).unwrap();
                read.push(t.elapsed().as_micros());
                assert_eq!(copy, dense);
            }
            save.sort_unstable();
            read.sort_unstable();
            eprintln!(
                "CACHE {name} write_us={} read_us={} bytes={}",
                save[2],
                read[2],
                cache.end / 5
            );
        }
    }
    #[test]
    #[ignore = "Set PV_EXR_TEST to a local multi-channel EXR"]
    fn repeat_frame_benchmark() {
        let Some(input) = std::env::var_os("PV_EXR_TEST") else {
            return;
        };
        let f = PathBuf::from(input);
        let layers = Layers::detect(&fresh("test.pvframes"), &[f], 24., 96)
            .unwrap()
            .layers
            .unwrap();
        let stream = &layers.stream.frames;
        let mut dst = vec![0; stream.pass.bytes()];
        let mut times = vec![];
        for _ in 0..24 {
            let t = std::time::Instant::now();
            let mut cur = Cursor {
                frames: stream.clone(),
                at: 0,
                current: None,
            };
            cur.read_exact(std::hint::black_box(&mut dst)).unwrap();
            times.push(t.elapsed().as_secs_f64() * 1000.);
            std::hint::black_box(&dst);
        }
        let first = times.remove(0);
        times.sort_by(f64::total_cmp);
        eprintln!(
            "one complete {} byte frame, cold={first:.3} ms, hot median={:.3} ms, {:.1}x",
            dst.len(),
            times[11],
            first / times[11]
        );
        assert!(dst.iter().any(|v| *v != 0));
        assert!(stream.spill.is_none());
        assert_eq!(stream.frame(0).unwrap().as_slice(), dst);
    }
}
