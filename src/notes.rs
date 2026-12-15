use super::session::Status;
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub frame: u64,
    pub text: String,
}
#[derive(Default)]
pub struct Notebook {
    pub items: Vec<Note>,
    pub remember: bool,
    store: Option<PathBuf>,
}
fn note_path(file: &Path) -> io::Result<PathBuf> {
    // Path-independent fingerprint of size and three file regions. Never modify media.
    let mut reader = fs::File::open(file)?;
    let size = reader.metadata()?.len();
    let mut hash = 0xcbf29ce484222325u64 ^ size;
    let mut buf = [0u8; 4096];
    let len = size.min(4096);
    for pos in [0, (size - len) / 2, size - len] {
        reader.seek(SeekFrom::Start(pos))?;
        reader.read_exact(&mut buf[..len as usize])?;
        for byte in &buf[..len as usize] {
            hash = (hash ^ *byte as u64).wrapping_mul(0x100000001b3);
        }
    }
    let folder = if cfg!(test) {
        std::env::temp_dir().join(format!("PvPlayerTest-{}", std::process::id()))
    } else {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?)
            .join("Mplayer/Notes")
    };
    Ok(folder.join(format!("{hash:016x}.txt")))
}
impl Notebook {
    pub fn bind(&mut self, file: &Path) -> io::Result<()> {
        if !self.remember {
            return Ok(());
        }
        self.store = None;
        let path = note_path(file)?;
        let data = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        self.store = Some(path);
        for line in data.lines() {
            if let Some((n, text)) = line.split_once('\t')
                && let Ok(frame) = n.parse()
                && !self.items.iter().any(|x| x.frame == frame)
            {
                self.items.push(Note {
                    frame,
                    text: text.to_string(),
                });
            }
        }
        self.items.sort_by_key(|n| n.frame);
        Ok(())
    }
    pub fn update(&mut self, frame: u64, text: &str) -> io::Result<()> {
        let text = text.trim().replace(['\r', '\n', '\t'], " ");
        self.items.retain(|n| n.frame != frame);
        if !text.is_empty() {
            self.items.push(Note { frame, text });
            self.items.sort_by_key(|n| n.frame);
        }
        if self.remember {
            let path = self.store.as_ref().ok_or(io::ErrorKind::NotFound)?;
            fs::create_dir_all(path.parent().unwrap())?;
            let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
            let mut out = fs::File::create(&tmp)?;
            for n in &self.items {
                writeln!(&mut out, "{}\t{}", n.frame, n.text)?;
            }
            out.sync_all()?;
            drop(out);
            fs::rename(tmp, path)?;
        }
        Ok(())
    }
    pub fn clear(&mut self, file: &Path) -> io::Result<()> {
        let path = note_path(file)?;
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        self.items.clear();
        Ok(())
    }
    pub fn report(&self, name: &str, s: &Status) -> Option<String> {
        use crate::locale::tr;
        use std::fmt::Write;
        fn esc(t: &str) -> String {
            t.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
        }
        let tc = s.timeline()?;
        let mut out = String::from(
            r#"<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'"><title>PvPlayer</title>
<style>body{font:15px/1.5 system-ui,sans-serif;color:#162232;max-width:1100px;margin:4vw auto;padding:0 2vw}header{font-weight:600;color:#113e76}h1{font-size:24px;overflow-wrap:anywhere;margin:.5em 0}table{width:100%;border-collapse:collapse;margin:2em 0}th{text-align:left;color:#113e76;background:#f2f6fb}td,th{padding:.65em;border-bottom:1px solid #ccd6e1}td:not(:last-child){font:14px monospace;white-space:nowrap}td:last-child{width:55%;overflow-wrap:anywhere}tr{break-inside:avoid}@media print{body{margin:0;padding:0}thead{display:table-header-group}}</style>"#,
        );
        write!(out,"<header>PvPlayer &nbsp; / &nbsp; {}</header><h1>{}</h1>{:.6} fps &nbsp; · &nbsp; {} {}<table><thead><tr>",tr("审片报告"),esc(name),s.fps,self.items.len(),tr("批注")).ok()?;
        for k in ["零基帧号", "片内时码", "源时码", "批注"] {
            write!(out, "<th>{}</th>", tr(k)).ok()?;
        }
        out.push_str("</tr></thead><tbody>");
        for note in &self.items {
            let t = tc.seconds(note.frame);
            let source = if tc.sourced {
                tc.format(t)
            } else {
                "—".to_string()
            };
            write!(
                out,
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                note.frame,
                tc.relative().format(t),
                source,
                esc(&note.text)
            )
            .ok()?;
        }
        out.push_str("</tbody></table>");
        Some(out)
    }
    pub fn csv(&self, name: &str, s: &Status) -> String {
        use std::fmt::Write;
        fn quote(s: &str) -> String {
            let guard = if s.trim_start().starts_with(['=', '+', '-', '@']) {
                "'"
            } else {
                ""
            };
            format!("\"{guard}{}\"", s.replace('"', "\"\""))
        }
        let mut out = "\u{feff}文件名,源时码,片内时码,零基帧号,帧率,批注\r\n".to_string();
        if let Some(tc) = s.timeline() {
            for n in &self.items {
                let t = tc.seconds(n.frame);
                let source = if tc.sourced {
                    tc.format(t)
                } else {
                    String::new()
                };
                let _ = write!(
                    out,
                    "{},{},{},{},{:.6},{}\r\n",
                    quote(name),
                    source,
                    tc.relative().format(t),
                    n.frame,
                    s.fps,
                    quote(&n.text)
                );
            }
        }
        out
    }
}
#[test]
fn moved_media_and_csv() {
    let root = std::env::temp_dir().join(format!("PvPlayerTest-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let file = root.join("clip.mov");
    fs::write(&file, "persistent example").unwrap();
    let mut a = Notebook {
        remember: true,
        ..Default::default()
    };
    a.bind(&file).unwrap();
    a.update(1800, "=a, \u{22}复核\u{22}").unwrap();
    let other = root.join("新文件.mov");
    fs::rename(&file, &other).unwrap();
    let mut b = Notebook {
        remember: true,
        ..Default::default()
    };
    b.bind(&other).unwrap();
    assert_eq!(a.items, b.items);
    let st = Status {
        fps: 29.97,
        tc: "00:00:00;00".into(),
        ..Default::default()
    };
    b.update(1824, "</td><script>alert(1)</script>").unwrap();
    let html = b.report("测试 & <b>.mov", &st).unwrap();
    assert!(
        html.contains("00:01:00;02")
            && html.contains("&amp; &lt;b&gt;")
            && !html.contains("<script>")
    );
    b.update(1824, "").unwrap();
    let data = b.csv("视频.mov", &st);
    assert!(
        data.contains("00:01:00;02")
            && data.contains("'=a, ")
            && data.contains("\u{22}\u{22}复核\u{22}\u{22}")
    );
    b.clear(&other).unwrap();
    fs::remove_file(other).unwrap();
}
