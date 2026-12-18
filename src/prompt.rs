//! Modeless Win32 surface, modal to its owner only. Keep playback polling.
use super::*;
use crate::view::kit::{LG, SM, TEXT, XL, XXL};
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Decision {
    Clear,
    Recover(usize),
    Chart(usize),
    Photo(bool),
    Leave(Action),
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
            Leave(_) => ("有未保存的批注", "放弃修改"),
            Failure => ("PvPlayer 启动失败", "确定"),
        }
    }
}
const WIDTH: i32 = 412;
const HEIGHT: i32 = 192;
const SIZE: (i32, i32) = (WIDTH, HEIGHT);
const CLOSE: R = R(WIDTH - 42, 6, 36, 32);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Button {
    Accept,
    Cancel,
    Dismiss,
}
struct Card {
    canvas: Option<Canvas>,
    decision: Decision,
    generation: u64,
    detail: String,
    scale: f32,
    mouse: (i32, i32),
    focused: bool,
    down: Option<Button>,
}
impl Card {
    fn button(primary: bool) -> R {
        R(
            WIDTH - XL - 128 - if primary { 0 } else { 128 + SM },
            HEIGHT - LG - XXL,
            128,
            XXL,
        )
    }
    fn hit(&self) -> Option<Button> {
        if Self::button(true).hit(self.mouse) {
            Some(Button::Accept)
        } else if Self::button(false).hit(self.mouse) && self.decision != Failure {
            Some(Button::Cancel)
        } else if CLOSE.hit(self.mouse) {
            Some(Button::Dismiss)
        } else {
            None
        }
    }
    fn release(&mut self) -> Option<bool> {
        let pressed = self.down.take()?;
        (Some(pressed) == self.hit()).then_some(pressed == Button::Accept)
    }
    fn key(&mut self, code: usize, repeated: bool) -> Option<bool> {
        match code {
            27 => return Some(false),
            9 if self.decision != Failure => self.focused = !self.focused,
            37 | 39 if self.decision != Failure => self.focused = code == 39,
            13 | 32 if !repeated => return Some(self.focused),
            _ => {}
        }
        None
    }
    fn paint(&self, c: &Canvas) {
        let (title, act) = self.decision.labels();
        c.rect(R(0, 0, WIDTH, HEIGHT), c.p.floor);
        c.close_button(
            CLOSE,
            CLOSE.hit(self.mouse),
            self.down == Some(Button::Dismiss),
        );
        c.text(R(XL, XL, WIDTH - XL - 44, 32), title, -18, c.p.ink, false);
        c.paragraph(R(XL, 64, WIDTH - 2 * XL, 72), &self.detail, TEXT, c.p.dim);
        for (go, label) in [(false, "取消"), (true, act)] {
            if !go && self.decision == Failure {
                continue;
            }
            let r = Self::button(go);
            let hot = r.hit(self.mouse);
            let pressed = self.down == Some(if go { Button::Accept } else { Button::Cancel });
            let danger = go && matches!(self.decision, Clear | Leave(_));
            let fill = if danger {
                c.p.danger
            } else if go {
                c.p.accent
            } else {
                c.p.layer
            };
            if self.focused == go {
                c.round(R(r.0 - 2, r.1 - 2, r.2 + 4, r.3 + 4), 6, c.p.accent);
                c.outline(r, c.p.floor);
            } else if !go {
                c.outline(r, c.p.track);
            }
            let fill = if hot {
                view::blend(fill, c.p.ink, if pressed { 0.2 } else { 0.1 })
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
        let dpi = if owner.is_null() {
            GetDpiForSystem()
        } else {
            GetDpiForWindow(owner)
        };
        let d = skin::DialogLayout::fit(work, parent, dpi, SIZE, SIZE);
        let win = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            name.as_ptr(),
            wide(locale::tr(title).as_ref()).as_ptr(),
            WS_POPUP | WS_SYSMENU,
            d.x,
            d.y,
            d.w,
            d.h,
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
                canvas: None,
                decision,
                generation,
                detail,
                scale: d.scale,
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
                    let canvas = Canvas::reuse(c.canvas.take(), dc, (r.right, r.bottom), c.scale);
                    c.paint(&canvas);
                    canvas.present_region(dc, ps.rcPaint);
                    c.canvas = Some(canvas);
                    EndPaint(win, &ps);
                    return Some(0);
                }
                WM_DPICHANGED => {
                    let d =
                        skin::DialogLayout::moved(*(l as *const RECT), w as u16 as u32, SIZE, SIZE);
                    c.scale = d.scale;
                    SetWindowPos(
                        win,
                        null_mut(),
                        d.x,
                        d.y,
                        d.w,
                        d.h,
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
                    let old = c.hit();
                    c.mouse = (
                        (x as f32 / c.scale).floor() as i32,
                        (y as f32 / c.scale).floor() as i32,
                    );
                    if msg == WM_MOUSEMOVE {
                        TrackMouseEvent(&mut TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: win,
                            dwHoverTime: 0,
                        });
                        if old == c.hit() {
                            return Some(0);
                        }
                    }
                    if msg == WM_LBUTTONDOWN {
                        c.down = c.hit();
                        SetCapture(win);
                    }
                    if msg == WM_LBUTTONUP {
                        answer = c.release();
                        ReleaseCapture();
                    }
                }
                MOUSE_LEAVE => c.mouse = (-1, -1),
                WM_CAPTURECHANGED | WM_CANCELMODE | WM_KILLFOCUS => {
                    c.down = None;
                    c.mouse = (-1, -1);
                    if msg != WM_CAPTURECHANGED && GetCapture() == win {
                        ReleaseCapture();
                    }
                }
                WM_KEYDOWN => answer = c.key(w, l & (1 << 30) != 0),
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
        canvas: None,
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

#[cfg(test)]
mod tests {
    use super::*;
    fn card(decision: Decision) -> Card {
        Card {
            canvas: None,
            decision,
            generation: 0,
            detail: String::new(),
            scale: 1.,
            mouse: (-1, -1),
            focused: decision == Failure,
            down: None,
        }
    }
    #[test]
    fn destructive_action_requires_an_explicit_choice() {
        let mut c = card(Clear);
        assert_eq!(c.key(13, false), Some(false));
        for _ in 0..2 {
            c.key(39, false);
            assert_eq!(c.key(13, true), None);
            assert_eq!(c.key(13, false), Some(true));
        }
        c.key(37, false);
        assert_eq!(c.key(32, false), Some(false));
        c.key(9, false);
        assert_eq!(c.key(27, false), Some(false));
    }
    #[test]
    fn activation_requires_press_and_release_on_same_visible_button() {
        let mut c = card(Recover(0));
        for point in [
            CLOSE.mid(),
            Card::button(false).mid(),
            Card::button(true).mid(),
        ] {
            c.mouse = point;
            c.down = c.hit();
            c.mouse = Card::button(true).mid();
            assert_eq!(c.release(), (point == c.mouse).then_some(true));
            assert!(c.down.is_none());
        }
        c.mouse = Card::button(false).mid();
        c.down = c.hit();
        c.mouse = CLOSE.mid();
        assert_eq!(c.release(), None);
        let mut failure = card(Failure);
        failure.mouse = Card::button(false).mid();
        assert_eq!(failure.hit(), None);
        failure.key(37, false);
        assert_eq!(failure.key(13, false), Some(true));
    }
}
