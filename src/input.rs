use super::*;
use windows_sys::Win32::UI::Controls::EM_SETSEL;
use windows_sys::Win32::UI::Input::Ime::{
    GCS_COMPSTR, ImmAssociateContextEx, ImmGetCompositionStringW, ImmGetContext, ImmGetVirtualKey,
    ImmReleaseContext,
};
pub enum Field {
    Note(u64),
    Label(u64, ink::Pos, usize),
    Reply(u64),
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
}
impl Drop for Input {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.hwnd);
            DeleteObject(self.font);
        }
    }
}
pub fn choose(win: HWND, export: bool) -> Option<PathBuf> {
    if export {
        file_dialog(win, true, "UTF-8 CSV\0*.csv\0", "csv")
    } else {
        file_dialog(win, false, "Adobe CUBE LUT\0*.cube\0", "cube")
    }
}
pub fn file_dialog(win: HWND, export: bool, spec: &str, suffix: &str) -> Option<PathBuf> {
    unsafe {
        let filter = wide(spec);
        let ext = wide(suffix);
        let mut buf = vec![0u16; 32768];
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
        Ok(()) => "本次审片已标记 · 可导出 CSV".into(),
        Err(e) => format!("批注仅保留在内存 · {e}"),
    }
}
impl App {
    pub fn begin_input(&mut self, field: Field) {
        if !self.session.ready {
            return;
        }
        if !matches!(field, Field::Search) {
            self.session.m.set("pause", &Value::Flag(true));
        }
        self.v.hidden = false;
        let (text, caption) = match field {
            Field::Label(frame, ..) => (
                String::new(),
                format!("画面文字 #{frame}    Enter 确认    Esc 取消"),
            ),
            Field::Reply(frame) => (
                String::new(),
                format!("跟进 #{frame}    Enter 确认    Esc 取消"),
            ),
            Field::Note(frame) | Field::Range(frame, _) | Field::Boxed(frame, _) => (
                self.session
                    .notes
                    .items
                    .iter()
                    .find(|n| n.frame == frame)
                    .map(|n| n.summary().to_owned())
                    .unwrap_or_default(),
                if let Field::Boxed(_, _) = field {
                    format!("区域批注 #{frame}    Enter 保存    Esc 取消")
                } else if let Field::Range(_, end) = field {
                    format!("区间 #{frame} – #{end}    Enter 保存    Esc 取消")
                } else {
                    format!("帧 #{frame} 批注    Enter 保存    Esc 取消    清空后保存可删除")
                },
            ),
            Field::Search => (
                self.v.query.clone(),
                "播放列表搜索   名称 / 4K / 60fps / hevc   ·   留空清除".into(),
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
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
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
                -(16. * self.v.scale) as i32,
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
            SendMessageW(ctrl, WM_SETFONT, font as usize, 1);
            if matches!(field, Field::Label(..)) {
                SendMessageW(ctrl, windows_sys::Win32::UI::Controls::EM_LIMITTEXT, 120, 0);
            }
            SendMessageW(ctrl, EM_SETSEL, 0, -1);
            self.v.input = Some((caption, matches!(field, Field::Label(..))));
            self.input = Some(Input {
                hwnd: ctrl,
                font,
                field,
                generation: self.session.generation,
            });

            self.layout_input();
            SetFocus(ctrl);
        }
        self.refresh();
    }
    pub fn layout_input(&self) {
        if let Some(input) = &self.input {
            let f = |n: i32| (n as f32 * self.v.scale).round() as i32;
            let (x, y, w) = if let Field::Label(_, point, _) = input.field {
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
                    f(28),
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
        if commit && self.session.generation == input.generation {
            let mut buf = [0u16; 4096];
            let n = unsafe { GetWindowTextW(input.hwnd, buf.as_mut_ptr(), buf.len() as i32) };
            let text = String::from_utf16_lossy(&buf[..n as usize]);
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
                Field::Reply(frame) => annotation_result(
                    self.session.notes.reply(frame, &text),
                    self.session.notes.remember,
                ),
                Field::Search => {
                    self.filter_queue(text);
                    "已更新列表筛选".into()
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
                Field::Note(frame) | Field::Range(frame, _) | Field::Boxed(frame, _) => {
                    let result = match input.field {
                        Field::Boxed(_, region) => self.session.notes.mark(frame, region, &text),
                        Field::Range(_, end) => self.session.notes.range(frame, end, &text),
                        _ => self.session.notes.update(frame, &text),
                    };
                    match result {
                        Err(e) => format!("批注仅保留在内存 · {e}"),
                        Ok(())
                            if text.trim().is_empty()
                                && !matches!(input.field, Field::Boxed(..)) =>
                        {
                            "已删除该帧批注".into()
                        }
                        Ok(()) if !self.session.notes.remember => {
                            "本次审片已标记 · 可导出 CSV".into()
                        }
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
