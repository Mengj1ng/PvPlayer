use super::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Menu,
    Copy,
    Choose(usize, usize),
    Flag(usize),
    Video,
    Cancel,
    Locate,
    Exchange(bool),
    Color(u64, usize),
    Only,
    Transfer,
    Apply(i32),
}
pub type Overlay = (Vec<ink::Mark>, String);
#[derive(Default)]
pub struct State {
    pub copy: Option<(u64, Overlay)>,
    pub height: i32,
    pub edit_lines: i32,
    pub edit_top: i32,
    pub line: usize,
    pub more: bool,
    pub selected: Option<u64>,
    pub drag: Option<Drag>,
    pub opt: [usize; 4],
    pub off: [bool; 5],
    pub job: Option<movie::Job>,
    pub last_export: Option<movie::Outcome>,
    pub only: bool,
    pub transfer: Option<(Vec<notes::Note>, f64)>,
    generation: u64,
}
impl State {
    pub fn drag_hint(&self) -> Option<String> {
        let (a, b) = self.drag.as_ref().filter(|d| d.moved)?.span;
        Some(format!("#{a} – #{b}   ·   {} 帧", b - a + 1))
    }
    pub fn export_label(&self) -> &str {
        if let Some(j) = &self.job {
            return j.label.as_str();
        }
        match &self.last_export {
            None => "导出 ▾",
            Some(Ok(_)) => "已导出 ▾",
            Some(Err(e)) if e == "视频导出已取消" => "已取消 ▾",
            Some(Err(_)) => "失败 ▾",
        }
    }
    pub fn padding(&self, fps: f64) -> u64 {
        [0, 12, 24, fps.round() as u64][self.opt[3]]
    }
}
#[derive(Clone, Copy)]
enum Handle {
    New,
    Move,
    Start,
    End,
}
pub struct Drag {
    original: Option<u64>,
    end: u64,
    anchor: u64,
    x: i32,
    handle: Handle,
    span: (u64, u64),
    moved: bool,
    generation: u64,
}
impl Drag {
    fn update(&mut self, f: u64, last: u64) {
        let a = self.original.unwrap_or(self.anchor);
        let (l, r) = match self.handle {
            Handle::New | Handle::End => (a, f),
            Handle::Start => (f, self.end),
            Handle::Move => {
                let len = self.end.saturating_sub(a).min(last);
                let l = (a as i128 + f as i128 - self.anchor as i128).clamp(0, (last - len) as i128)
                    as u64;
                (l, l + len)
            }
        };
        self.span = (l.min(r), l.max(r));
    }
}
impl View {
    pub fn paint_markers(&mut self, c: &Canvas, s: &Session, r: R) {
        let R(x, y, w, h) = r;
        if h == 0 || w <= 0 || s.st.dur <= 0. {
            return;
        }
        c.rect(r, c.p.bar);
        let Some(tc) = s.st.timeline() else { return };
        self.hits.push((r, Lane));
        let ruler = self.ruler;
        let pos =
            |f| x + (ruler.local(tc.seconds(f) / s.st.dur).clamp(0., 1.) * w as f64).round() as i32;
        let mut edges = [i32::MIN; 3];
        let rows = (h as usize / 16).clamp(1, 3);
        let drag = self.review.drag.as_ref().filter(|d| d.moved);
        if s.notes.items.is_empty() && drag.is_none() {
            c.text(
                r,
                "Alt + 拖动创建区间    ·    Shift 吸附",
                12,
                c.p.dim,
                true,
            );
        }
        for n in &s.notes.items {
            if tc.seconds(n.frame) >= s.st.dur
                || tc.seconds(n.end) < ruler.at(0.) * s.st.dur
                || tc.seconds(n.frame) > ruler.at(1.) * s.st.dur
                || drag.is_some_and(|d| d.original == Some(n.frame))
            {
                continue;
            }
            let l = pos(n.frame);
            let end = pos(n.end);
            let i = edges[..rows]
                .iter()
                .position(|&e| e < l - 4)
                .unwrap_or(rows - 1);
            let top = y + i as i32 * 16 + 1;
            let color = if n.color == 0 {
                c.p.accent
            } else {
                ink::COLORS[n.color - 1]
            };
            let active = self.review.selected == Some(n.frame);
            let b = R(l - 4, top, (end - l + 8).max(9), 14);
            edges[i] = end + 5;
            c.round(
                b,
                3,
                if active {
                    color
                } else {
                    view::blend(c.p.bar, color, 0.43)
                },
            );
            for (index, f) in [(n.frame, l), (n.end, end)] {
                if ruler.contains(tc.seconds(index) / s.st.dur) {
                    c.round(R(f - 2, top, 4, 14), 2, color);
                }
            }
            if b.2 > 40 {
                c.raw_text(
                    R(l + 5, top, b.2 - 18, 14),
                    n.summary(),
                    11,
                    if active { c.p.bar } else { c.p.ink },
                    false,
                )
            }
            self.hits.push((b, Marker(n.frame)));
        }
        if let Some(d) = drag {
            let (a, b) = d.span;
            let l = pos(a);
            let end = pos(b);
            c.round(
                R(l - 2, y + 1, end - l + 5, h - 2),
                2,
                view::blend(c.p.bar, c.p.accent, 0.6),
            );
        }
    }
}
impl App {
    fn cursor_frame(&self, snap: bool) -> Option<u64> {
        let s = &self.session;
        let tc = s.st.timeline()?;
        let t = self.v.fraction(Seek) * s.st.dur;
        Some(
            tc.frame(s.st.clamp(if snap { self.magnet(t) } else { t }))
                .min(self.last_frame()),
        )
    }
    fn last_frame(&self) -> u64 {
        ((self.session.st.dur * self.session.st.frame_rate()).round() as u64).saturating_sub(1)
    }
    pub fn start_marker(&mut self, a: Action, alt: bool) -> bool {
        let Some(anchor) = self.cursor_frame(false) else {
            return false;
        };
        let x = self.v.mouse.0;
        let (original, end, handle) = if let Marker(f) = a {
            let Some(n) = self.session.notes.items.iter().find(|n| n.frame == f) else {
                return false;
            };
            let Some((r, _)) = self.v.hits.iter().rev().find(|p| p.1 == a) else {
                return false;
            };
            let visible = |frame| {
                self.session.st.timeline().is_some_and(|tc| {
                    self.v
                        .ruler
                        .contains(tc.seconds(frame) / self.session.st.dur)
                })
            };
            let handle = if alt {
                Handle::End
            } else if f == n.end {
                Handle::Move
            } else if x < r.0 + 7.min(r.2 / 3) && visible(f) {
                Handle::Start
            } else if x >= r.0 + r.2 - 7.min(r.2 / 3) && visible(n.end) {
                Handle::End
            } else {
                Handle::Move
            };
            (Some(f), n.end, handle)
        } else if alt {
            (None, anchor, Handle::New)
        } else {
            self.v.review.selected = None;
            return false;
        };
        self.pan.deselect();
        self.v.review.selected = original;
        self.v.review.drag = Some(Drag {
            original,
            end,
            handle,
            anchor,
            x,
            span: (anchor, anchor),
            moved: false,
            generation: self.session.generation,
        });
        true
    }
    pub fn move_marker(&mut self, snap: bool) {
        let last = self.last_frame();
        if let Some(f) = self.cursor_frame(snap)
            && let Some(d) = self.v.review.drag.as_mut()
        {
            d.moved |= (d.x - self.v.mouse.0).abs() >= 3;
            if d.moved {
                d.update(f, last)
            }
        }
    }
    pub fn end_marker(&mut self, d: Drag) {
        if d.generation != self.session.generation {
            return;
        }
        let (a, b) = d.span;
        if let Some(f) = d.original {
            if !d.moved {
                self.action(NoteAt(f));
                return;
            }
            let pad = self.v.review.padding(self.session.st.fps);
            let looping = self
                .session
                .st
                .timeline()
                .zip(self.session.st.a.zip(self.session.st.b))
                .is_some_and(|(tc, (l, r))| {
                    tc.frame(l) == f.saturating_sub(pad)
                        && tc.frame(r) == d.end.saturating_add(pad + 1).min(self.last_frame() + 1)
                });
            if let Err(e) = self.session.notes.retime(f, a, b, None) {
                self.session.notice = Some(e.to_string())
            } else {
                self.v.review.selected = Some(a);
                if looping {
                    self.action(Point(2))
                }
            }
        } else if d.moved {
            if self.session.notes.items.iter().any(|n| n.frame == a) {
                self.session.notice = Some("起点已有批注，请移至相邻帧".into());
                return;
            }
            self.begin_input(input::Field::Range(a, b))
        }
    }
    pub fn review_tick(&mut self) -> bool {
        let v = &mut self.v.review;
        let s = &mut self.session;
        if v.generation != s.generation {
            v.generation = s.generation;
            self.v.note_offset = 0;
            v.selected = None;
            v.only = false;
            v.line = 0;
            v.drag = None;
        }
        if v.only && s.st.eof {
            v.only = false;
        }
        if v.only
            && !s.st.pause
            && !s.st.seeking
            && !s.scrubbing
            && let Some(tc) = s.st.timeline()
        {
            let f = tc.frame(s.st.time());
            let pad = v.padding(s.st.fps);
            match s.notes.items.iter().find(|n| {
                n.end.saturating_add(pad.max(if n.frame == n.end {
                    (s.st.fps * 0.5) as u64
                } else {
                    0
                })) >= f
            }) {
                Some(n) if f < n.frame.saturating_sub(pad) => {
                    s.seek(tc.seconds(n.frame.saturating_sub(pad)))
                }
                None => {
                    v.only = false;
                    s.m.set("pause", &Value::Flag(true));
                }
                _ => {}
            }
        }
        if let Some(job) = &mut v.job {
            if let Some(result) = job.poll() {
                v.job = None;
                s.notice = Some(match &result {
                    Ok(_) => "视频已导出 · 点击「已导出」定位文件".into(),
                    Err(e) => e.clone(),
                });
                v.last_export = Some(result);
                return true;
            }
            return std::mem::take(&mut job.changed);
        }
        false
    }
    pub fn review_action(&mut self, op: Op) {
        let v = &mut self.v.review;
        let s = &mut self.session;
        match op {
            Op::Copy => {
                if let Some(tc) = s.st.timeline() {
                    let f = tc.frame(s.st.time());
                    let mut label = tc.relative().format(s.st.time());
                    let mut marks = Vec::new();
                    for n in s
                        .notes
                        .items
                        .iter()
                        .filter(|n| (n.frame..=n.end).contains(&f))
                    {
                        label.push_str("   ");
                        label.push_str(&n.text);
                        marks.extend(n.marks.iter().cloned());
                    }
                    v.copy = Some((s.generation, (marks, label)));
                    s.m.command(612, &["screenshot-raw", "video", "rgba"]);
                }
            }
            Op::Menu => self.show_menu(menu::exports(self)),
            Op::Choose(i, k) => {
                v.opt[i] = k;
                self.show_menu(menu::exports(self))
            }
            Op::Flag(i) => {
                v.off[i] = !v.off[i];
                self.show_menu(menu::exports(self))
            }
            Op::Locate => {
                if let Some(Ok(path)) = &v.last_export {
                    if !path.is_file() {
                        s.notice = Some("导出文件已移动或删除".into());
                    } else if !creator::reveal(path) {
                        s.notice = Some("无法打开文件夹".into());
                    }
                }
            }
            Op::Cancel => {
                if let Some(j) = &v.job {
                    j.cancel()
                }
            }
            Op::Color(f, k) => {
                if let Some(n) = s.notes.items.iter().find(|n| n.frame == f)
                    && let Err(e) = s.notes.retime(f, f, n.end, Some(k))
                {
                    s.notice = Some(e.to_string())
                }
            }
            Op::Only => {
                v.only = !v.only;
                if v.only
                    && let Some(tc) = s.st.timeline()
                    && let Some(n) = s.notes.items.first()
                {
                    let t = tc.seconds(n.frame.saturating_sub(v.padding(s.st.fps)));
                    s.m.set("ab-loop-a", &Value::Str("no".into()));
                    s.m.set("ab-loop-b", &Value::Str("no".into()));
                    s.seek(t);
                    s.m.set("pause", &Value::Flag(false));
                }
            }
            Op::Transfer => {
                v.transfer = Some((s.notes.items.clone(), s.st.fps));
                s.notice = Some("已复制批注 · 打开新版后在审片菜单粘贴".into())
            }
            Op::Apply(offset) => {
                if let Some((items, fps)) = &v.transfer {
                    let rate = if offset == i32::MIN {
                        s.st.fps / fps
                    } else {
                        1.
                    };
                    let shift = if offset == i32::MIN { 0 } else { offset };
                    let last = ((s.st.dur * s.st.frame_rate()).round() as u64).saturating_sub(1);
                    let mut next = s.notes.items.clone();
                    for n in items {
                        let mut note = n.clone();
                        let convert = |f: u64| {
                            ((f as f64 * rate).round() as u64).saturating_add_signed(shift as i64)
                        };
                        note.frame = convert(n.frame);
                        note.end = convert(n.end).min(last);
                        if note.frame <= last {
                            next.push(note)
                        }
                    }
                    next.sort_by_key(|n| n.frame);
                    s.notice = Some(if next.windows(2).any(|w| w[0].frame == w[1].frame) {
                        "起点冲突，未修改批注".into()
                    } else {
                        match s.notes.merge(next) {
                            Ok(()) => "已粘贴批注，可撤销".into(),
                            Err(e) => e.to_string(),
                        }
                    });
                }
            }
            Op::Exchange(ae) => {
                let (filter, ext) = if ae {
                    ("After Effects\0*.jsx\0", "jsx")
                } else {
                    ("Final Cut Pro XML\0*.xml\0", "xml")
                };
                if let Some(path) = input::file_dialog(self.win, true, filter, ext) {
                    s.notice = Some(match movie::exchange(s, &path, ae) {
                        Ok(()) => "已导出时间线标记".into(),
                        Err(e) => e.to_string(),
                    })
                }
            }
            Op::Video => {
                if v.job.is_some() {
                    return;
                }
                let (filter, ext) = if v.opt[0] == 3 {
                    ("ProRes MOV\0*.mov\0", "mov")
                } else {
                    ("H.264 MP4\0*.mp4\0", "mp4")
                };
                if let Some(path) = input::feedback(self.win, s, filter, ext) {
                    match movie::start(s, path, v.opt, v.off) {
                        Ok(j) => {
                            v.job = Some(j);
                            s.notice = Some("正在导出批注视频 · 点进度查看详情".into())
                        }
                        Err(e) => s.notice = Some(e.to_string()),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    proptest::proptest! {
    #[test]
    fn moving_stays_in_clip(f in 0u64..400,start in 0u64..90,len in 0u64..10){
    let mut d=Drag{original:Some(start),end:start+len,anchor:start+len/2,x:0,handle:Handle::Move,span:(0,0),moved:true,generation:0};
    d.update(f,99);
    proptest::prop_assert!(d.span.1<=99);
    proptest::prop_assert_eq!(d.span.1-d.span.0,len);
    d.handle=Handle::End;d.update(f.min(99),99);
    proptest::prop_assert_eq!(d.span,(start.min(f.min(99)),start.max(f.min(99))));
    }
    }
}
