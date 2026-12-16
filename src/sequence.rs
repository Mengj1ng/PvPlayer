//! Local image sequences. A bounded, seekable mpv image list references the originals.
use super::*;
use crate::inspect::{Channel, Interpretation};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::mpsc,
};
pub struct IndexJob {
    result: mpsc::Receiver<Result<Sequence, String>>,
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
#[derive(Debug, PartialEq, Eq, Hash)]
struct Pattern {
    dir: PathBuf,
    prefix: String,
    suffix: String,
    pad: usize,
}
fn split(path: &Path) -> Option<(Pattern, u64)> {
    if !image(path) {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    let end = stem.rfind(|c: char| c.is_ascii_digit())? + 1;
    let start = stem[..end]
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .len();
    let number = &stem[start..end];
    let suffix = path.file_name()?.to_str()?[end..].to_lowercase();
    Some((
        Pattern {
            dir: path.parent()?.to_owned(),
            prefix: stem[..start].to_lowercase(),
            suffix,
            pad: number.len(),
        },
        number.parse().ok()?,
    ))
}
pub fn group(paths: impl Iterator<Item = PathBuf>, enabled: bool) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    paths
        .filter(|p| !enabled || split(p).is_none_or(|(k, _)| seen.insert(k)))
        .collect()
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
// Columns from OCIO 2.6 cg-config-v4.0.0_aces-v2.0_ocio-v2.5.
// Scene-linear to linear Rec.709, including the D60 to D65 adaptation.
// No display rendering transform or clamp is involved at this stage.
pub(crate) const PRIMARIES: [[f32; 9]; 3] = [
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
];
const EV: [f32; 19] = [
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
    pub(crate) prim: usize,
    pub(crate) ev: f32,
    pub path: PathBuf,
    pub layers: Option<layers::Layers>,
    pub files: Vec<PathBuf>,
    pub fps: f64,
    pub first: u64,
    pub gaps: usize,
    pub transfer: &'static str,
    pub premul: bool,
    ext: String,
    cache: usize,
    linear: bool,
}
impl Drop for Sequence {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        if self.linear {
            for back in Backdrop::ALL {
                let _ = fs::remove_file(self.shader(back));
            }
        }
    }
}
fn build(file: PathBuf, c: prefs::Prefs) -> Result<Sequence, String> {
    let file = std::path::absolute(file).map_err(|e| e.to_string())?;
    let ext = file
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let exr = ext == "exr";
    let mut entries = BTreeMap::new();
    if c.flag(prefs::img_detect)
        && let Some((key, n)) = split(&file)
    {
        entries.insert(n, file.clone());
        for e in fs::read_dir(&key.dir).map_err(|e| e.to_string())?.flatten() {
            let p = e.path();
            if let Some((k, i)) = split(&p)
                && k == key
                && e.file_type().is_ok_and(|f| f.is_file())
            {
                entries.insert(i, p);
                if entries.len() > 500000 {
                    return Err("序列超过 50 万帧，请分段打开".into());
                }
            }
        }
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
    let transfer = match c[prefs::img_space] {
        1 => "linear",
        2 => "srgb",
        _ if exr => "linear",
        _ => "srgb",
    };
    let premul = match c[prefs::img_alpha] {
        1 => false,
        2 => true,
        _ => exr,
    };
    let cache = [96, 256, 512, 1024][c[prefs::img_cache]];
    let tmp = std::env::temp_dir().join(format!(
        "PvSeq-{}-{}-{}-{}.pvframes",
        std::process::id(),
        std::time::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default()
            .as_nanos(),
        c[prefs::img_rate],
        ext
    ));
    let layers = if exr {
        layers::Layers::detect(&tmp, &files, fps, cache)?
    } else {
        None
    };
    let handle = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let (prim, ev) = if transfer == "linear" {
        (c[prefs::img_prim], EV[c[prefs::img_ev]])
    } else {
        (0, 0.)
    };
    let linear = prim != 0
        || ev != 0.
        || match c[prefs::img_blend] {
            0 => transfer == "linear",
            1 => true,
            _ => false,
        };
    let seq = Sequence {
        prim,
        ev,
        path: tmp,
        layers,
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
        let name = p.to_str().ok_or("序列路径无法转换为 UTF-8")?;
        if name.len() > 510 || name.contains(['\r', '\n']) {
            return Err("序列单帧路径过长或含换行".into());
        }
        writeln!(&mut out, "{name}").map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())?;
    Ok(seq)
}
pub fn scan(file: PathBuf, c: prefs::Prefs) -> IndexJob {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send(build(file, c));
    });
    IndexJob {
        result: rx,
        resume: None,
    }
}
impl Sequence {
    fn shader(&self, back: Backdrop) -> PathBuf {
        self.path.with_extension(format!("{}.glsl", back as u8))
    }
    fn write_shaders(&self) -> std::io::Result<()> {
        for back in Backdrop::ALL {
            let bg = match back {
                Backdrop::Black => "vec3(0.0)",
                Backdrop::White => "vec3(1.0)",
                Backdrop::Green => "vec3(0.,1.,0.)",
                Backdrop::Tiles => {
                    "mix(vec3(85.,88.,96.),vec3(133.,136.,148.),mod(dot(floor(HOOKED_pos*HOOKED_size/16.0),vec2(1.0)),2.0))/255.0"
                }
            };
            let code = include_str!("linear.glsl")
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
                        PRIMARIES[self.prim]
                            .iter()
                            .map(|n| format!("{n:.9}"))
                            .collect::<Vec<_>>()
                            .join(",")
                    ),
                )
                .replace("PV_GAIN", &format!("{:.9}", self.ev.exp2()))
                .replace("PV_BACKGROUND", bg);
            fs::File::create_new(self.shader(back))?.write_all(code.as_bytes())?;
        }
        Ok(())
    }
    pub fn composite(&self, s: &Session) {
        if self.linear {
            let value = if s.monitor.channel == Channel::Composite {
                self.shader(s.back).to_string_lossy().into_owned()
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
        let a = match mode {
            Interpretation::Straight => "straight",
            Interpretation::Premul => "premul",
            _ if self.premul => "premul",
            _ => "straight",
        };
        match ch{
            Channel::AlphaOnly=>"lavfi=[alphaextract,format=gray16le],format=gamma=srgb:primaries=bt.709:colorlevels=full".into(),
            Channel::Rgb=>format!("lavfi=[format={}],format=gamma={}:primaries=bt.709:colorlevels=full",if self.ext=="exr"{"gbrpf32le"}else{"gbrp16le"},self.transfer),
            Channel::Composite=>format!("format=gamma={}:primaries=bt.709:alpha={a}",self.transfer)
        }
    }
    pub fn label(&self, t: f64) -> String {
        let i = self.index(t);
        let no = split(&self.files[i]).map_or(self.first, |(_, n)| n);
        format!(
            "{}  #{no}  ·  {}/{}   {}{}{}",
            self.ext.to_uppercase(),
            i + 1,
            self.files.len(),
            if self.transfer == "linear" {
                ["线性", "ACEScg", "ACES2065-1"][self.prim]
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
    pub fn load_at(&self, s: &Session, pos: f64) {
        self.composite(s);
        let gamma = if s.audio_cfg[prefs::img_display] == 0 {
            ",target-prim=bt.709,target-trc=srgb,treat-srgb-as-power22=no,sdr-adjust-gamma=no,target-colorspace-hint=no,icc-profile-auto=no"
        } else {
            ""
        };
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
            "{source},start={pos:.9},hwdec=no,sub-auto=no,demuxer-readahead-secs=3,demuxer-max-bytes={}MiB,demuxer-max-back-bytes={}MiB,vd-lavc-threads=4,vd-queue-enable=yes,vd-queue-max-bytes=192MiB,vd-queue-max-samples=4,vf={}{}",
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
        self.start(self.queue.cursor());
        if let Some(job) = self.scan.as_mut() {
            job.resume = resume;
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
        self.scan = None;
        match result {
            Ok(mut seq) => {
                if seq.gaps > 0 {
                    self.notice = Some(format!("检测到 {} 个缺帧位置", seq.gaps));
                }
                let frame = if let Some(r) = resume {
                    if let (Some(layers), Some(n)) = (&mut seq.layers, r.pass) {
                        layers.switch(n);
                    }
                    self.m
                        .set("pause", &Value::Flag(r.paused || seq.files.len() == 1));
                    r.frame.min(seq.files.len() - 1)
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
                self.error = msg;
                self.loading = false;
            }
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(seq.source(1. / 24.), first);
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
