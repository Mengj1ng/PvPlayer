//! Modeless Win32 surface, modal to its owner only. Keep playback polling.
use super::*;
use crate::draw::icons;
use crate::view::kit::{LG, MD, SM, TEXT, XL, XXL};
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Decision {
    Clear,
    Recover(usize),
    Chart(usize),
    Photo(bool),
    Failure,
}
use Decision::*;
impl Decision {
    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Clear => ("清空当前素材的全部批注？", "清空批注"),
            Recover(_) => ("恢复历史批注？", "恢复版本"),
            Chart(_) => ("打开色彩测试片？", "打开测试片"),
            Self::Photo(_) => ("切换图片？", "切换图片"),
            Failure => ("PvPlayer 启动失败", "关闭"),
        }
    }
}
const WIDTH: i32 = 412;
const HEIGHT: i32 = 192;
struct Card {
    decision: Decision,
    generation: u64,
    detail: String,
    scale: f32,
    mouse: (i32, i32),
    focused: bool,
    down: Option<bool>,
}
impl Card {
    fn button(primary: bool) -> R {
        R(
            WIDTH - XL - 112 - if primary { 0 } else { 112 + SM },
            HEIGHT - LG - XXL,
            112,
            XXL,
        )
    }
    fn hit(&self) -> Option<bool> {
        if Self::button(true).hit(self.mouse) {
            Some(true)
        } else if Self::button(false).hit(self.mouse) && self.decision != Failure
            || R(WIDTH - 40, 4, 36, 36).hit(self.mouse)
        {
            Some(false)
        } else {
            None
        }
    }
    fn paint(&self, c: &Canvas) {
        let (title, act) = self.decision.labels();
        c.rect(R(0, 0, WIDTH, HEIGHT), c.p.floor);
        let close = R(WIDTH - 40, 4, 36, 36);
        if close.hit(self.mouse) {
            c.round(close, 5, c.p.hot);
        }
        c.glyph(icons::CLOSE, WIDTH - 22, 22, MD, c.p.dim);
        c.text(R(XL, XL, WIDTH - XL - 44, 32), title, -18, c.p.ink, false);
        c.paragraph(R(XL, 64, WIDTH - 2 * XL, 72), &self.detail, TEXT, c.p.dim);
        for (go, label) in [(false, "取消"), (true, act)] {
            if !go && self.decision == Failure {
                continue;
            }
            let r = Self::button(go);
            let hot = r.hit(self.mouse);
            let danger = go && self.decision == Clear;
            let fill = if danger {
                c.p.danger
            } else if go {
                c.p.accent
            } else {
                c.p.layer
            };
            if self.focused == go {
                c.round(R(r.0 - 2, r.1 - 2, r.2 + 4, r.3 + 4), 8, c.p.accent);
                c.round(R(r.0 - 1, r.1 - 1, r.2 + 2, r.3 + 2), 7, c.p.floor);
            }
            let fill = if hot {
                view::blend(fill, c.p.ink, if self.down == Some(go) { 0.2 } else { 0.1 })
            } else {
                fill
            };
            c.round(r, 6, fill);
            c.text(r, label, -TEXT, if go { c.p.on } else { c.p.ink }, true);
        }
    }
}
thread_local! {static CARD:RefCell<Option<Card>>=const{RefCell::new(None)};}
pub(super) fn open(owner: HWND, generation: u64, decision: Decision, detail: String) -> bool {
    if CARD.with(|c| c.borrow().is_some()) {
        return false;
    }
    let (title, _) = decision.labels();
    unsafe {
        let name = wide("PvPlayer.Decision");
        let module = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: name.as_ptr(),
            ..Default::default()
        });
        let work = monitor(owner).rcWork;
        let mut parent = work;
        if !owner.is_null() {
            GetWindowRect(owner, &mut parent);
        }
        let scale = (if owner.is_null() {
            GetDpiForSystem()
        } else {
            GetDpiForWindow(owner)
        }) as f32
            / 96.;
        let w = (WIDTH as f32 * scale).round() as i32;
        let h = (HEIGHT as f32 * scale).round() as i32;
        let x = ((parent.left + parent.right - w) / 2)
            .clamp(work.left, (work.right - w).max(work.left));
        let y =
            ((parent.top + parent.bottom - h) / 2).clamp(work.top, (work.bottom - h).max(work.top));
        let win = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            name.as_ptr(),
            wide(locale::tr(title).as_ref()).as_ptr(),
            WS_POPUP | WS_SYSMENU,
            x,
            y,
            w,
            h,
            owner,
            null_mut(),
            module,
            null(),
        );
        if win.is_null() {
            return false;
        }
        CARD.with(|c| {
            c.replace(Some(Card {
                decision,
                generation,
                detail,
                scale,
                mouse: (-1, -1),
                focused: decision == Failure,
                down: None,
            }))
        });
        skin::frame(win, false);
        if !owner.is_null() {
            EnableWindow(owner, 0);
        }
        ShowWindow(win, SW_SHOW);
        SetFocus(win);
        if owner.is_null() {
            let mut msg = MSG::default();
            while IsWindow(win) != 0 && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        true
    }
}
unsafe extern "system" fn proc(win: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        if let Some(v) = frame_message(win, msg, w) {
            return v;
        }
        if msg == WM_ERASEBKGND {
            return 1;
        }
        if msg == WM_DESTROY {
            CARD.with(|c| c.take());
            return 0;
        }
        let mut answer = None;
        let handled = CARD.with(|cell| {
            let mut state = cell.try_borrow_mut().ok()?;
            let c = state.as_mut()?;
            match msg {
                WM_CLOSE => answer = Some(false),
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let dc = BeginPaint(win, &mut ps);
                    let mut r = RECT::default();
                    GetClientRect(win, &mut r);
                    let canvas = Canvas::new(dc, (r.right, r.bottom), c.scale);
                    c.paint(&canvas);
                    canvas.present(dc);
                    drop(canvas);
                    EndPaint(win, &ps);
                    return Some(0);
                }
                WM_DPICHANGED => {
                    c.scale = (w as u16) as f32 / 96.;
                    let r = *(l as *const RECT);
                    SetWindowPos(
                        win,
                        null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                WM_NCHITTEST => {
                    let (x, y) = xy(l);
                    let mut p = POINT { x, y };
                    ScreenToClient(win, &mut p);
                    return Some(if (p.y as f32) < 40. * c.scale
                        && (p.x as f32) < (WIDTH - 44) as f32 * c.scale
                    {
                        HTCAPTION
                    } else {
                        HTCLIENT
                    } as isize);
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                    let (x, y) = xy(l);
                    c.mouse = ((x as f32 / c.scale) as i32, (y as f32 / c.scale) as i32);
                    if msg == WM_LBUTTONDOWN {
                        c.down = c.hit();
                        SetCapture(win);
                    }
                    if msg == WM_LBUTTONUP {
                        let old = c.down.take();
                        ReleaseCapture();
                        if old == c.hit() {
                            answer = old;
                        }
                    }
                }
                WM_CAPTURECHANGED | WM_CANCELMODE => c.down = None,
                WM_KEYDOWN => match w {
                    27 => answer = Some(false),
                    9 | 37 | 39 if c.decision != Failure => c.focused = !c.focused,
                    13 | 32 if l & (1 << 30) == 0 => answer = Some(c.focused),
                    _ => {}
                },
                _ => return None,
            }
            InvalidateRect(win, null(), 0);
            Some(0)
        });
        if let Some(go) = answer {
            let data = CARD.with(|c| c.take());
            let owner = GetWindow(win, GW_OWNER);
            if !owner.is_null() {
                EnableWindow(owner, 1);
            }
            DestroyWindow(win);
            if !owner.is_null() {
                SetForegroundWindow(owner);
                SetFocus(owner);
                if go && let Some(data) = data {
                    APP.with(|cell| {
                        if let Ok(mut app) = cell.try_borrow_mut()
                            && let Some(a) = app.as_mut()
                            && a.session.generation == data.generation
                        {
                            a.confirmed(data.decision);
                        }
                    });
                }
            }
            return 0;
        }
        handled.unwrap_or_else(|| DefWindowProcW(win, msg, w, l))
    }
}

#[cfg(test)]
pub fn snapshot(dc: HDC, path: PathBuf) {
    let c = Canvas::new(dc, (WIDTH, HEIGHT), 1.);
    let card = Card {
        decision: Clear,
        generation: 1,
        detail: "批注  3      标记  7\n可按 Ctrl+Z 撤销。原视频不会改变。".into(),
        scale: 1.,
        mouse: (-1, -1),
        focused: false,
        down: None,
    };
    card.paint(&c);
    c.save_frame(path.join("confirm-412x192.bgr"));
}
