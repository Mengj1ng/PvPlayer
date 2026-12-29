//! Sparse preview for large, constant-rate Baseline AVC files. Read only the
//! independently decodable samples, never the intervening hours of P frames.
//! A seek to the precise playback frame always goes through mpv.
use super::{child, u32_at};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
};

#[derive(Clone)]
pub(crate) struct Samples {
    config: Vec<u8>,
    offsets: Vec<(u64, usize)>,
    times: Vec<f64>,
}
impl Samples {
    pub(super) fn parse(table: &[u8], sizes: &[u8], count: usize, times: &[f64]) -> Option<Self> {
        let desc = child(table, b"stsd")?;
        if u32_at(desc, 4)? != 1 || u32_at(child(table, b"stts")?, 4)? != 1 || count > 500_000 {
            return None;
        }
        let avc = child(desc.get(8..)?, b"avc1")?;
        let cfg = child(avc.get(78..)?, b"avcC")?;
        if cfg.get(..2)? != [1, 66] || cfg.get(4)? & 3 != 3 {
            return None;
        }
        let mut config = Vec::new();
        let mut pos = 5;
        for kind in [7, 8] {
            let n = *cfg.get(pos)? & if kind == 7 { 31 } else { 255 };
            if n == 0 {
                return None;
            }
            pos += 1;
            for _ in 0..n {
                let len = u16::from_be_bytes(cfg.get(pos..pos + 2)?.try_into().ok()?) as usize;
                pos += 2;
                let unit = cfg.get(pos..pos + len)?;
                if unit.first()? & 31 != kind || config.len() + 4 + len > 65536 {
                    return None;
                }
                config.extend([0, 0, 0, 1]);
                config.extend(unit);
                pos += len;
            }
        }
        let keys = child(table, b"stss")?;
        if u32_at(keys, 4)? as usize != times.len() {
            return None;
        }
        let (chunks, stride) = child(table, b"co64")
            .map(|s| (s, 8))
            .or_else(|| child(table, b"stco").map(|s| (s, 4)))?;
        let runs = child(table, b"stsc")?;
        let n = u32_at(chunks, 4)? as usize;
        let groups = u32_at(runs, 4)? as usize;
        if n > count || !(1..=n).contains(&groups) || u32_at(runs, 8)? != 1 {
            return None;
        }
        let mut offsets = Vec::with_capacity(times.len());
        let (mut group, mut sample, mut total) = (0, 0, 0usize);
        for chunk in 1..=n {
            if group + 1 < groups && u32_at(runs, 8 + (group + 1) * 12)? as usize == chunk {
                group += 1;
            }
            let len = u32_at(runs, 12 + group * 12)? as usize;
            if len == 0 || sample + len > count || u32_at(runs, 16 + group * 12)? != 1 {
                return None;
            }
            let p = 8 + (chunk - 1) * stride;
            let mut at = if stride == 8 {
                u64::from_be_bytes(chunks.get(p..p + 8)?.try_into().ok()?)
            } else {
                u32_at(chunks, p)? as u64
            };
            for _ in 0..len {
                let size = u32_at(sizes, 12 + sample * 4)? as usize;
                sample += 1;
                if offsets.len() < times.len()
                    && u32_at(keys, 8 + offsets.len() * 4)? as usize == sample
                {
                    total += size;
                    if !(5..=4_000_000).contains(&size) || total > 256 << 20 {
                        return None;
                    }
                    offsets.push((at, size));
                }
                at = at.checked_add(size as u64)?;
            }
        }
        (group + 1 == groups && sample == count && offsets.len() == times.len()).then(|| Self {
            config,
            offsets,
            times: times.to_vec(),
        })
    }

    fn stream(&self, path: &Path, mut pipe: impl Write, shared: &Shared) -> Option<()> {
        let mut file = File::open(path).ok()?;
        let size = file.metadata().ok()?.len();
        pipe.write_all(&self.config).ok()?;
        let mut buf = Vec::new();
        let mut fast = 0u8;
        for &(offset, len) in &self.offsets {
            // Let a cache-hot index finish during a drag, but yield before
            // another random seek as soon as a read stalls. The foreground
            // decoder always wins when its buffer runs low.
            while shared.should_wait(fast) && !shared.stop.load(Ordering::Acquire) {
                std::thread::sleep(std::time::Duration::from_millis(16));
            }
            if shared.stop.load(Ordering::Acquire) || offset.checked_add(len as u64)? > size {
                return None;
            }
            buf.resize(len, 0);
            let start = std::time::Instant::now();
            file.seek(SeekFrom::Start(offset)).ok()?;
            file.read_exact(&mut buf).ok()?;
            fast = if start.elapsed().as_micros() < 1000 {
                fast.saturating_add(1)
            } else {
                0
            };
            idr(&mut buf)?;
            pipe.write_all(&buf).ok()?;
        }
        Some(())
    }
}

// Convert length-prefixed samples to Annex B. Reject dependent pictures,
// in-band configuration changes and ambiguous access units.
fn idr(mut packet: &mut [u8]) -> Option<()> {
    let mut found = false;
    while !packet.is_empty() {
        let size = u32_at(packet, 0)? as usize;
        let (head, body) = packet.split_at_mut_checked(4)?;
        let (nal, rest) = body.split_at_mut_checked(size)?;
        match nal.first()? & 31 {
            5 => found = true,
            6 | 9 | 12 => (),
            _ => return None,
        }
        head.copy_from_slice(&[0, 0, 0, 1]);
        packet = rest;
    }
    found.then_some(())
}

type Images = Vec<(f64, Box<[u8]>)>;
#[derive(Default)]
struct Shared {
    images: OnceLock<Images>,
    stop: AtomicBool,
    min_fast_reads: AtomicU8,
}
impl Shared {
    fn should_wait(&self, fast: u8) -> bool {
        let min = self.min_fast_reads.load(Ordering::Relaxed);
        min == u8::MAX || fast < min
    }
}
pub(crate) struct Cache(Arc<Shared>);
impl Drop for Cache {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Release);
    }
}
impl Cache {
    pub(crate) fn throttle(&self, pause: bool, dragging: bool) {
        let min = if pause {
            u8::MAX
        } else if dragging {
            8
        } else {
            0
        };
        self.0.min_fast_reads.store(min, Ordering::Relaxed);
    }
    pub(crate) fn get(&self, t: f64) -> Option<&[u8]> {
        let images = self.0.images.get()?;
        let i = images.binary_search_by(|(pts, _)| pts.total_cmp(&t)).ok()?;
        Some(&images[i].1)
    }
    pub(crate) fn start(path: &Path, samples: &Samples, filter: String, budget: usize) -> Self {
        let shared = Arc::<Shared>::default();
        let worker = shared.clone();
        let file = path.to_owned();
        let samples = samples.clone();
        let _ = std::thread::Builder::new()
            .name("sync-preview".into())
            .spawn(move || {
                if let Some(images) = decode(&file, &samples, &filter, budget, &worker) {
                    let _ = worker.images.set(images);
                }
            });
        Self(shared)
    }
}

fn decode(
    file: &Path,
    samples: &Samples,
    filter: &str,
    mut budget: usize,
    shared: &Shared,
) -> Option<Images> {
    let mut child = Command::new(crate::studio::ffmpeg()?)
        .creation_flags(0x08004000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .args([
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-protocol_whitelist",
            "pipe",
            "-threads",
            "4",
            "-f",
            "h264",
            "-i",
            "pipe:0",
            "-filter_threads",
            "2",
            "-vf",
            filter,
            "-fps_mode",
            "passthrough",
            "-c:v",
            "mjpeg",
            "-q:v",
            "3",
            "-threads",
            "4",
            "-f",
            "image2pipe",
            "pipe:1",
        ])
        .spawn()
        .ok()?;
    let input = child.stdin.take()?;
    let mut output = BufReader::with_capacity(65536, child.stdout.take()?);
    let images = std::thread::scope(|scope| {
        let writer = std::thread::Builder::new()
            .name("sync-samples".into())
            .spawn_scoped(scope, move || samples.stream(file, input, shared))
            .ok();
        let result = (|| {
            writer.as_ref()?;
            let mut frames = Vec::with_capacity(samples.times.len());
            for &pts in &samples.times {
                let mut bytes = Vec::new();
                loop {
                    if shared.stop.load(Ordering::Relaxed)
                        || (&mut output)
                            .take((budget.min(4_000_000) + 1 - bytes.len()) as u64)
                            .read_until(0xd9, &mut bytes)
                            .ok()?
                            == 0
                        || bytes.len() > budget.min(4_000_000)
                    {
                        return None;
                    }
                    if bytes.ends_with(&[0xff, 0xd9]) {
                        break;
                    }
                }
                if !bytes.starts_with(&[0xff, 0xd8]) {
                    return None;
                }
                budget -= bytes.len();
                frames.push((pts, bytes.into_boxed_slice()));
            }
            // Only publish after the decoder produced exactly one frame per IDR.
            output.fill_buf().ok()?.is_empty().then_some(frames)
        })();
        if result.is_none() {
            shared.stop.store(true, Ordering::Release);
            let _ = child.kill();
        }
        writer?.join().ok()??;
        result
    });
    child.wait().ok()?.success().then_some(images)?
}

#[test]
#[ignore = "requires the long Baseline MP4"]
fn key_sparse_decode() {
    let Some(file) = std::env::var_os("PV_KEY_FILE") else {
        return;
    };
    let file = Path::new(&file);
    if !super::threaded_seek(file) {
        return;
    }
    let idx = super::read_index(file, 0).unwrap();
    let samples = idx.samples.expect("sync table");
    eprintln!(
        "INDEX {} keyframes, {} bytes",
        samples.times.len(),
        samples.offsets.iter().map(|(_, size)| size).sum::<usize>()
    );
    let start = std::time::Instant::now();
    let stop = Shared::default();
    samples.stream(file, std::io::sink(), &stop).expect("NALs");
    for width in [1920, 3840] {
        let frames=decode(file,&samples,&format!("scale={width}:-2:flags=lanczos:out_range=pc:in_color_matrix=bt709:out_color_matrix=bt601,format=yuvj420p"),384<<20,&stop).expect("decode");
        let bytes: usize = frames.iter().map(|(_, im)| im.len()).sum();
        eprintln!(
            "INDEX {} {bytes} bytes in {}ms",
            width,
            start.elapsed().as_millis()
        );
        assert_eq!(frames.len(), idx.sync.len());
    }
}

#[test]
fn cold_index_yields_during_drag_and_resumes_afterwards() {
    let index = Cache(Arc::default());
    index.throttle(false, true);
    assert!(index.0.should_wait(0));
    assert!(!index.0.should_wait(8));
    index.throttle(true, true);
    assert!(index.0.should_wait(u8::MAX));
    index.throttle(false, false);
    assert!(!index.0.should_wait(0));
}

#[test]
fn rejects_truncated_and_non_sync_samples() {
    let packet = [0, 0, 0, 2, 9, 0x10, 0, 0, 0, 2, 0x65, 0x88];
    for i in 0..packet.len() {
        assert!(idr(&mut packet[..i].to_vec()).is_none());
    }
    let mut valid = packet;
    idr(&mut valid).unwrap();
    assert_eq!(&valid[6..10], &[0, 0, 0, 1]);
    for kind in [1, 7, 8, 0] {
        let mut invalid = packet;
        invalid[10] = kind;
        assert!(idr(&mut invalid).is_none());
    }
}
