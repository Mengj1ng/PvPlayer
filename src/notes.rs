use super::session::Status;
use crate::ink::{Mark, clean};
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
    pub end: u64,
    pub text: String,
    pub done: bool,
    pub marks: Vec<Mark>,
    pub replies: Vec<String>,
}
impl Note {
    fn new(frame: u64) -> Self {
        Self {
            frame,
            end: frame,
            text: String::new(),
            done: false,
            marks: vec![],
            replies: vec![],
        }
    }
    fn empty(&self) -> bool {
        self.text.is_empty() && self.marks.is_empty() && self.replies.is_empty()
    }
    pub fn summary(&self) -> &str {
        if !self.text.is_empty() {
            return &self.text;
        }
        if let Some(t) = self.marks.iter().find(|m| !m.text.is_empty()) {
            return &t.text;
        }
        self.marks.first().map_or("批注", |m| m.tool.title())
    }
    pub fn region(&self) -> Option<Region> {
        self.marks.iter().find_map(Mark::region)
    }
    pub fn status(&self) -> &'static str {
        if self.done { "已解决" } else { "待处理" }
    }
    fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split('\t');
        let frame = fields.next()?.parse().ok()?;
        let mut note = Self::new(frame);
        note.text = clean(fields.next()?);
        note.end = fields
            .next()
            .and_then(|v| v.parse().ok())
            .unwrap_or(frame)
            .max(frame);
        note.done = fields.next() == Some("1");
        let legacy = fields.next().and_then(Region::decode);
        for f in fields {
            if let Some(reply) = f.strip_prefix("R:") {
                let reply = clean(reply);
                if !reply.is_empty() {
                    note.replies.push(reply)
                }
            } else if let Some(m) = Mark::decode(f) {
                note.marks.push(m)
            }
        }
        if note.region().is_none()
            && let Some(area) = legacy
        {
            note.marks.insert(0, Mark::rectangle(area))
        }
        (!note.empty()).then_some(note)
    }
    fn row(&self) -> String {
        let mut row = format!(
            "{}\t{}\t{}\t{}\t{}",
            self.frame,
            self.text,
            self.end,
            u8::from(self.done),
            self.region().map(Region::code).unwrap_or_default()
        );
        for m in &self.marks {
            row.push('\t');
            row.push_str(&m.encode());
        }
        for r in &self.replies {
            row.push_str("\tR:");
            row.push_str(r);
        }
        row
    }
}
#[derive(Default)]
pub struct Notebook {
    pub items: Vec<Note>,
    pub remember: bool,
    pub start: Option<u64>,
    store: Option<PathBuf>,
    pub redo: Vec<(u64, Mark)>,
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
/// Publish only complete files. The temporary file stays next to the target
/// so the final rename cannot cross volumes.
pub fn atomic_file<T>(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<T>,
) -> io::Result<T> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = path.with_extension(format!(
        "pv-{}-{}.part",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        let value = write(&mut file)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(value)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
impl Notebook {
    fn rows(&self, output: &mut impl Write) -> io::Result<()> {
        for n in &self.items {
            writeln!(output, "{}", n.row())?;
        }
        Ok(())
    }
    pub fn portable(&mut self, media: &Path, path: &Path, export: bool) -> io::Result<String> {
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("pvreview"))
        {
            return Err(io::Error::other("请选择 .pvreview 文件"));
        }
        let id = note_path(media)?;
        let header = format!("PVREVIEW/1 {}", id.file_stem().unwrap().to_string_lossy());
        if export {
            let mut data = Vec::new();
            writeln!(&mut data, "{header}")?;
            self.rows(&mut data)?;
            atomic_file(path, |f| f.write_all(&data))?;
            return Ok("已备份可编辑批注".into());
        }
        if path.metadata()?.len() > 32 * 1024 * 1024 {
            return Err(io::Error::other("批注备份超过 32 MiB"));
        }
        let data = fs::read_to_string(path)?;
        let mut lines = data.lines();
        if lines.next() != Some(&header) {
            return Err(io::Error::other("备份与当前素材不匹配"));
        }
        let mut incoming = Vec::new();
        for line in lines {
            let n = Note::parse(line)
                .filter(|n| {
                    n.end < 1_000_000_000 && n.marks.len() <= 4096 && n.replies.len() <= 4096
                })
                .ok_or_else(|| io::Error::other("批注记录无效"))?;
            incoming.push(n);
        }
        let mut occupied: std::collections::HashSet<_> =
            self.items.iter().map(|n| n.frame).collect();
        let total = incoming.len();
        incoming.retain(|n| occupied.insert(n.frame));
        let added = incoming.len();
        if added > 0 {
            self.items.extend(incoming);
            self.items.sort_by_key(|n| n.frame);
            self.redo.clear();
            self.save()?;
        }
        Ok(format!("已导入 {added}   ·   跳过冲突 {}", total - added))
    }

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
        let mut occupied: std::collections::HashSet<_> =
            self.items.iter().map(|n| n.frame).collect();
        for note in data.lines().filter_map(Note::parse) {
            if occupied.insert(note.frame) {
                self.items.push(note);
            }
        }
        self.items.sort_by_key(|n| n.frame);
        Ok(())
    }
    pub fn reset(&mut self) {
        self.items.clear();
        self.start = None;
        self.store = None;
        self.redo.clear();
    }
    fn note_mut(&mut self, frame: u64) -> &mut Note {
        let i = self.items.partition_point(|n| n.frame < frame);
        if self.items.get(i).is_none_or(|n| n.frame != frame) {
            self.items.insert(i, Note::new(frame))
        }
        &mut self.items[i]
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
        let (frame, end) = (a.min(b), a.max(b));
        let text = clean(text);
        self.redo.clear();
        if text.is_empty() {
            self.items.retain(|n| n.frame != frame);
        } else {
            let n = self.note_mut(frame);
            if n.text != text || n.end != end {
                n.done = false;
                n.text = text;
                n.end = end;
            }
        }
        self.save()
    }
    pub fn mark(&mut self, frame: u64, region: Region, text: &str) -> io::Result<()> {
        self.annotate(frame, Mark::rectangle(region), text)
    }
    pub fn annotate(&mut self, frame: u64, m: Mark, text: &str) -> io::Result<()> {
        if !m.valid() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "标记无效"));
        }
        self.redo.clear();
        let n = self.note_mut(frame);
        let body = clean(text);
        if !body.is_empty() {
            n.text = body;
        }
        n.marks.push(m);
        n.done = false;
        self.save()
    }
    pub fn reply(&mut self, frame: u64, text: &str) -> io::Result<()> {
        let body = clean(text);
        if let Some(n) = self.items.iter_mut().find(|n| n.frame == frame)
            && !body.is_empty()
        {
            n.replies.push(body);
            n.done = false;
            self.save()?;
        }
        Ok(())
    }
    pub fn history(&mut self, frame: u64, redo: bool) -> io::Result<()> {
        if redo {
            if self.redo.last().is_some_and(|(at, _)| *at == frame)
                && let Some((_, m)) = self.redo.pop()
            {
                let n = self.note_mut(frame);
                n.marks.push(m);
                n.done = false;
            } else {
                return Ok(());
            }
        } else if let Some(n) = self.items.iter_mut().find(|n| n.frame == frame)
            && let Some(m) = n.marks.pop()
        {
            if self.redo.last().is_some_and(|(at, _)| *at != frame) {
                self.redo.clear();
            }
            self.redo.push((frame, m));
            n.done = false;
            self.items.retain(|n| !n.empty());
        } else {
            return Ok(());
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
            atomic_file(path, |f| self.rows(f))?;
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
        self.redo.clear();
        Ok(())
    }
    #[cfg(test)]
    pub fn report(&self, name: &str, s: &Status) -> Option<String> {
        crate::report::Report::text_only(name, s, &self.items)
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
            "\u{feff}文件名,源时码,片内时码,零基帧号,帧率,批注,结束帧,结束时码,处理状态,区域百分比,画面标注,跟进记录\r\n"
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
                    "{},{},{},{},{:.6},{},{},{},{},{},{},{}\r\n",
                    quote(name),
                    source,
                    tc.relative().format(t),
                    n.frame,
                    s.fps,
                    quote(&n.text),
                    n.end,
                    tc.relative().format(tc.seconds(n.end)),
                    n.status(),
                    n.region().map(Region::label).unwrap_or_default(),
                    quote(
                        &n.marks
                            .iter()
                            .map(|m| format!("{} {}", m.tool.title(), m.text))
                            .collect::<Vec<_>>()
                            .join(" / ")
                    ),
                    quote(&n.replies.join(" / "))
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
            prop_assert_eq!(note.region(),Some(area));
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

#[test]
fn reopen_rename_move_replace_and_restore() {
    let dir = std::env::temp_dir().join(format!("pv-review-roundtrip-{}", std::process::id()));
    let moved = dir.join("moved");
    fs::create_dir_all(&moved).unwrap();
    let original = dir.join("v01.mp4");
    let renamed = dir.join("片尾.mp4");
    let other = moved.join("片尾.mp4");
    let backup = moved.join("交付.pvreview");
    fs::write(&original, b"real-media-A").unwrap();
    let open = |file: &Path| {
        let mut b = Notebook {
            remember: true,
            ..Default::default()
        };
        b.bind(file).unwrap();
        b
    };
    let mut a = open(&original);
    a.range(33, 81, "修正位置").unwrap();
    a.mark(33, Region([100, 110, 200, 240]), "").unwrap();
    let mut arrow = Mark::new(crate::ink::Tool::Arrow, 4, [9900, 9000]);
    arrow.extend([7, 2000]);
    a.annotate(33, arrow, "").unwrap();
    a.reply(33, "已复查").unwrap();
    a.toggle(33).unwrap();
    a.portable(&original, &backup, true).unwrap();
    assert_eq!(open(&original).items, a.items);
    fs::rename(&original, &renamed).unwrap();
    assert_eq!(open(&renamed).items, a.items);
    fs::rename(&renamed, &other).unwrap();
    assert_eq!(open(&other).items, a.items);
    fs::write(&original, b"real-media-B").unwrap();
    let mut different = open(&original);
    assert!(different.items.is_empty() && different.portable(&original, &backup, false).is_err());
    let mut restored = open(&other);
    restored.clear(&other).unwrap();
    assert!(open(&other).items.is_empty());
    restored.portable(&other, &backup, false).unwrap();
    assert_eq!(open(&other).items, a.items);
    restored.update(33, "本地意见").unwrap();
    restored.portable(&other, &backup, false).unwrap();
    assert_eq!(restored.items[0].text, "本地意见");
    restored.clear(&other).unwrap();
    for f in [original, other, backup] {
        fs::remove_file(f).unwrap();
    }
    fs::remove_dir(moved).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[cfg(test)]
mod drawing_properties {
    use super::*;
    use proptest::prelude::*;
    proptest! {
        #![proptest_config(ProptestConfig::with_cases(4096))]
        #[test]
        fn fuzz_vector_storage(i in 1usize..6, ink in 0usize..5, x in 0u16..=10000,y in 0u16..=10000, points in prop::collection::vec((0u16..=10000,0u16..=10000),2..80)) {
            let mut m=Mark::new(crate::ink::Tool::ALL[i].0,ink,[x,y]);
            if i==5{m.text="中文 emoji 💡 <标题> : A;B".into();}
            for (a,b) in points{m.extend([a,b]);}
            if m.valid() {
                let mut book=Notebook::default();
                book.annotate(16,m.clone(),"").unwrap();
                prop_assert_eq!(Note::parse(&book.items[0].row()),Some(book.items[0].clone()));
                book.history(16,false).unwrap();
                prop_assert!(book.items.is_empty());
                book.history(16,true).unwrap();
                prop_assert_eq!(&book.items[0].marks[0],&m);
            }
        }
        #[test]
        fn fuzz_markup_parser(s in ".{0,128}",n in 0u32..15000) {
            let _=Note::parse(&s);
            let code=format!("M1:2:0,0;{n},50:{s}");
            if let Some(m)=Mark::decode(&code){
                prop_assert!(m.valid());
                prop_assert_eq!(Mark::decode(&m.encode()),Some(m));
            }
        }
    }
}
