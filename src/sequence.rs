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
pub type IndexJob = mpsc::Receiver<Result<Sequence, String>>;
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
pub const RATES: [f64; 10] = [
    24000. / 1001.,
    24.,
    25.,
    30000. / 1001.,
    30.,
    48.,
    50.,
    60000. / 1001.,
    60.,
    120.,
];
pub struct Sequence {
    pub path: PathBuf,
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
    let handle = fs::File::create_new(&tmp).map_err(|e| e.to_string())?;
    let linear = match c[prefs::img_blend] {
        0 => transfer == "linear",
        1 => true,
        _ => false,
    };
    let seq = Sequence {
        path: tmp,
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
    rx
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
            "{}  #{no}  ·  {}/{}   {:.3} fps   {}{}",
            self.ext.to_uppercase(),
            i + 1,
            self.files.len(),
            self.fps,
            if self.transfer == "linear" {
                "线性"
            } else {
                "sRGB"
            },
            if self.gaps > 0 {
                format!("   缺 {} 帧", self.gaps)
            } else {
                String::new()
            }
        )
    }
    pub fn load(&self, s: &Session) {
        self.composite(s);
        let gamma = if s.audio_cfg[prefs::img_display] == 0 {
            ",target-prim=bt.709,target-trc=srgb,treat-srgb-as-power22=no,sdr-adjust-gamma=no,target-colorspace-hint=no,icc-profile-auto=no"
        } else {
            ""
        };
        let opts = format!(
            "mf-type={},mf-fps={},hwdec=no,sub-auto=no,demuxer-readahead-secs=3,demuxer-max-bytes={}MiB,demuxer-max-back-bytes={}MiB,vd-lavc-threads=4,vd-queue-enable=yes,vd-queue-max-bytes=192MiB,vd-queue-max-samples=4,vf={}{}",
            self.ext,
            self.fps,
            self.cache,
            self.cache / 2,
            self.filter(Channel::Composite, Interpretation::Auto),
            gamma
        );
        s.m.command(
            101,
            &[
                "loadfile",
                &format!("mf://@{}", self.path.display()),
                "replace",
                "-1",
                &opts,
            ],
        );
    }
}
pub fn preview(m: &pvplayer::mpv::Mpv, path: &Path) -> bool {
    if path.extension().is_none_or(|e| e != "pvframes") {
        return false;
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
    pub fn playback_path(&self) -> Option<&Path> {
        self.seq
            .as_ref()
            .map(|q| q.path.as_path())
            .or_else(|| self.queue.current())
    }
    pub fn sequence_poll(&mut self) -> bool {
        let Some(scan) = &self.scan else { return false };
        let result = match scan.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => Err("序列索引已中止".into()),
            Ok(v) => v,
        };
        self.scan = None;
        match result {
            Ok(seq) => {
                if seq.gaps > 0 {
                    self.notice = Some(format!("检测到 {} 个缺帧位置", seq.gaps));
                }
                if seq.files.len() == 1 {
                    self.m.set("pause", &Value::Flag(true));
                }
                seq.load(self);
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
