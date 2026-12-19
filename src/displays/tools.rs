//! Owned tool windows. The video host, its clipping region and the playback
//! timeline never participate in their layout. All placement uses desktop pixels.
use super::*;
use crate::view::kit::{CAPTION, LG, MD, SM, TEXT, XL, XS, XXL};

pub(crate) const HEADER: i32 = XXL + MD;
pub(super) const ACTIONS: i32 = 3 * (XXL + XS) + 2 * XXL + SM;
pub(super) const MIN_WIDTH: i32 = 368;
pub(super) const MIN_HEIGHT: i32 = 308;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Tool {
    Scopes,
    Audio,
}
impl Tool {
    fn title(self) -> &'static str {
        match self {
            Self::Scopes => "色彩监看",
            Self::Audio => "响度与频谱",
        }
    }
    fn action(self) -> Action {
        match self {
            Self::Scopes => Scopes,
            Self::Audio => AudioDock,
        }
    }
}

#[derive(Default)]
pub(crate) struct Auxiliary {
    pub(crate) hwnd: HWND,
    pub(crate) open: bool,
    free: bool,
    pub(crate) view: View,
    pressed: Action,
    fade: reveal::Fade,
}
impl Auxiliary {
    pub(crate) fn floating(&self) -> bool {
        self.open && self.free
    }
    fn attached(&self) -> bool {
        self.open && !self.free
    }
    pub(crate) fn running(&self) -> bool {
        self.open && unsafe { IsIconic(self.hwnd) == 0 }
    }
    pub(crate) fn redraw(&self) {
        if self.running() {
            unsafe {
                InvalidateRect(self.hwnd, null(), 0);
            }
        }
    }
    fn restyle(&self, kind: Tool) {
        if self.hwnd.is_null() {
            return;
        }
        skin::frame(self.hwnd, false);
        let title = format!("PvPlayer  ·  {}", locale::tr(kind.title()));
        unsafe {
            SetWindowTextW(self.hwnd, wide(title).as_ptr());
        }
        self.redraw();
    }
    fn measure(&mut self, size: (i32, i32), scale: f32) {
        let v = &mut self.view;
        v.scale = scale;
        v.w = (size.0 as f32 / scale).ceil() as i32;
        v.h = (size.1 as f32 / scale).ceil() as i32;
        v.maximized = unsafe { IsZoomed(self.hwnd) != 0 };
    }
    fn place(&mut self, R(x, y, w, h): R, visible: bool) {
        unsafe {
            let win = self.hwnd;
            let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER;
            SetWindowPos(
                win,
                null_mut(),
                x,
                y,
                w,
                h,
                flags | if visible { SWP_SHOWWINDOW } else { 0 },
            );
            let mut rect = RECT::default();
            GetClientRect(win, &mut rect);
            self.measure(
                (rect.right, rect.bottom),
                GetDpiForWindow(win).max(96) as f32 / 96.,
            );
            self.view.hits.clear();
            self.redraw();
        }
    }
    fn header(&mut self, kind: Tool, c: &Canvas) {
        let v = &mut self.view;
        let w = v.w;
        let mid = HEADER / 2;
        v.hits.clear();
        v.reveal = 1.;
        c.rect(R(0, 0, w, HEADER), c.p.bar);
        c.logo(mid, mid, XL - 2);
        c.text(
            R(HEADER, 0, w - ACTIONS - HEADER, HEADER),
            kind.title(),
            -TEXT,
            c.p.ink,
            false,
        );
        let r = R(w - ACTIONS, SM, 2 * XXL - XS, HEADER - 2 * SM);
        let color = v.button(c, r, ToggleDock, false);
        c.text(
            r,
            if self.free { "停靠" } else { "独立" },
            CAPTION,
            color,
            true,
        );
        for (i, (act, glyph)) in [
            (Close, draw::icons::CLOSE),
            (
                Max,
                if v.maximized {
                    draw::icons::COPY
                } else {
                    draw::icons::BORDER
                },
            ),
            (Min, draw::icons::MINUS),
        ]
        .into_iter()
        .enumerate()
        {
            let x = w - XL - i as i32 * (XXL + XS);
            let col = v.button(c, R(x - LG, mid - LG, XXL, XXL), act, false);
            c.glyph(glyph, x, mid, TEXT, col);
        }
    }
}
impl Displays {
    pub(super) fn kind(&self, win: HWND) -> Option<Tool> {
        if win == self.scopes.hwnd {
            Some(Tool::Scopes)
        } else if win == self.audio.hwnd {
            Some(Tool::Audio)
        } else {
            None
        }
    }
    pub(crate) fn animate_tools(&mut self, motion: bool) -> bool {
        let scopes = self.scopes.fade.step(self.scopes.hwnd, motion);
        let audio = self.audio.fade.step(self.audio.hwnd, motion);
        scopes || audio
    }
    fn tool(&mut self, kind: Tool) -> &mut Auxiliary {
        match kind {
            Tool::Audio => &mut self.audio,
            Tool::Scopes => &mut self.scopes,
        }
    }
    pub(crate) fn restyle(&self) {
        self.audio.restyle(Tool::Audio);
        self.scopes.restyle(Tool::Scopes);
    }
    pub(crate) fn last_action(&self) -> Action {
        if self.audio.open && (!self.scopes.open || self.last_tool == Some(Tool::Audio)) {
            AudioDock
        } else {
            Scopes
        }
    }
}

fn bounds(r: RECT) -> R {
    R(r.left, r.top, r.right - r.left, r.bottom - r.top)
}
fn window_bounds(hwnd: HWND) -> R {
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut r);
    }
    bounds(r)
}
#[derive(Clone, Copy)]
struct ScreenArea {
    work: R,
    dpi: i32,
}
impl ScreenArea {
    fn px(self, n: i32) -> i32 {
        (n * self.dpi + 48) / 96
    }
}
fn screens(win: HWND) -> Vec<ScreenArea> {
    unsafe extern "system" fn collect(id: HMONITOR, _: HDC, _: *mut RECT, data: isize) -> i32 {
        unsafe {
            let screens = &mut *(data as *mut Vec<ScreenArea>);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(id, &mut info) != 0 {
                let mut x = 96;
                let mut y = 96;
                GetDpiForMonitor(id, MDT_EFFECTIVE_DPI, &mut x, &mut y);
                screens.push(ScreenArea {
                    work: bounds(info.rcWork),
                    dpi: x.max(96) as i32,
                });
            }
        }
        1
    }
    let mut areas = vec![ScreenArea {
        work: bounds(monitor(win).rcWork),
        dpi: unsafe { GetDpiForWindow(win) }.max(96) as i32,
    }];
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(collect), (&raw mut areas) as isize);
    }
    areas
}

#[derive(Debug)]
struct Placement {
    shift: i32,
    scopes: Option<R>,
    audio: Option<R>,
}
fn placement(
    owner: R,
    screens: &[ScreenArea],
    scopes: bool,
    audio: bool,
    allow_shift: bool,
) -> Placement {
    let R(x, y, w, h) = owner;
    let right = x + w;
    // Prefer the existing right margin, then a second display to the right.
    let screen = screens
        .iter()
        .copied()
        .filter(|s| {
            let R(l, t, sw, sh) = s.work;
            t < y + h && t + sh > y && l + sw - right.max(l) >= s.px(MIN_WIDTH + XS)
        })
        .min_by_key(|s| (s.work.0 - right).max(0))
        .unwrap_or(screens[0]);
    let R(l, t, sw, sh) = screen.work;
    let px = |n| screen.px(n);
    let gap = px(XS);
    let min_width = px(MIN_WIDTH).min(sw);
    let ideal = px(if scopes { 576 } else { 392 });
    let start = (right + gap).max(l);
    let available = l + sw - start;
    // A normal window may translate horizontally once, never resize. A pinned
    // maximized/fullscreen or oversized owner stays put, with a draggable overlay.
    let shift = if allow_shift
        && available < min_width
        && x >= l
        && right <= l + sw
        && sw >= w + gap + min_width
    {
        (ideal - available).min(x - l)
    } else {
        0
    };
    let width = if available + shift >= min_width {
        (available + shift).min(ideal)
    } else {
        min_width
    };
    let left = (start - shift).clamp(l, l + sw - width);
    let height = h.max(px(if scopes && audio { 816 } else { 480 })).min(sh);
    let top = y.clamp(t, t + sh - height);
    let mut plan = Placement {
        shift,
        scopes: None,
        audio: None,
    };
    let whole = R(left, top, width, height);
    if scopes && audio {
        let split = (height - gap).max(2);
        let meters = (split * 48 / 100)
            .max(px(438))
            .min((split - px(MIN_HEIGHT)).max(split / 2));
        plan.scopes = Some(R(left, top, width, split - meters));
        plan.audio = Some(R(left, top + height - meters, width, meters));
    } else if scopes {
        plan.scopes = Some(whole);
    } else if audio {
        plan.audio = Some(whole);
    }
    plan
}
impl App {
    pub(crate) fn show_tool(&mut self, kind: Tool, open: bool) {
        let d = &mut self.displays;
        let a = d.tool(kind);
        if open && a.hwnd.is_null() {
            a.hwnd = create(self.win, true);
            if a.hwnd.is_null() {
                self.session.notice = Some("监看窗口创建失败".into());
            } else {
                a.restyle(kind);
            }
        }
        let open = open && !a.hwnd.is_null();
        if kind == Tool::Audio {
            // Layout restore and tray wake can open the meters without applying
            // preferences. Keep analysis and the settings UI in sync with the window.
            self.prefs[prefs::audio_meter] = usize::from(open);
            self.session.audio_cfg[prefs::audio_meter] = usize::from(open);
        }
        if a.open == open {
            return;
        }
        a.fade.finish(a.hwnd);
        if open && self.pointer_tool && self.v.motion {
            a.fade.begin(a.hwnd, reveal::TOOL_MS);
        }
        a.open = open;
        a.free = false;
        a.pressed = Blank;
        a.view.mouse = (-1, -1);
        unsafe {
            if open {
                if IsZoomed(a.hwnd) != 0 || IsIconic(a.hwnd) != 0 {
                    ShowWindow(a.hwnd, SW_SHOWNOACTIVATE);
                }
                d.last_tool = Some(kind);
            } else {
                if GetCapture() == a.hwnd {
                    ReleaseCapture();
                }
                ShowWindow(a.hwnd, SW_HIDE);
                if IsWindowEnabled(self.win) != 0 && IsWindowVisible(self.win) != 0 {
                    SetFocus(self.win);
                }
            }
        }
        d.anchor = None;
        self.sync_tools(open);
        if kind == Tool::Scopes {
            self.session.scopes.invalidate();
        }
        self.refresh();
    }
    pub(crate) fn toggle_attached(&mut self, kind: Tool) {
        if !self.displays.tool(kind).open {
            self.show_tool(kind, true);
        }
        let d = &mut self.displays;
        let tool = d.tool(kind);
        if !tool.open {
            return;
        }
        tool.free = !tool.free;
        unsafe {
            if IsZoomed(tool.hwnd) != 0 || IsIconic(tool.hwnd) != 0 {
                ShowWindow(tool.hwnd, SW_RESTORE);
            }
        }
        let attached = tool.attached();
        if !attached {
            let r = window_bounds(tool.hwnd);
            let R(l, t, w, h) = bounds(monitor(tool.hwnd).rcWork);
            let scale = tool.view.scale;
            let wide = if kind == Tool::Scopes { 800. } else { 440. };
            let nw = r.2.max((scale * wide) as i32).min(w);
            let nh = r.3.max((scale * 570.) as i32).min(h);
            tool.place(
                R(r.0.clamp(l, l + w - nw), r.1.clamp(t, t + h - nh), nw, nh),
                unsafe { IsWindowVisible(self.win) != 0 },
            );
        }
        d.anchor = None;
        self.sync_tools(attached);
        self.refresh();
    }
    pub(crate) fn sync_tools(&mut self, opening: bool) {
        let d = &mut self.displays;
        let (scope, audio) = (
            d.scopes.attached() && d.scopes.running(),
            d.audio.attached() && d.audio.running(),
        );
        if !scope && !audio && d.shifted.is_none() {
            return;
        }
        unsafe {
            if IsIconic(self.win) != 0 {
                return;
            }
            let visible = IsWindowVisible(self.win) != 0;
            let mut owner = window_bounds(self.win);
            if d.anchor == Some((owner, visible)) {
                return;
            }
            if d.shifted.is_some_and(|(was, _)| was != owner) {
                d.shifted = None;
            }
            let movable = !self.v.full && IsZoomed(self.win) == 0;
            if !scope && !audio {
                // Do not undo a move or resize made by the user.
                if let Some((_, x)) = d.shifted.take()
                    && movable
                {
                    SetWindowPos(
                        self.win,
                        null_mut(),
                        x,
                        owner.1,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                d.anchor = None;
                return;
            }
            let plan = placement(owner, &screens(self.win), scope, audio, movable && opening);
            if plan.shift > 0 {
                let initial = d.shifted.map_or(owner.0, |(_, x)| x);
                if SetWindowPos(
                    self.win,
                    null_mut(),
                    owner.0 - plan.shift,
                    owner.1,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                ) != 0
                {
                    owner.0 -= plan.shift;
                    d.shifted = Some((owner, initial));
                }
            }
            d.anchor = Some((owner, visible));
            for (tool, rect) in [(&mut d.scopes, plan.scopes), (&mut d.audio, plan.audio)] {
                if let Some(r) = rect
                    && IsIconic(tool.hwnd) == 0
                {
                    tool.place(r, visible);
                }
            }
        }
    }
    pub(crate) fn paint_tool(&mut self, kind: Tool, c: &Canvas, size: (i32, i32), scale: f32) {
        let aux = self.displays.tool(kind);
        aux.measure(size, scale);
        aux.header(kind, c);
        let v = &mut aux.view;
        let area = R(0, HEADER, v.w, v.h - HEADER);
        match kind {
            Tool::Scopes => v.scope_dock(c, &self.session, area),
            Tool::Audio => {
                let time = if self.v.drag == Seek {
                    self.v.seek
                } else {
                    self.session.st.time()
                };
                self.session.studio.meters(v, c, &self.session, area, time);
            }
        }
    }
    pub(crate) fn tool_event(&mut self, kind: Tool, msg: u32, w: usize, l: isize) -> bool {
        // Settings and file dialogs disable their owner. Commands sent through
        // an owned tool must obey that modal state as well.
        if unsafe { IsWindowEnabled(self.win) == 0 }
            && matches!(msg, WM_KEYDOWN | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_CLOSE)
        {
            return true;
        }
        let tool = self.displays.tool(kind);
        let win = tool.hwnd;
        if !tool.open {
            return false;
        }
        unsafe {
            match msg {
                WM_CLOSE => self.action(kind.action()),
                WM_KEYDOWN if w == 27 => self.action(kind.action()),
                WM_KEYDOWN | WM_KEYUP => {
                    PostMessageW(self.win, msg, w, l);
                }
                WM_EXITSIZEMOVE => {
                    self.displays.anchor = None;
                    self.sync_tools(false);
                    return false;
                }
                WM_MOVING | WM_SIZING => {
                    tool.free = true;
                    tool.redraw();
                    self.displays.anchor = None;
                    return false;
                }
                WM_SIZE => {
                    if w == SIZE_MAXIMIZED as usize {
                        tool.free = true;
                    }
                    if w != SIZE_MINIMIZED as usize {
                        let mut r = RECT::default();
                        GetClientRect(win, &mut r);
                        tool.measure(
                            (r.right, r.bottom),
                            GetDpiForWindow(win).max(96) as f32 / 96.,
                        );
                        tool.redraw();
                    }
                    self.displays.anchor = None;
                }
                MOUSE_LEAVE => {
                    if GetCapture() != win {
                        tool.view.mouse = (-1, -1);
                        tool.redraw();
                    }
                }
                WM_CAPTURECHANGED => {
                    tool.pressed = Blank;
                    if kind == Tool::Scopes {
                        self.dock_mouse(msg, w);
                    }
                }
                WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP
                | WM_LBUTTONDBLCLK | WM_MBUTTONDBLCLK | WM_MBUTTONDOWN | WM_MBUTTONUP
                | WM_MOUSEWHEEL => {
                    let (x, y) = xy(l);
                    let mut p = POINT { x, y };
                    if msg == WM_MOUSEWHEEL {
                        ScreenToClient(win, &mut p);
                    }
                    if msg == WM_MOUSEMOVE {
                        TrackMouseEvent(&mut TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: win,
                            dwHoverTime: 0,
                        });
                    }
                    let scale = tool.view.scale.max(1.);
                    tool.view.mouse = ((p.x as f32 / scale) as i32, (p.y as f32 / scale) as i32);
                    let hit = tool.view.hit();
                    if kind == Tool::Scopes && self.dock_mouse(msg, w) {
                        return true;
                    }
                    let tool = self.displays.tool(kind);
                    if msg == WM_LBUTTONDOWN {
                        tool.pressed = hit;
                        if hit != Blank {
                            SetCapture(win);
                        }
                    }
                    let pressed = if msg == WM_LBUTTONUP {
                        std::mem::take(&mut tool.pressed)
                    } else {
                        Blank
                    };
                    if msg == WM_LBUTTONUP && GetCapture() == win {
                        ReleaseCapture();
                    }
                    if msg == WM_LBUTTONUP && hit == pressed && hit != Blank {
                        match hit {
                            Min => {
                                ShowWindow(win, SW_MINIMIZE);
                                self.displays.anchor = None;
                            }
                            Max => {
                                tool.free = true;
                                ShowWindow(
                                    win,
                                    if IsZoomed(win) != 0 {
                                        SW_RESTORE
                                    } else {
                                        SW_MAXIMIZE
                                    },
                                );
                                self.displays.anchor = None;
                            }
                            Close => self.action(kind.action()),
                            ToggleDock => self.toggle_attached(kind),
                            _ => self.action(hit),
                        }
                    }
                    InvalidateRect(win, null(), 0);
                }
                _ => return false,
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn screen(x: i32, w: i32, h: i32, dpi: i32) -> ScreenArea {
        ScreenArea {
            work: R(x, 0, w, h),
            dpi,
        }
    }
    proptest::proptest! {
        #[test]
        fn tools_fit_mixed_dpi_desktops(dpi in 96i32..289,width in 800i32..7681,height in 600i32..4321,x in -1024i32..2000,allow_shift in proptest::bool::ANY) {
            let desktop=screen(0,width,height,dpi);
            let rect=R(x,100,desktop.px(1100),desktop.px(710));
            let plan=placement(rect,&[desktop],true,true,allow_shift);
            let (a,b)=(plan.scopes.unwrap(),plan.audio.unwrap());
            proptest::prop_assert!(a.0>=0&&a.0+a.2<=width&&a.1>=0&&a.1+a.3<=b.1&&b.1+b.3<=height);
            proptest::prop_assert_eq!((a.0,a.2),(b.0,b.2));
            proptest::prop_assert!(plan.shift>=0&&(allow_shift||plan.shift==0));
        }
    }
    #[test]
    fn external_tools_share_the_right_edge_at_each_dpi() {
        for dpi in [96, 120, 144, 192] {
            let desktop = screen(0, 3840, 2080, dpi);
            let owner = R(80, 100, desktop.px(1100), desktop.px(710));
            let plan = placement(owner, &[desktop], true, true, true);
            assert_eq!(plan.shift, 0);
            let a = plan.scopes.unwrap();
            let b = plan.audio.unwrap();
            assert_eq!(a.0, owner.0 + owner.2 + desktop.px(XS));
            assert_eq!(a.0, b.0);
            assert_eq!(a.2, b.2);
            assert!(a.1 + a.3 <= b.1 && b.1 + b.3 <= 2080);
            assert!(a.3 >= desktop.px(MIN_HEIGHT) && b.3 >= desktop.px(MIN_HEIGHT));
        }
    }
    #[test]
    fn right_monitor_has_its_own_dpi_and_can_be_beyond_negative_coordinates() {
        let monitors = [screen(-1920, 1920, 1040, 144), screen(0, 2560, 1400, 120)];
        let p = placement(R(-1920, 0, 1920, 1080), &monitors, true, false, false);
        assert_eq!(p.shift, 0);
        assert_eq!(p.scopes, Some(R(monitors[1].px(XS), 0, 720, 1080)));
        assert!(p.audio.is_none());
    }
    #[test]
    fn only_translate_if_the_pair_fits_and_the_owner_is_movable() {
        let area = screen(0, 1920, 1040, 96);
        let a = placement(R(720, 32, 1100, 710), &[area], false, true, true);
        assert!(a.shift > 0 && a.shift <= 720);
        assert!(a.audio.unwrap().0 >= 1820 - a.shift);
        for (owner, can_move) in [(R(0, 0, 1920, 1080), false), (R(40, 0, 1850, 1000), true)] {
            let p = placement(owner, &[area], true, true, can_move);
            assert_eq!(p.shift, 0);
            for r in [p.scopes.unwrap(), p.audio.unwrap()] {
                assert_eq!(r.0 + r.2, 1920);
                assert!(r.1 >= 0 && r.1 + r.3 <= 1040);
            }
        }
    }
}
