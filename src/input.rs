use super::*;
use windows_sys::Win32::UI::Controls::EM_SETSEL;
use windows_sys::Win32::UI::Input::Ime::{
    GCS_COMPSTR, ImmAssociateContextEx, ImmGetCompositionStringW, ImmGetContext, ImmGetVirtualKey,
    ImmReleaseContext,
};
pub enum Field {
    Backdrop,
    Tag(usize),
    Note(u64),
    Label(u64, ink::Pos, usize),
    Range(u64, u64),
    Boxed(u64, notes::Region),
    Offset,
    Search,
}
pub struct Input {
    pub hwnd: HWND,
    font: HFONT,
    pub field: Field,
    pub generation: u64,
    prior_filter: String,
    pending_filter: Option<(String, Instant)>,
}
impl Input {
    fn value(&self) -> String {
        let mut buf = [0u16; 4096];
        let n = unsafe { GetWindowTextW(self.hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n as usize])
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
            DeleteObject(self.font);
        }
    }
}
pub fn file_dialog(win: HWND, export: bool, spec: &str, suffix: &str) -> Option<PathBuf> {
    dialog(win, export, spec, suffix, None)
}
fn feedback_name(src: &std::path::Path, day: &str, suffix: &str) -> PathBuf {
    let base = src.file_stem().unwrap_or_default().to_string_lossy();
    let mut stem = String::new();
    for ch in base.chars() {
        if stem.encode_utf16().count() >= 218 {
            break;
        }
        stem.push(ch)
    }
    for v in 1..=9999 {
        let dest = src.with_file_name(format!("{stem}_{day}_反馈V{v}.{suffix}"));
        if !dest.exists() || v == 9999 {
            return dest;
        }
    }
    unreachable!()
}
pub fn feedback(win: HWND, s: &Session, spec: &str, suffix: &str) -> Option<PathBuf> {
    let mut now = SYSTEMTIME::default();
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now) };
    let day = format!("{:04}{:02}{:02}", now.wYear, now.wMonth, now.wDay);
    let path = feedback_name(s.queue.current()?, &day, suffix);
    dialog(win, true, spec, suffix, Some(path))
}
fn dialog(
    win: HWND,
    export: bool,
    spec: &str,
    suffix: &str,
    initial: Option<PathBuf>,
) -> Option<PathBuf> {
    unsafe {
        let filter = wide(spec);
        let ext = wide(suffix);
        let mut buf = vec![0u16; 32768];
        if let Some(path) = initial {
            let name = wide(path.as_os_str());
            if name.len() < buf.len() {
                buf[..name.len()].copy_from_slice(&name);
            }
        }
        let mut ofn = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: win,
            lpstrFilter: filter.as_ptr(),
            lpstrDefExt: ext.as_ptr(),
            nFilterIndex: 1,
            lpstrFile: buf.as_mut_ptr(),
            nMaxFile: buf.len() as u32,
            Flags: OFN_NOCHANGEDIR
                | OFN_PATHMUSTEXIST
                | OFN_EXPLORER
                | if export {
                    OFN_OVERWRITEPROMPT
                } else {
                    OFN_FILEMUSTEXIST
                },
            ..Default::default()
        };
        if (if export {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        }) == 0
        {
            return None;
        }
        let n = buf.iter().position(|&x| x == 0)?;
        Some(PathBuf::from(OsString::from_wide(&buf[..n])))
    }
}
fn annotation_result(result: std::io::Result<()>, remember: bool) -> String {
    match result {
        Ok(()) if remember => "批注已保存".into(),
        Ok(()) => "已添加批注".into(),
        Err(e) => format!("批注仅保留在内存 · {e}"),
    }
}
impl App {
    pub fn begin_input(&mut self, field: Field) {
        let search = matches!(field, Field::Search);
        if !self.session.ready && !(search && !self.session.queue.is_empty()) {
            return;
        }
        if !search {
            self.session.m.set("pause", &Value::Flag(true));
        }
        let note = match field {
            Field::Note(f) | Field::Boxed(f, _) | Field::Range(f, _) => Some(f),
            _ => None,
        };
        if note.is_some() || search {
            self.select_panel(if search { Panel::Queue } else { Panel::Notes });
            self.layout();
            self.hide_preview();
        } else {
            self.v.hidden = false;
        }
        let (text, caption) = match field {
            Field::Label(frame, ..) => (
                String::new(),
                format!("画面文字 #{frame}    Enter 确认    Esc 取消"),
            ),
            Field::Note(frame) | Field::Range(frame, _) | Field::Boxed(frame, _) => (
                self.session
                    .notes
                    .items
                    .iter()
                    .find(|n| n.frame == frame)
                    .map(|n| n.summary().to_owned())
                    .unwrap_or_default(),
                String::new(),
            ),
            Field::Search => (self.v.query.clone(), String::new()),
            Field::Tag(i) => (
                self.creator
                    .refs
                    .get(i)
                    .map(|e| e.label.clone())
                    .unwrap_or_default(),
                "参考名称与标签    Enter 确定    Esc 取消".into(),
            ),
            Field::Backdrop => (
                "#808080".into(),
                "透明底色 · 输入 #RRGGBB    Enter 确定    Esc 取消".into(),
            ),
            Field::Offset => (
                self.compare
                    .as_ref()
                    .map_or("0".into(), |b| b.offset.to_string()),
                "B 偏移帧数    正数提前读取 B    Enter 确定    Esc 取消".to_string(),
            ),
        };
        unsafe {
            let ctrl = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                null(),
                WS_CHILD
                    | if note.is_some() {
                        (ES_MULTILINE | ES_AUTOVSCROLL) as u32
                    } else {
                        ES_AUTOHSCROLL as u32
                    },
                0,
                0,
                1,
                1,
                self.win,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            if ctrl.is_null() {
                self.session.notice = Some("无法创建输入框".into());
                return;
            }
            let font = CreateFontW(
                -((if search {
                    13.
                } else if note.is_some() {
                    14.
                } else {
                    16.
                }) * self.v.scale)
                    .round() as i32,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide("Microsoft YaHei UI").as_ptr(),
            );
            SendMessageW(ctrl, WM_SETFONT, font as usize, 0);
            SendMessageW(
                ctrl,
                windows_sys::Win32::UI::Controls::EM_LIMITTEXT,
                4095,
                0,
            );
            if matches!(field, Field::Label(..)) {
                SendMessageW(ctrl, windows_sys::Win32::UI::Controls::EM_LIMITTEXT, 120, 0);
            }
            self.v.edit_note = note;
            if let Some(f) = note {
                self.v.anchor_editor(f);
                self.v.fit_editor(1);
            }
            self.v.search_active = search;
            self.v.input =
                (note.is_none() && !search).then_some((caption, matches!(field, Field::Label(..))));
            self.input = Some(Input {
                hwnd: ctrl,
                font,
                field,
                generation: self.session.generation,
                prior_filter: self.v.query.clone(),
                pending_filter: None,
            });

            self.layout_input();
            // Initialise the edit buffer at its real width, not in a 1x1 control.
            SetWindowTextW(ctrl, wide(&text).as_ptr());
            self.fit_note_input();
            ShowWindow(ctrl, SW_SHOW);
            SetFocus(ctrl);
            let end = GetWindowTextLengthW(ctrl) as usize;
            SendMessageW(
                ctrl,
                EM_SETSEL,
                if note.is_some() { end } else { 0 },
                end as isize,
            );
            SendMessageW(ctrl, windows_sys::Win32::UI::Controls::EM_SCROLLCARET, 0, 0);
            InvalidateRect(ctrl, null(), 0);
        }
        self.refresh();
    }
    pub fn fit_note_input(&mut self) -> bool {
        if self.v.edit_note.is_some()
            && let Some(input) = &self.input
        {
            let lines = unsafe {
                SendMessageW(
                    input.hwnd,
                    windows_sys::Win32::UI::Controls::EM_GETLINECOUNT,
                    0,
                    0,
                )
            } as i32;
            if self.v.fit_editor(lines) {
                self.layout_input();
                return true;
            }
        }
        false
    }
    pub fn live_filter(&mut self) -> bool {
        let Some(input) = self
            .input
            .as_mut()
            .filter(|i| matches!(i.field, Field::Search))
        else {
            return false;
        };
        if input.generation != self.session.generation || composing(input.hwnd) {
            input.pending_filter = None;
            return false;
        }
        let text = input.value();
        if text.trim().to_lowercase() == self.v.query {
            input.pending_filter = None;
            return false;
        }
        if !text.is_empty() {
            match &input.pending_filter {
                Some((pending, at)) if pending == &text => {
                    if at.elapsed() < Duration::from_millis(120) {
                        return false;
                    }
                }
                _ => {
                    input.pending_filter = Some((text, Instant::now()));
                    return false;
                }
            }
        }
        input.pending_filter = None;
        self.filter_queue(text);
        true
    }
    pub fn layout_input(&self) {
        if let Some(input) = &self.input {
            let f = |n: i32| (n as f32 * self.v.scale).round() as i32;
            let (x, y, w) = if matches!(input.field, Field::Search) {
                let R(x, y, w, _) = self.v.search_box();
                (x + 10, y + 5, (w - 20).max(1))
            } else if let Some(R(x, y, w, _)) = self.v.editor_box(&self.session) {
                (x, y, w)
            } else if let Field::Label(_, point, _) = input.field {
                let R(x, y, w, h) = self.v.viewport();
                let (spans, pan) = self.image_transform();
                let pos = |i: usize| {
                    (spans[i] * (pan[i] + point[i] as f64 / 10000. - 0.5)).round() as i32
                };
                let width = (w - 16).clamp(64, 320);
                (
                    (x + w / 2 + pos(0)).clamp(x, (x + w - width).max(x)),
                    (y + h / 2 + pos(1)).clamp(y, (y + h - 30).max(y)),
                    width,
                )
            } else {
                (32, self.v.h - 48, self.v.w - 64)
            };
            unsafe {
                SetWindowPos(
                    input.hwnd,
                    HWND_TOP,
                    f(x),
                    f(y),
                    f(w),
                    f(if self.v.search_active {
                        20
                    } else if let Some(r) = self.v.editor_box(&self.session) {
                        r.3
                    } else {
                        28
                    }),
                    SWP_NOACTIVATE,
                );
            }
        }
    }
    pub fn end_input(&mut self, commit: bool) {
        let Some(input) = self.input.take() else {
            return;
        };
        self.v.input = None;
        self.v.edit_note = None;
        self.v.search_active = false;
        if matches!(input.field, Field::Search) && self.session.generation == input.generation {
            let query = if commit {
                input.value()
            } else {
                input.prior_filter.clone()
            };
            if query.trim().to_lowercase() != self.v.query {
                self.filter_queue(query);
            }
        }
        if commit
            && self.session.generation == input.generation
            && !matches!(input.field, Field::Search)
        {
            let text = input.value();
            self.session.notice = Some(match input.field {
                Field::Label(frame, p, ink) => {
                    let mut m = ink::Mark::new(ink::Tool::Text, ink, p);
                    m.text = ink::clean(&text);
                    if m.text.is_empty() {
                        "已取消".into()
                    } else {
                        annotation_result(
                            self.session.notes.annotate(frame, m, ""),
                            self.session.notes.remember,
                        )
                    }
                }
                Field::Search => unreachable!(),
                Field::Tag(i) => {
                    if !text.trim().is_empty()
                        && let Some(e) = self.creator.refs.get_mut(i)
                    {
                        e.label = text
                            .trim()
                            .replace(['\r', '\n', '\t'], " ")
                            .chars()
                            .take(80)
                            .collect();
                        match self.creator.persist() {
                            Ok(()) => "已更新收藏".into(),
                            Err(e) => e.to_string(),
                        }
                    } else {
                        "未更改".into()
                    }
                }
                Field::Backdrop => {
                    let t = text.trim().trim_start_matches('#');
                    if t.len() == 6
                        && t.bytes().all(|v| v.is_ascii_hexdigit())
                        && let Ok(n) = u32::from_str_radix(t, 16)
                    {
                        self.creator_background(n);
                        format!("透明底色 · #{n:06X}")
                    } else {
                        "请输入六位十六进制颜色".into()
                    }
                }
                // Dismissing the editor without typing must not erase a drawing-only
                // note, create a synthetic caption, or discard its redo stack.
                Field::Note(frame)
                    if self
                        .session
                        .notes
                        .items
                        .iter()
                        .any(|n| n.frame == frame && n.summary() == text) =>
                {
                    "未更改".into()
                }
                Field::Note(_) | Field::Range(_, _) if text.trim().is_empty() => "已取消".into(),
                Field::Note(frame) | Field::Range(frame, _) | Field::Boxed(frame, _) => {
                    let result = match input.field {
                        Field::Boxed(_, region) => self.session.notes.mark(frame, region, &text),
                        Field::Range(_, end) => self.session.notes.range(frame, end, &text),
                        _ => self.session.notes.update(frame, &text),
                    };
                    match result {
                        Err(e) => format!("批注仅保留在内存 · {e}"),
                        Ok(()) if !self.session.notes.remember => "已添加批注".into(),
                        Ok(()) => "批注已保存".into(),
                    }
                }
                Field::Offset => {
                    if let Some(b) = &mut self.compare
                        && let Ok(n) = text.trim().parse::<i32>()
                    {
                        b.offset = n;
                        format!("B 偏移 {n:+} 帧")
                    } else {
                        "请输入整数帧数".into()
                    }
                }
            });
        }
        drop(input);
        unsafe {
            SetFocus(self.win);
        }
        self.refresh();
    }
}

// Only the playback surface owns shortcut keys. Native EDIT windows keep
// their default input context and must finish composition before Enter/Esc.
pub fn playback_keys(hwnd: HWND) {
    unsafe {
        ImmAssociateContextEx(hwnd, null_mut(), 0);
    }
}
pub fn translate_playback(msg: &mut MSG, hwnd: HWND) {
    if msg.hwnd == hwnd && msg.message == WM_KEYDOWN && msg.wParam == 0xe5 {
        let vk = unsafe { ImmGetVirtualKey(hwnd) };
        if (1..=254).contains(&vk) {
            msg.wParam = vk as usize;
        }
    }
}
fn composing(hwnd: HWND) -> bool {
    unsafe {
        let ctx = ImmGetContext(hwnd);
        if ctx.is_null() {
            return false;
        }
        let active = ImmGetCompositionStringW(ctx, GCS_COMPSTR, null_mut(), 0) > 0;
        ImmReleaseContext(hwnd, ctx);
        active
    }
}
pub fn key(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN || !matches!(msg.wParam, 13 | 27) {
        return false;
    }
    APP.with(|cell| {
        let mut app = cell.borrow_mut();
        if let Some(a) = app.as_mut()
            && a.input.as_ref().is_some_and(|x| x.hwnd == msg.hwnd)
            && !composing(msg.hwnd)
        {
            a.end_input(msg.wParam == 13);
            true
        } else {
            false
        }
    })
}
pub unsafe fn colors(dc: HDC) -> isize {
    let p = skin::current();
    let rgb = |c: u32| (c & 255) << 16 | (c & 0xff00) | (c >> 16);
    unsafe {
        SetBkColor(dc, rgb(p.layer));
        SetTextColor(dc, rgb(p.ink));
        SetDCBrushColor(dc, rgb(p.layer));
        GetStockObject(DC_BRUSH) as isize
    }
}

#[test]
fn feedback_names_do_not_collide() {
    let dir = std::env::temp_dir().join(format!("pv-name-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("项目.定稿.mp4");
    let first = feedback_name(&source, "20261217", "html");
    assert_eq!(first, dir.join("项目.定稿_20261217_反馈V1.html"));
    std::fs::File::create_new(&first).unwrap();
    assert_eq!(
        feedback_name(&source, "20261217", "html"),
        dir.join("项目.定稿_20261217_反馈V2.html")
    );
    assert_eq!(
        feedback_name(&source, "20261217", "mp4"),
        dir.join("项目.定稿_20261217_反馈V1.mp4")
    );
    std::fs::remove_file(first).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
