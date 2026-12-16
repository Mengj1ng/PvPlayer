use super::session::Status;
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// Positions in ten-thousandths of the displayed image, independent of DPI.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region(pub [u16; 4]);
impl Region {
    fn decode(field: &str) -> Option<Self> {
        let mut values = field.split(',').map(|s| s.parse::<u16>().ok());
        let [a, b, c, d] = [
            values.next()??,
            values.next()??,
            values.next()??,
            values.next()??,
        ];
        (a < c && b < d && c <= 10000 && d <= 10000 && values.next().is_none())
            .then_some(Self([a, b, c, d]))
    }
    fn code(self) -> String {
        let [l, t, r, b] = self.0;
        format!("{l},{t},{r},{b}")
    }
    fn label(self) -> String {
        let [l, t, r, b] = self.0.map(|v| v as f32 / 100.);
        format!("{l:.2}% {t:.2}% – {r:.2}% {b:.2}%")
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub frame: u64,
    pub text: String,
    pub end: u64,
    pub done: bool,
    pub region: Option<Region>,
}
impl Note {
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split('\t');
        let frame = fields.next()?.parse::<u64>().ok()?;
        let text = fields.next()?.trim().to_owned();
        if text.is_empty() {
            return None;
        }
        // v1 used just frame + text. Extra fields remain optional.
        let end = fields
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(frame)
            .max(frame);
        let done = fields.next() == Some("1");
        Some(Self {
            frame,
            text,
            end,
            done,
            region: fields.next().and_then(Region::decode),
        })
    }
    fn row(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}",
            self.frame,
            self.text,
            self.end,
            u8::from(self.done),
            self.region.map(Region::code).unwrap_or_default()
        )
    }
    pub fn status(&self) -> &'static str {
        if self.done { "已解决" } else { "待处理" }
    }
}
#[derive(Default)]
pub struct Notebook {
    pub items: Vec<Note>,
    pub remember: bool,
    pub start: Option<u64>,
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
        for note in data.lines().filter_map(Note::parse) {
            if !self.items.iter().any(|n| n.frame == note.frame) {
                self.items.push(note);
            }
        }
        self.items.sort_by_key(|n| n.frame);
        Ok(())
    }
    pub fn update(&mut self, frame: u64, text: &str) -> io::Result<()> {
        let end = self
            .items
            .iter()
            .find(|n| n.frame == frame)
            .map_or(frame, |n| n.end);
        self.range(frame, end, text)
    }
    pub fn range(&mut self, a: u64, b: u64, text: &str) -> io::Result<()> {
        self.commit_note(a, b, text, None)
    }
    pub fn mark(&mut self, frame: u64, region: Region, text: &str) -> io::Result<()> {
        let end = self
            .items
            .iter()
            .find(|n| n.frame == frame)
            .map_or(frame, |n| n.end);
        self.commit_note(frame, end, text, Some(region))
    }
    fn commit_note(
        &mut self,
        a: u64,
        b: u64,
        text: &str,
        region: Option<Region>,
    ) -> io::Result<()> {
        let (frame, end) = (a.min(b), a.max(b));
        let text = text.trim().replace(['\r', '\n', '\t'], " ");
        let old = self.items.iter().position(|n| n.frame == frame);
        let region = region.or_else(|| old.and_then(|i| self.items[i].region));
        if let Some(i) = old {
            if self.items[i].text == text
                && self.items[i].end == end
                && self.items[i].region == region
            {
                return self.save();
            }
            self.items.remove(i);
        }
        if !text.is_empty() {
            let i = self.items.partition_point(|n| n.frame < frame);
            self.items.insert(
                i,
                Note {
                    frame,
                    end,
                    text,
                    done: false,
                    region,
                },
            );
        }
        self.save()
    }
    pub fn toggle(&mut self, frame: u64) -> io::Result<()> {
        if let Some(n) = self.items.iter_mut().find(|n| n.frame == frame) {
            n.done = !n.done;
        }
        self.save()
    }
    pub fn filtered(&self, pending: bool) -> impl DoubleEndedIterator<Item = &Note> + Clone {
        self.items.iter().filter(move |n| !pending || !n.done)
    }
    pub fn step(&self, frame: u64, pending: bool, next: bool) -> Option<(usize, u64)> {
        let mut iter = self
            .filtered(pending)
            .enumerate()
            .map(|(i, n)| (i, n.frame));
        if next {
            iter.clone()
                .find(|&(_, f)| f > frame)
                .or_else(|| iter.next())
        } else {
            iter.clone()
                .filter(|&(_, f)| f < frame)
                .last()
                .or_else(|| iter.last())
        }
    }
    pub fn save(&self) -> io::Result<()> {
        if self.remember {
            let path = self.store.as_ref().ok_or(io::ErrorKind::NotFound)?;
            fs::create_dir_all(path.parent().unwrap())?;
            let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
            let mut out = fs::File::create(&tmp)?;
            for n in &self.items {
                writeln!(&mut out, "{}", n.row())?;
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
        self.start = None;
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
        for k in [
            "零基帧号",
            "片内时码",
            "结束时码",
            "源时码",
            "处理状态",
            "区域",
            "批注",
        ] {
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
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                note.frame,
                tc.relative().format(t),
                tc.relative().format(tc.seconds(note.end)),
                source,
                tr(note.status()),note.region.map(Region::label).unwrap_or_default(),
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
        let mut out =
            "\u{feff}文件名,源时码,片内时码,零基帧号,帧率,批注,结束帧,结束时码,处理状态,区域百分比\r\n"
                .to_string();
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
                    "{},{},{},{},{:.6},{},{},{},{},{}\r\n",
                    quote(name),
                    source,
                    tc.relative().format(t),
                    n.frame,
                    s.fps,
                    quote(&n.text),
                    n.end,
                    tc.relative().format(tc.seconds(n.end)),
                    n.status(),
                    n.region.map(Region::label).unwrap_or_default()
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

#[cfg(test)]
mod properties {
    use super::*;
    use proptest::prelude::*;
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4096))]
        #[test]
        fn fuzz_review_lifecycle(ops in prop::collection::vec((0u64..25,0u64..25,0..4u8),1..80),f in 0u64..30,next in any::<bool>()) {
            let mut book=Notebook::default();
            for (a,b,action) in ops{
                match action {
                    0=>book.toggle(a).unwrap(),
                    1=>book.update(a,"").unwrap(),
                    _=> book.range(a,b," 甲\t乙\n💡 ").unwrap(),
                }
            }
            prop_assert!(book.items.windows(2).all(|p|p[0].frame<p[1].frame));
            for n in &book.items{
                prop_assert!(n.end>=n.frame);
                prop_assert_eq!(Note::parse(&n.row()),Some(n.clone()));
            }
            let pending:Vec<_>=book.items.iter().filter(|n|!n.done).map(|n|n.frame).collect();
            let choice=book.step(f,true,next);
            prop_assert_eq!(choice.is_none(),pending.is_empty());
            if let Some((i,at))=choice{
                prop_assert_eq!(pending[i],at);
                let j=if next{pending.partition_point(|&x|x<=f)}else{pending.partition_point(|&x|x<f)+pending.len()-1};
                prop_assert_eq!(j%pending.len(),i);
            }
        }
        #[test]
        fn fuzz_region(a in 0u16..10000,b in 0u16..10000, x in 1u16..10001,y in 1u16..10001) {
            let area=Region([a,b,x.max(a+1),y.max(b+1)]);
            let mut book=Notebook::default();
            book.mark(17,area,"alpha").unwrap();
            book.toggle(17).unwrap();
            book.range(17,31,"modified").unwrap();
            let note=Note::parse(&book.items[0].row()).unwrap();
            prop_assert_eq!(note.region,Some(area));
            prop_assert_eq!(note.end,31);
            prop_assert!(!note.done);
            prop_assert!(Region::decode("0,0,11000,17").is_none());
        }
        #[test]
        fn fuzz_legacy_notes(text in ".{1,80}",frame in 0u64..5_000_000) {
            let mut b=Notebook::default();
            let legacy=Note::parse(&format!("{frame}\told")).unwrap();
            prop_assert_eq!((legacy.frame,legacy.end,legacy.done),(frame,frame,false));
            b.items.push(legacy);
            b.toggle(frame).unwrap();
            let s=format!("+{text}</script>");
            b.range(frame,frame+9,&s).unwrap();
            let n=&b.items[0];
            prop_assert!(!n.done);
            prop_assert_eq!(Note::parse(&n.row()),Some(n.clone()));
            let status=Status{fps:60.,..Default::default()};
            prop_assert!(b.csv("=file",&status).contains("\"'+"));
            prop_assert!(!b.report("x",&status).unwrap().contains("</script>"));
        }
    }
}
