use std::path::Path;
pub fn video(p: &Path) -> bool {
    use pvplayer::app::media_ext::*;
    is_supported_media(p)
        && !is_sequence_image(p)
        && !matches!(
            p.extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase()
                .as_str(),
            "mp3"
                | "flac"
                | "wav"
                | "ogg"
                | "aac"
                | "m4a"
                | "opus"
                | "mka"
                | "wma"
                | "aiff"
                | "alac"
                | "ac3"
                | "eac3"
                | "dts"
                | "ape"
                | "aif"
                | "m4b"
                | "oga"
                | "caf"
                | "wv"
                | "amr"
                | "mp2"
        )
}

use super::*;
use pvplayer::app::play_queue::PlayQueue;
use std::{
    os::windows::process::CommandExt,
    process::Command,
    sync::mpsc::{self, Receiver},
};
fn group(p: &Path) -> String {
    let name = p
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let mut base = name.as_str();
    while let Some((head, tail)) = base.rsplit_once(['_', '-', ' ', '.']) {
        let suffix = tail
            .strip_prefix('v')
            .or_else(|| tail.strip_prefix("rev"))
            .unwrap_or(tail);
        if head.is_empty()
            || !(matches!(suffix, "" | "final" | "master" | "终版" | "最终版")
                || suffix.chars().all(|c| c.is_ascii_digit()))
        {
            break;
        }
        base = head;
    }
    base.into()
}
pub fn siblings(file: PathBuf, mode: usize) -> Receiver<PlayQueue> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let key = group(&file);
        let q = file
            .parent()
            .into_iter()
            .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten())
            .flatten()
            .map(|e| e.path())
            .filter(|p| video(p) && (mode == 2 || group(p) == key) && p.is_file());
        let mut q = PlayQueue::from_paths(q);
        if let Some(i) = q.items().iter().position(|p| p == &file) {
            q.select(i);
        }
        let _ = tx.send(q);
    });
    rx
}
fn metadata(p: &Path) -> String {
    let Some(exe) = studio::ffmpeg().map(|p| p.with_file_name("ffprobe.exe")) else {
        return String::new();
    };
    if !exe.is_file() {
        return String::new();
    }
    let Ok(out) = Command::new(exe)
        .creation_flags(0x08000000)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name,width,height,avg_frame_rate",
            "-of",
            "default=nw=1:nk=1",
        ])
        .arg(p)
        .output()
    else {
        return String::new();
    };
    let raw = String::from_utf8_lossy(&out.stdout);
    let mut it = raw.lines();
    let (codec, w, h, rate) = (
        it.next().unwrap_or(""),
        it.next().unwrap_or(""),
        it.next().unwrap_or(""),
        it.next().unwrap_or(""),
    );
    let fps = rate
        .split_once('/')
        .and_then(|(a, b)| Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?))
        .unwrap_or_default();
    format!(
        "{codec} {w}x{h} {h}p {fps:.2} {:.0}fps {}",
        fps,
        match w {
            "3840" | "4096" => "4k",
            "7680" | "8192" => "8k",
            _ => "",
        }
    )
}
#[derive(Default)]
pub struct Search {
    pending: Option<Receiver<Option<usize>>>,
    size: usize,
}
impl App {
    pub fn filter_queue(&mut self, query: String) {
        self.v.query = query.trim().to_lowercase();
        self.v.offset = 0;
        self.v.matches.clear();
        self.search.pending = None;
        if self.v.query.is_empty() {
            return;
        }
        let items = self.session.queue.items().to_vec();
        self.search.size = items.len();
        let query = self.v.query.clone();
        let (tx, rx) = mpsc::channel();
        self.search.pending = Some(rx);
        std::thread::spawn(move || {
            let tokens = query.split_whitespace().collect::<Vec<_>>();
            for (i, file) in items.into_iter().enumerate() {
                let name = file
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                let found = tokens.iter().all(|t| name.contains(t)) || {
                    let info = format!("{name} {}", metadata(&file));
                    tokens.iter().all(|t| info.contains(t))
                };
                if tx.send(found.then_some(i)).is_err() {
                    break;
                }
            }
        });
    }
    pub fn search_tick(&mut self) -> bool {
        if self.search.size != self.session.queue.len() && !self.v.query.is_empty() {
            self.filter_queue(String::new());
            return true;
        }
        let Some(rx) = &self.search.pending else {
            return false;
        };
        let n = self.v.matches.len();
        for i in rx.try_iter().flatten() {
            self.v.matches.push(i);
        }
        n != self.v.matches.len()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions_only() {
        for f in [
            "Film_v02.mov",
            "film_V3_Final.mp4",
            "film-final.mkv",
            "film.mp4",
        ] {
            assert_eq!(group(Path::new(f)), "film");
        }
        assert_ne!(group(Path::new("film2.mp4")), "film");
    }
}

#[test]
fn auto_queue_keeps_selection_and_ignores_sidecars() {
    let dir = std::env::temp_dir().join(format!(
        "pv-series-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir(&dir).unwrap();
    for name in [
        "pv_v10.mp4",
        "pv_v2.mov",
        "pv_final.mkv",
        "pv.srt",
        "pv.aac",
        "pv.png",
        "other.mp4",
    ] {
        std::fs::write(dir.join(name), []).unwrap();
    }
    let item = dir.join("pv_v10.mp4");
    let q = siblings(item.clone(), 1).recv().unwrap();
    assert_eq!(q.len(), 3);
    assert_eq!(q.current(), Some(item.as_path()));
    assert_eq!(q.previous_path(), Some(dir.join("pv_v2.mov").as_path()));
    assert_eq!(siblings(item, 2).recv().unwrap().len(), 4);
    std::fs::remove_dir_all(&dir).unwrap();
}
