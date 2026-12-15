//! Temporary opacity on owned windows only. The video and its swap chain
//! must never participate, nor do hit targets follow a transform.
use super::*;
pub const POPUP_MS: u64 = 150;
pub const TOOL_MS: u64 = 200;
pub fn progress(elapsed: Duration, ms: u64) -> f32 {
    if elapsed >= Duration::from_millis(ms) {
        1.
    } else if elapsed.is_zero() {
        0.
    } else {
        argus::theme::feedback_exit(elapsed.as_secs_f32() * 1000. / ms as f32)
    }
}
#[derive(Default)]
pub struct Fade {
    start: Option<Instant>,
    ms: u64,
    last: u8,
}
impl Fade {
    pub fn begin(&mut self, win: HWND, ms: u64) {
        if win.is_null() || self.start.is_some() {
            return;
        }
        unsafe {
            let style = GetWindowLongW(win, GWL_EXSTYLE) as u32;
            if style & WS_EX_LAYERED != 0 {
                return;
            }
            SetWindowLongW(win, GWL_EXSTYLE, (style | WS_EX_LAYERED) as i32);
            self.ms = ms;
            // A zero-alpha HWND is click-through until the next timer tick.
            self.last = 1;
            self.start = Some(Instant::now());
            if SetLayeredWindowAttributes(win, 0, self.last, LWA_ALPHA) == 0 {
                self.finish(win);
            }
        }
    }
    pub fn step(&mut self, win: HWND, motion: bool) -> bool {
        let Some(start) = self.start else {
            return false;
        };
        let elapsed = start.elapsed();
        if !motion || elapsed >= Duration::from_millis(self.ms) {
            self.finish(win);
            return false;
        }
        let alpha = (progress(elapsed, self.ms) * 255.).round().clamp(1., 255.) as u8;
        if self.last != alpha {
            unsafe {
                if SetLayeredWindowAttributes(win, 0, alpha, LWA_ALPHA) == 0 {
                    self.finish(win);
                    return false;
                }
            }
            self.last = alpha;
        }
        true
    }
    pub fn finish(&mut self, win: HWND) {
        if self.start.take().is_some() {
            unsafe {
                SetLayeredWindowAttributes(win, 0, 255, LWA_ALPHA);
                let style = GetWindowLongW(win, GWL_EXSTYLE) as u32;
                SetWindowLongW(win, GWL_EXSTYLE, (style & !WS_EX_LAYERED) as i32);
                InvalidateRect(win, null(), 0);
            }
        }
    }
}

#[test]
fn reveal_is_monotonic_and_finite() {
    for ms in [POPUP_MS, TOOL_MS] {
        let sample = |t| progress(Duration::from_millis(t), ms);
        assert_eq!(sample(0), 0.);
        for t in 0..ms {
            assert!(sample(t) <= sample(t + 1));
        }
        assert_eq!(sample(ms), 1.);
        assert_eq!(sample(2 * ms), 1.);
    }
}

#[test]
fn transient_layer_is_removed_on_cancel_and_completion() {
    unsafe {
        let win = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            wide("STATIC").as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            32,
            32,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        assert!(!win.is_null());
        let style = || GetWindowLongW(win, GWL_EXSTYLE);
        let prior = style();
        let mut fade = Fade::default();
        fade.begin(win, POPUP_MS);
        let mut alpha = 0;
        assert_ne!(
            GetLayeredWindowAttributes(win, null_mut(), &mut alpha, null_mut()),
            0
        );
        assert!(alpha > 0);
        assert_ne!(style() as u32 & WS_EX_LAYERED, 0);
        assert!(!fade.step(win, false));
        assert_eq!(style(), prior);
        fade.begin(win, TOOL_MS);
        fade.start = Some(Instant::now() - Duration::from_secs(1));
        assert!(!fade.step(win, true));
        assert_eq!(style(), prior);
        DestroyWindow(win);
    }
}
