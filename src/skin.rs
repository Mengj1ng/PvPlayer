//! Application colors only. The video surface and its color transforms are independent.
use pvplayer::win::wide;
use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{Dwm::*, Gdi::*},
    System::Registry::*,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub dark: bool,
    pub ink: u32,
    pub dim: u32,
    pub faint: u32,
    pub icon: u32,
    pub accent: u32,
    pub on: u32,
    pub mint: u32,
    pub bar: u32,
    pub floor: u32,
    pub layer: u32,
    pub hot: u32,
    pub chip: u32,
    pub active: u32,
    pub track: u32,
    pub danger: u32,
    pub selected: u32,
    pub logo: u32,
    pub bright: u32,
    pub flyout: u32,
}
pub const LIGHT: Palette = Palette {
    dark: false,
    ink: 0x18192a,
    dim: 0x606478,
    faint: 0x818598,
    icon: 0x474b61,
    accent: 0x113e76,
    on: 0xffffff,
    mint: 0x174e91,
    bar: 0xffffff,
    floor: 0xf5f7fa,
    layer: 0xffffff,
    hot: 0xe8effa,
    chip: 0xeef0f8,
    active: 0xdfebfc,
    track: 0xdcdfea,
    danger: 0xc7304c,
    selected: 0xffffff,
    logo: 0xffffff,
    bright: 0x113e76,
    flyout: 0xfafbff,
};
pub const DARK: Palette = Palette {
    dark: true,
    ink: 0xf4f5ff,
    dim: 0xa6abc1,
    faint: 0x797f98,
    icon: 0xc5cae1,
    accent: 0x91bcf4,
    on: 0x091d38,
    mint: 0x9dc6ff,
    bar: 0x171b22,
    floor: 0x101216,
    layer: 0x1b2029,
    hot: 0x293342,
    chip: 0x131822,
    active: 0x192f4d,
    track: 0x393b46,
    danger: 0xff8e9d,
    selected: 0x244467,
    logo: 0xffffff,
    bright: 0x113e76,
    flyout: 0x1e232c,
};
thread_local! {static ACTIVE: Cell<Palette>=const{Cell::new(LIGHT)};}
pub fn current() -> Palette {
    ACTIVE.get()
}
fn system_light() -> bool {
    let mut light = 1u32;
    let mut count = 4;
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize").as_ptr(),
            wide("AppsUseLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut light).cast(),
            &mut count,
        )
    };
    code != 0 || light != 0
}
fn resolve(choice: usize, light: bool) -> Palette {
    if choice == 2 || (choice == 0 && !light) {
        DARK
    } else {
        LIGHT
    }
}
pub fn select(choice: usize) {
    ACTIVE.set(resolve(choice, choice != 0 || system_light()));
}
/// A resizable dialog can lose unused space before its text must shrink.
/// Both the initial placement and a move between monitors use this calculation.
pub struct DialogLayout {
    pub scale: f32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl DialogLayout {
    pub fn fit(
        work: RECT,
        anchor: RECT,
        dpi: u32,
        desired: (i32, i32),
        minimum: (i32, i32),
    ) -> Self {
        let width = (work.right - work.left - 8).max(1);
        let height = (work.bottom - work.top - 8).max(1);
        let scale = (dpi.max(96) as f32 / 96.)
            .min(width as f32 / minimum.0 as f32)
            .min(height as f32 / minimum.1 as f32);
        let dimension = |n: i32, limit| ((n as f32 * scale).round() as i32).clamp(1, limit);
        let w = dimension(desired.0.max(minimum.0), width);
        let h = dimension(desired.1.max(minimum.1), height);
        let x = ((anchor.left + anchor.right - w) / 2)
            .clamp(work.left, (work.right - w).max(work.left));
        let y =
            ((anchor.top + anchor.bottom - h) / 2).clamp(work.top, (work.bottom - h).max(work.top));
        Self { scale, x, y, w, h }
    }
    pub fn moved(suggested: RECT, dpi: u32, desired: (i32, i32), minimum: (i32, i32)) -> Self {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let ok = unsafe {
            GetMonitorInfoW(
                MonitorFromRect(&suggested, MONITOR_DEFAULTTONEAREST),
                &mut info,
            )
        };
        let work = if ok != 0 { info.rcWork } else { suggested };
        Self::fit(work, suggested, dpi, desired, minimum)
    }
}
pub fn frame(hwnd: HWND, small: bool) {
    // Older versions of DWM ignore unsupported corner and border attributes.
    for (key, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(current().dark)),
        (
            DWMWA_WINDOW_CORNER_PREFERENCE,
            if small {
                DWMWCP_ROUNDSMALL
            } else {
                DWMWCP_ROUND
            },
        ),
        (DWMWA_BORDER_COLOR, -2),
    ] {
        unsafe {
            DwmSetWindowAttribute(hwnd, key as u32, (&raw const value).cast(), 4);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn theme_override_and_fallback() {
        assert_eq!(resolve(0, true), LIGHT);
        assert_eq!(resolve(0, false), DARK);
        assert_eq!(resolve(1, false), LIGHT);
        assert_eq!(resolve(2, true), DARK);
    }
    #[test]
    fn dialogs_fit_each_work_area_after_a_monitor_change() {
        for dpi in [96, 120, 144, 168, 192, 288] {
            for (width, height) in [(640, 440), (1280, 660), (1920, 1040), (3840, 2060)] {
                let work = RECT {
                    left: -width,
                    top: 40,
                    right: 0,
                    bottom: 40 + height,
                };
                let anchor = RECT {
                    left: -90,
                    top: -200,
                    right: 1200,
                    bottom: 250,
                };
                for (desired, minimum) in [
                    ((820, 610), (676, 416)),
                    ((412, 192), (412, 192)),
                    ((412, 248), (412, 248)),
                ] {
                    let d = DialogLayout::fit(work, anchor, dpi, desired, minimum);
                    assert!(d.x >= work.left && d.x + d.w <= work.right);
                    assert!(d.y >= work.top && d.y + d.h <= work.bottom);
                    assert!(d.w >= (minimum.0 as f32 * d.scale).round() as i32);
                    assert!(d.h >= (minimum.1 as f32 * d.scale).round() as i32);
                    let native = dpi as f32 / 96.;
                    if minimum.0 as f32 * native <= (width - 8) as f32
                        && minimum.1 as f32 * native <= (height - 8) as f32
                    {
                        assert_eq!(d.scale, native);
                    }
                }
            }
        }
    }
    fn luminance(c: u32) -> f64 {
        let f = |s: u32| {
            let n = ((c >> s) & 255) as f64 / 255.;
            if n <= 0.04045 {
                n / 12.92
            } else {
                ((n + 0.055) / 1.055).powf(2.4)
            }
        };
        f(16) * 0.2126 + f(8) * 0.7152 + f(0) * 0.0722
    }
    #[test]
    fn labels_remain_readable() {
        for p in [LIGHT, DARK] {
            for (fg, bg) in [
                (p.ink, p.bar),
                (p.dim, p.floor),
                (p.ink, p.layer),
                (p.accent, p.layer),
                (p.on, p.accent),
                (p.on, p.danger),
                (p.accent, p.active),
                (p.accent, p.selected),
                (p.dim, p.active),
                (p.dim, p.hot),
                (p.icon, p.chip),
                (p.dim, p.flyout),
                (p.ink, p.hot),
            ] {
                let a = luminance(fg);
                let b = luminance(bg);
                assert!(
                    (a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5,
                    "{fg:06x} on {bg:06x}"
                );
            }
        }
    }
    #[test]
    fn disabled_controls_still_visible_on_both_surfaces() {
        for p in [LIGHT, DARK] {
            for bg in [p.floor, p.layer, p.bar] {
                let a = luminance(p.faint);
                let b = luminance(bg);
                assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 3.);
            }
        }
    }
}
