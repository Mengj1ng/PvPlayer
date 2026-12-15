//! Local review helpers. Results are suggestions, separate from authored annotations.
use super::*;
use std::{
    io::Read,
    sync::mpsc::{self, Receiver},
};
type Issue = (f64, &'static str);
#[derive(Default)]
pub struct Quality {
    generation: u64,
    rx: Option<Receiver<Issue>>,
    pub results: Vec<Issue>,
    stop: Arc<AtomicBool>,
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
}
#[derive(Default)]
pub struct Pan {
    xy: [f64; 2],
    last: Option<(i32, i32)>,
}
fn scan(
    path: PathBuf,
    fps: f64,
    tx: mpsc::Sender<Issue>,
    stop: Arc<AtomicBool>,
) -> std::io::Result<()> {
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
    while !stop.load(Ordering::Relaxed) && stream.read_exact(&mut frame).is_ok() {
        let t = i as f64 / fps;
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
            && tx.send(v).is_err()
        {
            break;
        }
        y2 = y1;
        y1 = y;
        black = new_black;
        i += 1;
        std::mem::swap(&mut prev, &mut frame);
    }
    if stop.load(Ordering::Relaxed) {
        let _ = child.kill();
    }
    if !child.wait()?.success() || i == 0 {
        return Err(std::io::Error::other("未能分析视频"));
    }
    Ok(())
}
impl App {
    pub fn analyze_clip(&mut self) {
        if self.qc.running() {
            self.qc = Quality::default();
            self.session.notice = Some("已停止质检".into());
            return;
        }
        let s = &mut self.session;
        if !s.ready || s.seq.is_some() || s.st.w == 0 || s.st.fps <= 0. {
            s.notice = Some("请先打开有帧率的视频文件".into());
            return;
        }
        let Some(file) = s.queue.current().map(PathBuf::from) else {
            return;
        };
        let fps = s.st.fps;
        let (tx, rx) = mpsc::channel();
        self.qc = Quality {
            generation: s.generation,
            rx: Some(rx),
            results: vec![],
            stop: Default::default(),
        };
        let stop = self.qc.stop.clone();
        s.notice = Some("正在扫描 · 可在审片中的素材质检查看或停止".into());
        std::thread::spawn(move || {
            if scan(file, fps, tx.clone(), stop).is_err() {
                let _ = tx.send((-1., "扫描失败"));
            }
        });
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
        if self.qc.generation != s.generation {
            self.qc = Quality::default();
            self.qc.generation = s.generation;
            return false;
        }
        let Some(rx) = &self.qc.rx else { return false };
        loop {
            match rx.try_recv() {
                Ok((t, _)) if t < 0. => {
                    self.qc.rx = None;
                    s.notice = Some("扫描失败，请检查 FFmpeg 与视频流".into());
                    return true;
                }
                Ok(v) => {
                    if self.qc.results.len() < 200 {
                        self.qc.results.push(v);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(_) => {
                    self.qc.rx = None;
                    s.notice = Some(format!(
                        "质检完成 · {} 处候选，点击时间码复核（上限 200）",
                        self.qc.results.len()
                    ));
                    return true;
                }
            }
        }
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
