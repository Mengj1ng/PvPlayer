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
    // Round-trip the fourth legacy field without exposing task states.
    legacy_done: bool,
    pub marks: Vec<Mark>,
    pub replies: Vec<String>,
}
impl Note {
    fn new(frame: u64) -> Self {
        Self {
            frame,
            end: frame,
            text: String::new(),
            legacy_done: false,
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
        note.legacy_done = fields.next() == Some("1");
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
            u8::from(self.legacy_done),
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
    media: Option<PathBuf>,
    store: Option<PathBuf>,
    saved: Vec<Note>,
    modified: bool,
    undo: Vec<Change>,
    redo: Vec<Change>,
}
#[derive(Clone, Debug, PartialEq)]
enum Change {
    Edit(u64, Option<Note>),
    All(Vec<Note>),
}
const BACKUP_MAX: usize = 32 * 1024 * 1024;
const BACKUP_TOO_LARGE: &str = "批注备份超过 32 MiB";
const FNV_OFFSET: u64 = 0xcbf29ce484222325;

// Detect accidental file damage. This is not an authentication mechanism.
fn checksum(seed: u64, bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(seed, |h, &b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}
fn note_path(file: &Path) -> io::Result<PathBuf> {
    // Path-independent fingerprint of size and three file regions. Never modify media.
    let mut reader = fs::File::open(file)?;
    let size = reader.metadata()?.len();
    let mut hash = FNV_OFFSET ^ size;
    let mut buf = [0u8; 4096];
    let len = size.min(4096);
    for pos in [0, (size - len) / 2, size - len] {
        reader.seek(SeekFrom::Start(pos))?;
        reader.read_exact(&mut buf[..len as usize])?;
        hash = checksum(hash, &buf[..len as usize]);
    }
    let folder = if cfg!(test) {
        std::env::temp_dir().join(format!("PvPlayerTest-{}", std::process::id()))
    } else {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?)
            .join("Mplayer/Notes")
    };
    Ok(folder.join(format!("{hash:016x}.txt")))
}
fn invalid_backup() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "批注记录无效")
}
fn fits_backup(note: &Note) -> bool {
    note.end < 1_000_000_000 && note.marks.len() <= 4096 && note.replies.len() <= 4096
}
fn backup_header(key: &str, body: &str) -> String {
    format!(
        "PVREVIEW/2 {key} {:016x}",
        checksum(FNV_OFFSET, body.as_bytes())
    )
}
fn decode_backup(key: &str, data: &str) -> io::Result<Vec<Note>> {
    if data.len() > BACKUP_MAX {
        return Err(io::Error::other(BACKUP_TOO_LARGE));
    }
    let (header, body) = data.split_once('\n').ok_or_else(invalid_backup)?;
    let header = header.trim_end_matches('\r');
    if header.split_whitespace().nth(1) != Some(key) {
        return Err(io::Error::other("备份与当前素材不匹配"));
    }
    if !(header == format!("PVREVIEW/1 {key}") || header == backup_header(key, body))
        || !data.ends_with('\n')
    {
        return Err(invalid_backup());
    }
    let mut incoming: Vec<Note> = Vec::new();
    for line in body.lines() {
        // Autosaves tolerate older, incomplete records. A portable backup
        // must reproduce every field, including drawing order and geometry.
        if line.matches('\t').count() > 4 + 2 * 4096 {
            return Err(invalid_backup());
        }
        let n = Note::parse(line).ok_or_else(invalid_backup)?;
        if !fits_backup(&n)
            || n.row() != line
            || incoming.last().is_some_and(|old| old.frame >= n.frame)
        {
            return Err(invalid_backup());
        }
        incoming.push(n);
    }
    Ok(incoming)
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
        if self.store.as_ref().is_some_and(|stored| stored != &id) {
            return Err(io::Error::other("备份与当前素材不匹配"));
        }
        let key = id.file_stem().unwrap().to_string_lossy();
        if export {
            let mut body = String::new();
            let overhead = backup_header(&key, "").len() + 1;
            let mut previous = None;
            for n in &self.items {
                if !fits_backup(n) || previous.is_some_and(|f| f >= n.frame) {
                    return Err(invalid_backup());
                }
                let row = n.row();
                if overhead + body.len() + row.len() + 1 > BACKUP_MAX {
                    return Err(io::Error::other(BACKUP_TOO_LARGE));
                }
                if Note::parse(&row).as_ref() != Some(n) {
                    return Err(invalid_backup());
                }
                body.push_str(&row);
                body.push('\n');
                previous = Some(n.frame);
            }
            atomic_file(path, |f| {
                writeln!(f, "{}", backup_header(&key, &body))?;
                f.write_all(body.as_bytes())
            })?;
            return Ok("已备份可编辑批注".into());
        }
        let mut data = String::new();
        let source = fs::File::open(path)?;
        if source.metadata()?.len() > BACKUP_MAX as u64 {
            return Err(io::Error::other(BACKUP_TOO_LARGE));
        }
        source
            .take(BACKUP_MAX as u64 + 1)
            .read_to_string(&mut data)?;
        let mut incoming = decode_backup(&key, &data)?;
        let occupied: std::collections::HashSet<_> = self.items.iter().map(|n| n.frame).collect();
        let total = incoming.len();
        incoming.retain(|n| !occupied.contains(&n.frame));
        let added = incoming.len();
        if added > 0 {
            self.items.extend(incoming);
            self.items.sort_by_key(|n| n.frame);
            if let Err(e) = self.save() {
                self.items.retain(|n| occupied.contains(&n.frame));
                self.modified = self.items != self.saved;
                return Err(e);
            }
            self.redo.clear();
            self.undo.clear();
        }
        Ok(format!("已导入 {added}   ·   跳过冲突 {}", total - added))
    }

    pub fn bind(&mut self, file: &Path) -> io::Result<()> {
        // The queue may already point to a different file by the time a
        // sequence is reindexed. Only carry edits and history for this path.
        let same = self.media.as_deref() == Some(file);
        let keep = same && self.dirty();
        if keep && self.store.is_some() {
            return Ok(());
        }
        let path = note_path(file);
        let same_store = same && path.as_ref().is_ok_and(|p| self.store.as_ref() == Some(p));
        if !keep && !same_store {
            self.reset();
            self.media = Some(file.to_owned());
        }
        let path = path?;
        let data = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        self.store = Some(path);
        let mut frames = std::collections::HashSet::new();
        let mut saved: Vec<_> = data
            .lines()
            .filter_map(Note::parse)
            .filter(|note| frames.insert(note.frame))
            .collect();
        saved.sort_by_key(|n| n.frame);
        if same_store {
            if self.saved == saved {
                return Ok(());
            }
            // Another window saved new notes. Its edits are not part of
            // the undo stack from the previously loaded snapshot.
            self.start = None;
            self.undo.clear();
            self.redo.clear();
        }
        self.saved = saved;
        if keep {
            // A failed first bind can succeed on retry. Merge any edits
            // made in the meantime without treating them as persisted.
            let occupied: std::collections::HashSet<_> =
                self.items.iter().map(|n| n.frame).collect();
            self.items.extend(
                self.saved
                    .iter()
                    .filter(|n| !occupied.contains(&n.frame))
                    .cloned(),
            );
            self.items.sort_by_key(|n| n.frame);
            self.modified = self.items != self.saved;
        } else {
            self.items.clone_from(&self.saved);
        }
        Ok(())
    }
    // Called on the playback clock. Compare snapshots only when editing.
    pub fn dirty(&self) -> bool {
        self.modified
    }
    pub fn reset(&mut self) {
        self.items.clear();
        self.saved.clear();
        self.modified = false;
        self.start = None;
        self.media = None;
        self.store = None;
        self.redo.clear();
        self.undo.clear();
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
        self.record(frame);
        if text.is_empty() {
            self.items.retain(|n| n.frame != frame);
        } else {
            let n = self.note_mut(frame);
            if n.text != text || n.end != end {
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
        self.record(frame);
        let n = self.note_mut(frame);
        let body = clean(text);
        if !body.is_empty() {
            n.text = body;
        }
        n.marks.push(m);
        self.save()
    }
    // Legacy replies remain in backups and exports. No new replies are authored.
    #[cfg(test)]
    pub fn reply(&mut self, frame: u64, text: &str) -> io::Result<()> {
        let body = clean(text);
        if !body.is_empty() && self.items.iter().any(|n| n.frame == frame) {
            self.record(frame);
            let n = self.note_mut(frame);
            n.replies.push(body);
            self.save()?;
        }
        Ok(())
    }
    pub fn remove(&mut self, frame: u64, mark: Option<usize>) -> io::Result<bool> {
        let Ok(i) = self.items.binary_search_by_key(&frame, |n| n.frame) else {
            return Ok(false);
        };
        if mark.is_some_and(|j| j >= self.items[i].marks.len()) {
            return Ok(false);
        }
        self.record(frame);
        if let Some(j) = mark {
            self.items[i].marks.remove(j);
            if self.items[i].empty() {
                self.items.remove(i);
            }
        } else {
            self.items.remove(i);
        }
        self.save().map(|_| true)
    }
    fn record(&mut self, frame: u64) {
        self.redo.clear();
        if self.undo.len() >= 64 {
            self.undo.remove(0);
        }
        self.undo.push(Change::Edit(
            frame,
            self.items.iter().find(|n| n.frame == frame).cloned(),
        ));
    }
    pub fn replace_mark(&mut self, f: u64, i: usize, m: Mark) -> io::Result<()> {
        if !m.valid()
            || !self
                .items
                .iter()
                .any(|n| n.frame == f && n.marks.get(i).is_some_and(|old| old != &m))
        {
            return Ok(());
        }
        self.record(f);
        self.note_mut(f).marks[i] = m;
        self.save()
    }
    pub fn can(&self, redo: bool) -> bool {
        !(if redo { &self.redo } else { &self.undo }).is_empty()
    }
    pub fn history(&mut self, _frame: u64, redo: bool) -> io::Result<()> {
        let Some(change) = (if redo { &mut self.redo } else { &mut self.undo }).pop() else {
            return Ok(());
        };
        let inverse = match change {
            Change::Edit(frame, old) => {
                let pos = self.items.partition_point(|n| n.frame < frame);
                let removed = self
                    .items
                    .get(pos)
                    .is_some_and(|n| n.frame == frame)
                    .then(|| self.items.remove(pos));
                if let Some(note) = old {
                    self.items.insert(pos, note);
                }
                Change::Edit(frame, removed)
            }
            Change::All(all) => Change::All(std::mem::replace(&mut self.items, all)),
        };
        (if redo { &mut self.undo } else { &mut self.redo }).push(inverse);
        self.save()
    }
    pub fn step(&self, frame: u64, next: bool) -> Option<(usize, u64)> {
        let count = self.items.len();
        if count == 0 {
            return None;
        }
        let i = if next {
            self.items.partition_point(|n| n.frame <= frame) % count
        } else {
            (self.items.partition_point(|n| n.frame < frame) + count - 1) % count
        };
        Some((i, self.items[i].frame))
    }
    pub fn save(&mut self) -> io::Result<()> {
        if self.remember {
            return self.manual();
        }
        self.modified = self.items != self.saved;
        Ok(())
    }
    pub fn manual(&mut self) -> io::Result<()> {
        if let Err(e) = self.write_store() {
            self.modified = self.items != self.saved;
            return Err(e);
        }
        self.saved.clone_from(&self.items);
        self.modified = false;
        Ok(())
    }
    fn write_store(&self) -> io::Result<()> {
        let path = self.store.as_ref().ok_or(io::ErrorKind::NotFound)?;
        fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let mut next = Vec::new();
        self.rows(&mut next)?;
        match fs::read(path) {
            Ok(old) if old == next => return Ok(()),
            Ok(old) if !old.is_empty() && old.len() <= BACKUP_MAX => {
                for i in (1..=3).rev() {
                    let dest = path.with_extension(format!("prev{i}"));
                    if i == 1 {
                        atomic_file(&dest, |f| f.write_all(&old))?;
                    } else {
                        let src = path.with_extension(format!("prev{}", i - 1));
                        if let Ok(data) = fs::read(src) {
                            atomic_file(&dest, |f| f.write_all(&data))?;
                        }
                    }
                }
            }
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        atomic_file(path, |f| f.write_all(&next))
    }
    fn swap_all(&mut self, next: Vec<Note>) -> io::Result<()> {
        let old = std::mem::replace(&mut self.items, next);
        if let Err(e) = self.manual() {
            self.items = old;
            self.modified = self.items != self.saved;
            return Err(e);
        }
        self.start = None;
        self.redo.clear();
        self.undo.clear();
        self.undo.push(Change::All(old));
        Ok(())
    }
    pub fn recover(&mut self, n: usize) -> io::Result<()> {
        let file = self
            .store
            .as_ref()
            .ok_or(io::ErrorKind::NotFound)?
            .with_extension(format!("prev{n}"));
        let data = fs::read_to_string(file)?;
        let next = data
            .lines()
            .map(Note::parse)
            .collect::<Option<Vec<_>>>()
            .ok_or_else(invalid_backup)?;
        if next.is_empty() || !next.windows(2).all(|p| p[0].frame < p[1].frame) {
            return Err(invalid_backup());
        }
        self.swap_all(next)
    }
    pub fn clear(&mut self, file: &Path) -> io::Result<()> {
        if self.store.as_ref() != Some(&note_path(file)?) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.swap_all(Vec::new())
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
            "\u{feff}文件名,源时码,片内时码,零基帧号,帧率,批注,结束帧,结束时码,区域百分比,画面标注,跟进记录\r\n"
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
                    "{},{},{},{},{:.6},{},{},{},{},{},{}\r\n",
                    quote(name),
                    source,
                    tc.relative().format(t),
                    n.frame,
                    s.fps,
                    quote(&n.text),
                    n.end,
                    tc.relative().format(tc.seconds(n.end)),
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
fn sequence_rebind_preserves_edits_and_history_for_the_same_path_only() {
    let dir = std::env::temp_dir().join(format!("pv-rebind-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let a = dir.join("shot.001.exr");
    let b = dir.join("shot.002.exr");
    fs::write(&a, a.to_string_lossy().as_bytes()).unwrap();
    fs::write(&b, b.to_string_lossy().as_bytes()).unwrap();
    let mut book = Notebook::default();
    book.bind(&a).unwrap();
    book.mark(11, Region([0, 0, 20, 30]), "edge").unwrap();
    book.bind(&a).unwrap();
    assert!(book.dirty() && book.can(false));
    assert_eq!(book.items[0].marks.len(), 1);
    book.history(11, false).unwrap();
    assert!(!book.dirty());
    book.bind(&a).unwrap();
    book.history(11, true).unwrap();
    assert!(book.dirty());
    book.manual().unwrap();
    assert!(!book.dirty());
    book.remove(11, None).unwrap();
    book.bind(&a).unwrap();
    assert!(book.dirty() && book.items.is_empty());
    book.history(11, false).unwrap();
    assert!(!book.dirty());
    book.update(11, "unsaved").unwrap();
    book.bind(&b).unwrap();
    assert!(!book.dirty() && !book.can(false) && book.items.is_empty());
    book.bind(&a).unwrap();
    assert_eq!(book.items[0].text, "edge");
    let store = book.store.clone().unwrap();
    book.manual().unwrap();
    assert!(!store.with_extension("prev1").exists());
    fs::write(&store, "12\tother window\n").unwrap();
    book.bind(&a).unwrap();
    assert_eq!(book.items[0].text, "other window");
    assert!(!book.dirty() && !book.can(false));
    fs::write(&a, b.to_string_lossy().as_bytes()).unwrap();
    book.bind(&a).unwrap();
    assert!(book.items.is_empty());
    fs::remove_file(store).unwrap();
    fs::remove_file(a).unwrap();
    fs::remove_file(b).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn sequence_rebind_retries_failed_autosaves_without_losing_changes() {
    let file = std::env::temp_dir().join(format!("pv-bind-retry-{}.exr", std::process::id()));
    let mut book = Notebook {
        remember: true,
        ..Default::default()
    };
    assert!(book.bind(&file).is_err());
    assert!(book.update(0, "keep me").is_err());
    assert!(book.dirty());
    assert!(book.bind(&file).is_err());
    fs::write(&file, file.to_string_lossy().as_bytes()).unwrap();
    book.bind(&file).unwrap();
    assert!(book.dirty());
    assert_eq!(book.items[0].text, "keep me");
    book.manual().unwrap();
    assert!(!book.dirty());
    let store = book.store.replace(file.clone().join("denied")).unwrap();
    assert!(book.remove(0, None).is_err());
    assert!(book.dirty() && book.items.is_empty());
    book.reset();
    assert!(!book.dirty());
    fs::remove_file(store).unwrap();
    fs::remove_file(file).unwrap();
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
            && !html.contains("待处理")
            && !html.contains("已解决")
    );
    b.update(1824, "").unwrap();
    let data = b.csv("视频.mov", &st);
    assert!(
        !data.contains("处理状态")
            && data.contains("00:01:00;02")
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
        fn fuzz_portable_round_trip_and_damage(text in ".{0,96}", frame in 0u64..999_999_999, cut in any::<u16>()) {
            let mut book = Notebook::default();
            book.mark(frame, Region([7, 12, 238, 760]), &format!("[{text}]")).unwrap();
            book.reply(frame, &format!("复查 {text}✓")).unwrap();
            book.update(frame + 1, "第二帧").unwrap();
            let key = "0123456789abcdef";
            let mut bytes = Vec::new();
            book.rows(&mut bytes).unwrap();
            let mut body = String::from_utf8(bytes).unwrap();
            let header = backup_header(key, &body);
            for version in [format!("PVREVIEW/1 {key}"), header.clone()] {
                let decoded = decode_backup(key, &format!("{version}\n{body}")).unwrap();
                prop_assert_eq!(&decoded, &book.items);
            }
            let n = cut as usize % body.chars().count();
            let (at, ch) = body.char_indices().nth(n).unwrap();
            body.replace_range(at..at + ch.len_utf8(), if ch == 'X' { "Y" } else { "X" });
            let damaged = format!("{header}\n{body}");
            prop_assert!(decode_backup(key, &damaged).is_err());
        }
        #[test]
        fn fuzz_review_lifecycle(ops in prop::collection::vec((0u64..25,0u64..25,0..4u8),1..80),f in 0u64..30,next in any::<bool>()) {
            let mut book=Notebook::default();
            for (a,b,action) in ops{
                match action {
                    0=>book.reply(a,"复查").unwrap(),
                    1=>book.update(a,"").unwrap(),
                    _=> book.range(a,b," 甲\t乙\n💡 ").unwrap(),
                }
            }
            prop_assert!(book.items.windows(2).all(|p|p[0].frame<p[1].frame));
            for n in &book.items{
                prop_assert!(n.end>=n.frame);
                prop_assert_eq!(Note::parse(&n.row()),Some(n.clone()));
            }
            let frames:Vec<_>=book.items.iter().map(|n|n.frame).collect();
            let choice=book.step(f,next);
            prop_assert_eq!(choice.is_none(),frames.is_empty());
            if let Some((i,at))=choice{
                prop_assert_eq!(frames[i],at);
                let j=if next{frames.partition_point(|&x|x<=f)}else{frames.partition_point(|&x|x<f)+frames.len()-1};
                prop_assert_eq!(j%frames.len(),i);
            }
        }
        #[test]
        fn fuzz_region(a in 0u16..10000,b in 0u16..10000, x in 1u16..10001,y in 1u16..10001) {
            let area=Region([a,b,x.max(a+1),y.max(b+1)]);
            let mut book=Notebook::default();
            book.mark(17,area,"alpha").unwrap();
            book.reply(17,"第二遍").unwrap();
            book.range(17,31,"modified").unwrap();
            let note=Note::parse(&book.items[0].row()).unwrap();
            prop_assert_eq!(note.region(),Some(area));
            prop_assert_eq!(note.end,31);
            prop_assert_eq!(&note.replies, &["第二遍"]);
            prop_assert!(Region::decode("0,0,11000,17").is_none());
        }
        #[test]
        fn fuzz_legacy_notes(text in ".{1,80}",frame in 0u64..5_000_000) {
            let mut b=Notebook::default();
            let legacy=Note::parse(&format!("{frame}\told")).unwrap();
            prop_assert_eq!((legacy.frame,legacy.end,legacy.legacy_done),(frame,frame,false));
            b.items.push(legacy);
            b.reply(frame,"复查").unwrap();
            let s=format!("+{text}</script>");
            b.range(frame,frame+9,&s).unwrap();
            let n=&b.items[0];
            prop_assert_eq!(&n.replies, &["复查"]);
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
    a.reply(33, "再核一次").unwrap();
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

#[test]
fn backup_rejects_truncated_corrupt_or_noncanonical_records() {
    let key = "0123456789abcdef";
    let body = "3\t箭头\t9\t0\t\tM1:1:20,10;180,75:\tR:跟进\n8\t文字\t8\t1\t\n";
    let original = format!("{}\n{body}", backup_header(key, body));
    let expected = decode_backup(key, &original).unwrap();
    assert_eq!(expected.len(), 2);
    let v1 = format!("PVREVIEW/1 {key}\n{body}");
    assert_eq!(decode_backup(key, &v1).unwrap(), expected);
    assert_eq!(
        decode_backup(key, &v1.replace('\n', "\r\n")).unwrap(),
        expected
    );
    for index in 0..original.len() {
        if original.is_char_boundary(index) {
            assert!(
                decode_backup(key, &original[..index]).is_err(),
                "prefix {index}"
            );
        }
        let mut damaged = original.as_bytes().to_vec();
        damaged[index] ^= 1;
        if let Ok(text) = std::str::from_utf8(&damaged) {
            assert!(decode_backup(key, text).is_err(), "corrupt offset {index}");
        }
    }
    for row in [
        "3\t正文\t9\t0\t\tM1:1:200,5;900",
        "3\t正文\t9\t0\t\tM2:2:0,0;12345,1:",
        "3\t正文\t2\t0\t",
        "3\t正文\t9\t2\t",
        "3\t正文\t9\t0\t\tR:",
        "3\t正文\t9\t0\t\tunknown",
        "3\t正文\t9\t0\t\n3\t重复\t9\t0\t",
    ] {
        assert!(decode_backup(key, &format!("PVREVIEW/1 {key}\n{row}\n")).is_err());
    }
}

#[test]
fn portable_limits_and_failed_save_leave_originals_intact() {
    let dir = std::env::temp_dir().join(format!("pv-review-integrity-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let media = dir.join("clip.mp4");
    let backup = dir.join("clip.PVREVIEW");
    fs::write(&media, b"sandcastle-4096").unwrap();
    let mut src = Notebook::default();
    src.update(1, "核对").unwrap();
    src.items[0].replies = vec!["复查".into(); 4096];
    src.portable(&media, &backup, true).unwrap();
    let before = fs::read(&backup).unwrap();
    let mut dst = Notebook::default();
    dst.portable(&media, &backup, false).unwrap();
    assert_eq!(dst.items, src.items);
    src.reply(1, "超出").unwrap();
    assert!(src.portable(&media, &backup, true).is_err());
    assert_eq!(fs::read(&backup).unwrap(), before);
    dst.reset();
    dst.update(10, "本地意见").unwrap();
    dst.mark(10, Region([1, 2, 3, 4]), "").unwrap();
    dst.history(10, false).unwrap();
    let saved = (dst.items.clone(), dst.redo.clone());
    dst.remember = true;
    // No bound store. Persistence fails, so the merge must not become visible.
    assert!(dst.portable(&media, &backup, false).is_err());
    assert_eq!((&dst.items, &dst.redo), (&saved.0, &saved.1));
    let huge = fs::File::create(&backup).unwrap();
    huge.set_len(BACKUP_MAX as u64 + 1).unwrap();
    drop(huge);
    assert_eq!(
        dst.portable(&media, &backup, false)
            .unwrap_err()
            .to_string(),
        BACKUP_TOO_LARGE
    );
    for path in [media, backup] {
        fs::remove_file(path).unwrap();
    }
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

#[test]
fn restore_and_undo_entire_clip() {
    let file = std::env::temp_dir().join(format!("pv-review-test-{}.mov", std::process::id()));
    fs::write(&file, file.to_string_lossy().as_bytes()).unwrap();
    let mut n = Notebook::default();
    n.bind(&file).unwrap();
    n.update(2, "one").unwrap();
    n.manual().unwrap();
    n.update(2, "two").unwrap();
    n.manual().unwrap();
    n.reply(2, "ready").unwrap();
    n.manual().unwrap();
    n.clear(&file).unwrap();
    assert!(n.items.is_empty());
    n.history(0, false).unwrap();
    assert_eq!(n.items[0].replies.len(), 1);
    n.history(0, true).unwrap();
    assert!(n.items.is_empty());
    n.recover(2).unwrap();
    assert_eq!(&n.items[0].text, "two");
    assert!(n.items[0].replies.is_empty());
    let mut r = Notebook::default();
    r.bind(&file).unwrap();
    assert_eq!(r.items, n.items);
    fs::remove_file(file).unwrap();
}

#[test]
fn deleting_one_mark_does_not_remove_its_siblings_or_caption() {
    let mut b = Notebook::default();
    let mut m = Mark::new(crate::ink::Tool::Arrow, 0, [10, 100]);
    m.points.push([4000, 2300]);
    b.annotate(12, m.clone(), "keep").unwrap();
    b.annotate(12, m, "").unwrap();
    assert!(!b.remove(12, Some(3)).unwrap());
    assert!(b.remove(12, Some(0)).unwrap());
    assert_eq!(b.items[0].marks.len(), 1);
    assert_eq!(b.items[0].text, "keep");
    b.history(12, false).unwrap();
    assert_eq!(b.items[0].marks.len(), 2);
    b.remove(12, None).unwrap();
    assert!(b.items.is_empty());
    b.history(12, false).unwrap();
    assert_eq!(b.items[0].marks.len(), 2);
}
