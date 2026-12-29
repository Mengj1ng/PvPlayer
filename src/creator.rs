//! Local creator shortcuts. Only explicit actions create exports or save references.
use super::*;
use crate::prefs as p;
use compare::Mode;
use std::{fs, os::windows::ffi::OsStrExt, path::Path, sync::mpsc};
use windows_sys::Win32::System::{DataExchange::*, Memory::*};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Ocio,
    Depth,
    Explorer(bool),
    Images(u8),
    Watch(usize),
    Actual,
    Speed(usize),
    Exposure(i32),
    Plane(u8),
    Stamp(bool),
    Copy(bool),
    Reveal,
    Version(bool),
    Peek,
    Diff(u8),
    Save(bool),
    Recall(usize),
    Forget(usize),
    Tag(usize),
    Cut(usize),
    Export(crate::deliver::Kind),
    Inspect,
    EditDelivery,
    Scope(u8),
    Back(u32),
}
#[derive(Clone)]
pub struct Entry {
    pub file: PathBuf,
    pub t: f64,
    pub end: Option<f64>,
    pub label: String,
}
#[derive(Default)]
pub struct Workspace {
    depth: Option<DepthJob>,
    range: Option<(f32, f32)>,
    pub checking: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub preview: bool,
    pub pick: Option<(usize, (i32, i32))>,
    pub outgoing: Option<PathBuf>,
    generation: u64,
    pub actual: Option<f64>,
    pub peek: Option<Mode>,
    pub diff: u8,
    last: Option<Instant>,
    pub(crate) scan: Option<sequence::DirectoryScan<Option<u64>>>,
    seen: Option<u64>,
    candidate: Option<u64>,
    pub refs: Vec<Entry>,
    pending: Option<(u64, Entry)>,
    versions: Option<(u64, bool, mpsc::Receiver<Option<PathBuf>>)>,
    pub plane: u8,
    pub scope: u8,
    pub shader: Option<PreviewShader>,
    retired: std::collections::VecDeque<(Instant, PreviewShader)>,
}
struct DepthJob {
    generation: u64,
    file: PathBuf,
    rx: mpsc::Receiver<Option<(f32, f32)>>,
}
fn depth_range(values: impl Iterator<Item = f32>) -> Option<(f32, f32)> {
    let mut sorted = values
        .filter(|n| n.is_finite() && *n >= 0. && *n < 1e18)
        .collect::<Vec<_>>();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_unstable_by(f32::total_cmp);
    let edge = sorted.len() / 100;
    let (low, high) = (sorted[edge], sorted[sorted.len() - edge - 1]);
    (high > low).then_some((low, high))
}
fn user_file() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("PvPlayer")
            .join("references.tsv"),
    )
}
fn encode(entries: &[Entry]) -> String {
    let mut text = String::new();
    for r in entries {
        let name = r.file.to_string_lossy();
        if name.contains(['\r', '\n', '\t']) {
            continue;
        }
        text += &format!(
            "{}\t{}\t{}\t{}\n",
            r.t,
            r.end.unwrap_or(-1.),
            r.label.replace(['\r', '\n', '\t'], " "),
            name
        );
    }
    text
}
fn decode(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|line| {
            let mut s = line.splitn(4, '\t');
            let t = s.next()?.parse::<f64>().ok()?;
            let end = s.next()?.parse::<f64>().ok()?;
            let label = s.next()?.chars().take(80).collect();
            let file = PathBuf::from(s.next()?);
            (t.is_finite()
                && t >= 0.
                && end.is_finite()
                && file.is_absolute()
                && !file.to_string_lossy().starts_with('\\'))
            .then_some(Entry {
                file,
                t,
                end: (end > t).then_some(end),
                label,
            })
        })
        .take(48)
        .collect()
}
impl Workspace {
    // mpv queues property changes. Keep the previous shader alive until the
    // renderer has processed the new source, including rapid menu toggles.
    fn retire(&mut self) -> bool {
        if let Some(old) = self.shader.take() {
            self.retired.push_back((Instant::now(), old));
            true
        } else {
            false
        }
    }
    #[cfg(test)]
    pub fn watching(&self) -> bool {
        self.seen.is_some()
    }
    pub fn new() -> Self {
        let refs = if cfg!(test) {
            vec![]
        } else {
            user_file()
                .and_then(|p| fs::read_to_string(p).ok())
                .map_or_else(Vec::new, |t| decode(&t))
        };
        Self {
            refs,
            ..Default::default()
        }
    }
    pub fn persist(&self) -> std::io::Result<()> {
        if cfg!(test) {
            return Ok(());
        }
        let file = user_file().ok_or(std::io::ErrorKind::NotFound)?;
        fs::create_dir_all(file.parent().unwrap())?;
        let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, encode(&self.refs))?;
        fs::rename(tmp, file)
    }
    fn changed(&mut self, id: u64) -> bool {
        if Some(id) == self.seen {
            self.candidate = None;
            return false;
        }
        if self.seen.is_none() {
            self.seen = Some(id);
            return false;
        }
        if self.candidate != Some(id) {
            self.candidate = Some(id);
            return false;
        }
        self.seen = Some(id);
        self.candidate = None;
        true
    }
}
fn put(win: HWND, path: &Path, file: bool) -> bool {
    let mut data = Vec::new();
    if file {
        // DROPFILES, Unicode list with two NUL terminators.
        for word in [20u32, 0, 0, 0, 1] {
            data.extend(word.to_le_bytes());
        }
    }
    for u in path.as_os_str().encode_wide().chain(std::iter::once(0)) {
        data.extend(u.to_le_bytes());
    }
    if file {
        data.extend([0, 0])
    }
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, data.len());
        if h.is_null() {
            return false;
        }
        let ptr = GlobalLock(h).cast::<u8>();
        if !ptr.is_null() {
            ptr.copy_from_nonoverlapping(data.as_ptr(), data.len());
            GlobalUnlock(h);
            if OpenClipboard(win) != 0 {
                let ok = EmptyClipboard() != 0
                    && !SetClipboardData(if file { 15 } else { 13 }, h).is_null();
                CloseClipboard();
                if ok {
                    return true;
                }
            }
        }
        GlobalFree(h);
        false
    }
}
pub fn current(s: &Session) -> Option<PathBuf> {
    s.seq
        .as_ref()
        .map(|q| q.source(s.st.time()).to_owned())
        .or_else(|| s.queue.current().map(Path::to_owned))
}
fn seek_entry(s: &mut Session, r: &Entry) {
    let time = r.t.min((s.st.dur - 1. / s.st.fps.max(1.)).max(0.));
    for (k, v) in [
        ("ab-loop-a", r.end.map(|_| time)),
        ("ab-loop-b", r.end.map(|t| t.min(s.st.dur))),
    ] {
        s.m.set(k, &v.map_or_else(|| Value::Str("no".into()), Value::Double));
    }
    s.m.set("pause", &Value::Flag(true));
    if !s.single_image() {
        s.seek(time)
    }
}
pub fn reveal(path: &std::path::Path) -> bool {
    let Some(dir) = std::env::var_os("SystemRoot") else {
        return false;
    };
    let mut arg = OsString::from("/select,");
    arg.push(path);
    std::process::Command::new(PathBuf::from(dir).join("explorer.exe"))
        .arg(arg)
        .spawn()
        .is_ok()
}
impl App {
    pub fn creator_tick(&mut self) -> bool {
        if self.creator.generation != self.session.generation
            && !self.session.single_image()
            && self.pan.xy != [0.; 2]
        {
            self.reset_pan();
        }
        if self.session.ready
            && self.session.single_image()
            && let Some(old) = self.creator.actual
        {
            let s = &self.session;
            let src = if matches!(s.st.rotation, 90 | 270) {
                s.st.h
            } else {
                s.st.w
            };
            let next = (src as f64 * old / (self.image_transform().0[0] * self.v.scale as f64))
                .clamp(0.01, 128.);
            if src > 0 && (next - old).abs() > 1e-5 {
                self.creator.actual = Some(next);
                s.m.set("video-zoom", &Value::Double(next.log2()));
            }
        }
        let s = &mut self.session;
        let w = &mut self.creator;
        if s.settled() {
            while w
                .retired
                .front()
                .is_some_and(|(t, _)| t.elapsed().as_secs() >= 5)
            {
                w.retired.pop_front();
            }
        }
        if w.generation != s.generation {
            w.generation = s.generation;
            w.scan = None;
            w.last = None;
            w.seen = None;
            w.candidate = None;
            w.plane = 0;
            w.range = None;
            w.depth = None;
            w.peek = None;
            if w.retire() {
                s.m.set("glsl-shaders", &Value::Str(String::new()));
                if let Some(q) = &s.seq {
                    q.composite(s)
                }
            }
            if !s.single_image() && w.actual.take().is_some() {
                s.m.set(
                    "video-zoom",
                    &Value::Double(review_tools::ZOOMS[self.prefs[p::video_zoom]].log2()),
                );
            }
        }
        if !s.ready || s.scrubbing || !s.settled() || self.input.is_some() {
            return false;
        }
        if let Some(job) = w.depth.take() {
            match job.rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => w.depth = Some(job),
                Ok(Some((low, high)))
                    if s.generation == job.generation && current(s).as_ref() == Some(&job.file) =>
                {
                    w.range = Some((low, high));
                    s.notice = Some(format!("Z · P1 – P99    {low:.4} – {high:.4}"));
                    self.install_shader(9, 0);
                    return true;
                }
                _ => {
                    s.notice = Some("深度范围不可用或已切帧".into());
                    return true;
                }
            }
        }
        if let Some((g, r)) = w.pending.take()
            && g == s.generation
            && s.queue.current() == Some(r.file.as_path())
        {
            seek_entry(s, &r);
            return true;
        }
        if let Some((g, compare, rx)) = w.versions.take() {
            match rx.try_recv() {
                Ok(Some(path)) if g == s.generation => {
                    if compare {
                        self.compare_file(path)
                    } else {
                        let t = s.st.time();
                        self.open_ref(Entry {
                            file: path,
                            t,
                            end: None,
                            label: String::new(),
                        });
                    }
                    return true;
                }
                Err(mpsc::TryRecvError::Empty) => w.versions = Some((g, compare, rx)),
                _ if g == s.generation => {
                    s.notice = Some("同目录未找到更早版本".into());
                    return true;
                }
                _ => {}
            }
        }
        let watch = self.prefs[p::render_watch];
        if watch == 0
            || s.image_mode == 1
            || s.seq.is_none()
            || s.notes.dirty()
            || unsafe { IsIconic(self.win) != 0 }
        {
            w.scan = None;
            return false;
        }
        if let Some(rx) = w.scan.take() {
            match rx.try_recv() {
                Ok(Some(id)) if w.changed(id) => {
                    let mode = s.image_mode;
                    s.reindex(mode, watch == 2);
                    s.notice = Some("渲染文件已更新".into());
                    return true;
                }
                Err(mpsc::TryRecvError::Empty) => w.scan = Some(rx),
                Ok(None) | Err(_) => w.candidate = None,
                _ => {}
            }
        }
        if w.scan.is_none()
            && w.last.is_none_or(|v| v.elapsed().as_millis() > 1200)
            && let Some(path) = s.queue.current()
        {
            let file = path.to_owned();
            w.last = Some(Instant::now());
            let mode = s.image_mode;
            w.scan = Some(sequence::DirectoryScan::start(move |stop| {
                sequence::snapshot(&file, mode, stop)
            }));
        }
        false
    }
    fn open_ref(&mut self, r: Entry) {
        let s = &mut self.session;
        if s.queue.current() == Some(r.file.as_path()) && s.ready {
            seek_entry(s, &r);
            return;
        }
        if s.notes.dirty() {
            s.notice = Some("请先保存当前批注".into());
            return;
        }
        if !r.file.is_file() {
            s.notice = Some("找不到该版本文件".into());
            return;
        }
        let index = if let Some(i) = s.queue.items().iter().position(|v| *v == r.file) {
            i
        } else {
            s.queue
                .append(pvplayer::app::play_queue::PlayQueue::single(r.file.clone()));
            s.queue_revision = s.queue_revision.wrapping_add(1);
            s.queue.len() - 1
        };
        s.start(index);
        self.creator.pending = Some((s.generation, r))
    }
    pub fn end_peek(&mut self) {
        if let Some(m) = self.creator.peek.take()
            && let Some(c) = &mut self.compare
        {
            c.mode = m;
            self.compare_tick();
            self.refresh()
        }
    }
    pub fn creator_action(&mut self, op: Op) {
        use Op::*;
        let s = &mut self.session;
        match op {
            Ocio => {
                let path = std::env::current_exe()
                    .unwrap_or_default()
                    .with_file_name("charts")
                    .join("ACES2-sRGB.cube");
                let path = if !path.is_file() && cfg!(any(test, debug_assertions)) {
                    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/ACES2-sRGB.cube")
                } else {
                    path
                };
                s.notice = Some(match s.load_lut(path) {
                    Ok(()) => "ACES 2.0 · SDR 100 nit · sRGB 预览".into(),
                    Err(e) => e,
                });
            }
            Depth => {
                if self.creator.depth.is_some() {
                    return;
                }
                let Some(q) = s.seq.as_ref() else { return };
                let file = q.source(s.st.time()).to_owned();
                if !file
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exr"))
                {
                    s.notice = Some("请打开 EXR 深度层".into());
                    return;
                }
                let pass = q.layers.as_ref().map(|l| l.list[l.selected].clone());
                s.m.set("pause", &Value::Flag(true));
                s.set_channel(inspect::Channel::Composite, s.monitor.interpretation);
                let (tx, rx) = mpsc::channel();
                self.creator.depth = Some(DepthJob {
                    rx,
                    generation: s.generation,
                    file: file.clone(),
                });
                std::thread::spawn(move || {
                    let range = layers::FloatFrame::read(&file, pass.as_ref()).and_then(|f| {
                        let count = f.width * f.height;
                        depth_range(
                            (0..count)
                                .step_by((count / 262144).max(1))
                                .map(|i| f.rgba(i % f.width, i / f.width)[0]),
                        )
                    });
                    let _ = tx.send(range);
                });
            }
            Explorer(on) => {
                s.notice = Some(match explorer::register(on) {
                    Ok(()) => if on {
                        "已添加资源管理器快速预览"
                    } else {
                        "已移除资源管理器快速预览"
                    }
                    .into(),
                    Err(e) => format!("资源管理器设置失败 · {e}"),
                })
            }
            Images(n) if s.ready && s.seq.is_some() => {
                if s.notes.dirty() {
                    s.notice = Some("请先保存当前批注".into());
                    return;
                }
                s.reindex(n, false)
            }
            Watch(n) | Speed(n) => {
                let mut cfg = self.prefs;
                let key = if matches!(op, Watch(_)) {
                    p::render_watch
                } else {
                    p::workload
                };
                cfg[key] = n;
                self.apply_prefs(cfg, false);
                let mut saved = p::Prefs::read();
                saved[key] = n;
                if !cfg!(test)
                    && let Err(e) = saved.save()
                {
                    self.session.notice = Some(e.to_string())
                }
            }
            Exposure(d) => {
                let mut cfg = self.prefs;
                cfg[p::img_ev] = if d == 0 {
                    9
                } else {
                    (cfg[p::img_ev] as i32 + d).clamp(0, 18) as usize
                };
                self.apply_prefs(cfg, false)
            }
            Actual if s.ready && s.st.w > 0 => {
                if self.creator.actual.is_some() {
                    self.action(Zoom(0));
                    return;
                }
                let w = s.st.w;
                let h = s.st.h;
                let rotated = matches!(s.st.rotation, 90 | 270);
                let src = if rotated { h } else { w };
                self.action(Zoom(0));
                let ratio = (src as f64 / (self.image_transform().0[0] * self.v.scale as f64))
                    .clamp(0.01, 128.);
                self.creator.actual = Some(ratio);
                self.session
                    .m
                    .set("video-zoom", &Value::Double(ratio.log2()));
                self.session.notice = Some("原始像素 1:1".into());
            }
            Stamp(frame) => self.copy_stamp(frame),
            Copy(file) => {
                if let Some(path) = current(s) {
                    s.notice = Some(
                        if put(self.win, &path, file) {
                            if file {
                                "已复制原文件"
                            } else {
                                "已复制文件路径"
                            }
                        } else {
                            "剪贴板正忙"
                        }
                        .into(),
                    )
                }
            }
            Reveal => {
                if let Some(path) = current(s)
                    && !reveal(&path)
                {
                    s.notice = Some("无法打开文件夹".into())
                }
            }
            Peek => {
                if let Some(c) = &mut self.compare {
                    self.creator.peek.get_or_insert(c.mode);
                    c.mode = Mode::B;
                    self.compare_tick()
                }
            }
            Version(cmp) => {
                if let Some(file) = current(s)
                    && self.creator.versions.is_none()
                {
                    let (tx, rx) = mpsc::channel();
                    self.creator.versions = Some((s.generation, cmp, rx));
                    std::thread::spawn(move || {
                        let _ = tx.send(library::previous(&file));
                    });
                }
            }
            Diff(n) => {
                self.creator.diff = n;
                self.displays.last = None;
                self.action(CompareMode(Mode::Diff))
            }
            Save(looping) => {
                if let Some(file) = s.queue.current()
                    && s.ready
                {
                    let (t, end) = if looping {
                        let (Some(a), Some(b)) = (s.st.a, s.st.b) else {
                            s.notice = Some("请先设置入点和出点".into());
                            return;
                        };
                        if b <= a {
                            s.notice = Some("出点必须晚于入点".into());
                            return;
                        }
                        (a, Some(b))
                    } else {
                        (s.st.snap(s.st.time()), None)
                    };
                    if !file.is_absolute() || file.to_string_lossy().starts_with('\\') {
                        s.notice = Some("收藏仅支持本地素材".into());
                        return;
                    }
                    let label = format!(
                        "{}  {}",
                        s.st.tc_label(t),
                        file.file_name().unwrap_or_default().to_string_lossy()
                    );
                    let w = &mut self.creator;
                    w.refs
                        .retain(|r| r.file != file || r.t != t || r.end != end);
                    w.refs.insert(
                        0,
                        Entry {
                            file: file.to_owned(),
                            t,
                            end,
                            label,
                        },
                    );
                    w.refs.truncate(48);
                    s.notice = Some(match w.persist() {
                        Ok(()) => "已加入参考收藏".into(),
                        Err(e) => format!("仅保存在本次会话 · {e}"),
                    });
                }
            }
            Recall(i) => {
                if let Some(r) = self.creator.refs.get(i).cloned() {
                    self.open_ref(r)
                }
            }
            Forget(i) => {
                if i < self.creator.refs.len() {
                    self.creator.refs.remove(i);
                    if let Err(e) = self.creator.persist() {
                        s.notice = Some(e.to_string())
                    }
                }
            }
            Cut(i) => {
                if let Some(&t) = s.studio.cuts.get(i) {
                    s.seek(t)
                }
            }
            Tag(i) => self.begin_input(input::Field::Tag(i)),
            Export(kind) => self.deliver(kind),
            Plane(n) => self.plane(n),
            Inspect => self.inspect_assets(),
            EditDelivery => self.edit_delivery_profile(),
            Scope(n) => {
                self.creator.scope = n;
                s.scopes.frozen = false;
                s.scopes.invalidate();
                self.show_tool(Tool::Scopes, true)
            }
            Back(rgb) => self.creator_background(rgb),
            _ => {}
        }
    }
}

pub struct PreviewShader(PathBuf);
impl Drop for PreviewShader {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
fn shader(n: u8, rgb: u32, linear: bool) -> String {
    let color = format!(
        "vec3({}.0,{}.0,{}.0)/255.0",
        rgb >> 16 & 255,
        rgb >> 8 & 255,
        rgb & 255
    );
    let bg = if rgb >> 24 == 1 {
        format!(
            "mix(vec3(85.,88.,96.),vec3(133.,136.,148.),mod(dot(floor(HOOKED_pos*HOOKED_size/{}.0),vec2(1.0)),2.0))/255.0",
            rgb & 255
        )
    } else {
        color
    };
    let code=match n{
        1=>"vec3(c.r)".to_owned(),2=>"vec3(c.g)".to_owned(),3=>"vec3(c.b)".to_owned(),
        4=>"vec3(clamp(log2(1.0+max(c.r,0.0))/16.0,0.0,1.0))".into(),
        5=>"any(greaterThanEqual(floatBitsToUint(abs(s)),uvec4(0x7f800000u))) ? vec3(1,0,1) : vec3(0.0)".into(),
        6=>"a>0.0 && a<1.0 ? vec3(1.0,a,0.0) : vec3(0.0)".into(),
        7=>"s.r>0.5 ? vec3(1,0,1) : vec3(0.0)".into(),
        8=>"any(greaterThan(c,vec3(1.0))) ? vec3(1,0,0) : any(lessThan(c,vec3(0.0))) ? vec3(0,0.3,1) : c*0.25".into(),
        _ if linear=>format!("s.rgb+pv_decode({bg})*(1.0-a)"),
        _=>format!("s.rgb+({bg})*(1.0-a)"),
    };
    format!(
        "//!HOOK MAIN\n//!BIND HOOKED\n//!DESC PvPlayer inspection\n//!COMPONENTS 4\nvec3 pv_decode(vec3 x){{return mix(x/12.92,pow((x+0.055)/1.055,vec3(2.4)),greaterThan(x,vec3(0.04045)));}}\nvec4 hook(){{vec4 s=HOOKED_tex(HOOKED_pos);float a=clamp(s.a,0.0,1.0);vec3 c=s.rgb/max(a,1e-7);return vec4({code},1.0);}}\n"
    )
}
impl App {
    pub fn clear_plane(&mut self) {
        if self.creator.plane == 7 && self.session.ready {
            let s = &mut self.session;
            s.set_channel(inspect::Channel::Composite, s.monitor.interpretation);
        }
        self.creator.depth = None;
        self.creator.plane = 0;
        if self.creator.retire() {
            let s = &self.session;
            s.m.set("glsl-shaders", &Value::Str(String::new()));
            if let Some(q) = &s.seq {
                q.composite(s)
            }
        }
    }
    fn plane(&mut self, n: u8) {
        self.clear_plane();
        let s = &mut self.session;
        s.set_channel(inspect::Channel::Composite, s.monitor.interpretation);
        if n == 0 {
            return;
        }
        if n == 7 {
            // MAIN is premultiplied, so classify hidden RGB before compositing.
            if !s.st.has_alpha() {
                s.notice = Some("当前素材没有 Alpha 通道".into());
                return;
            }
            s.m.set("pause", &Value::Flag(true));
            s.monitor.mask = true;
            let vf = "lavfi=[format=gbrapf32le,geq=r='if(eq(alpha(X,Y),0)*gt(max(abs(r(X,Y)),max(abs(g(X,Y)),abs(b(X,Y)))),0.00001),1,0)':g=0:b=0:a=1]";
            s.m.command(592, &["vf", "set", vf]);
        }
        self.install_shader(n, 0)
    }
    fn install_shader(&mut self, n: u8, rgb: u32) {
        use std::io::Write;
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let s = &mut self.session;
        let path = std::env::temp_dir().join(format!(
            "pv-view-{}-{}-{}.glsl",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let linear = s.seq.as_ref().is_some_and(|q| q.transfer == "linear");
        let src = if n == 9
            && let Some((low, high)) = self.creator.range
        {
            shader(1, 0, linear).replace(
                "vec3(c.r)",
                &format!("vec3(clamp((c.r-{low:.9e})/({:.9e}),0.0,1.0))", high - low),
            )
        } else if n == 0
            && let Some(q) = &s.seq
            && let Some(code) = q.background_shader(rgb)
        {
            code
        } else {
            shader(n, rgb, linear)
        };
        if let Err(e) = fs::File::create_new(&path).and_then(|mut f| f.write_all(src.as_bytes())) {
            s.notice = Some(format!("无法创建监看变换 · {e}"));
            return;
        }
        s.m.set(
            "glsl-shaders",
            &Value::Str(path.to_string_lossy().into_owned()),
        );
        self.creator.retire();
        self.creator.shader = Some(PreviewShader(path));
        self.creator.plane = n;
        s.scopes.invalidate();
    }
    pub fn creator_background(&mut self, rgb: u32) {
        if rgb == u32::MAX {
            self.begin_input(input::Field::Backdrop);
            return;
        }
        self.clear_plane();
        let s = &mut self.session;
        s.set_channel(inspect::Channel::Composite, s.monitor.interpretation);
        self.install_shader(0, rgb)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalized_depth_ignores_infinity_and_outliers() {
        assert_eq!(depth_range([0., 0., f32::INFINITY].into_iter()), None);
        assert_eq!(
            depth_range((0..100).map(|n| n as f32).chain([1e30, f32::NAN, -1.])),
            Some((1., 98.))
        );
        assert!(super::super::inspect::validate_cube(include_str!(
            "../assets/ACES2-sRGB.cube"
        )));
    }
    #[test]
    fn stable_files_only() {
        let mut w = Workspace::default();
        for n in [1, 2, 1, 3, 4] {
            assert!(!w.changed(n))
        }
        assert!(w.changed(4));
        assert!(!w.changed(4))
    }
    #[test]
    fn references_round_trip() {
        let file = std::env::temp_dir().join("渲染 A_v02.mov");
        let a = Entry {
            file: file.clone(),
            label: "样片".into(),
            t: 3.45,
            end: Some(6.),
        };
        let b = decode(&encode(&[a]));
        assert_eq!(b[0].file, file);
        assert_eq!(b[0].end, Some(6.));
        assert!(decode("NaN\t0\tx\tabc").is_empty());
    }
}
