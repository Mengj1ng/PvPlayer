//! Application colors only. The video surface and its color transforms are independent.
use pvplayer::win::wide;
use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::{Foundation::HWND, Graphics::Dwm::*, System::Registry::*};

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
    faint: 0x888ca0,
    icon: 0x474b61,
    accent: 0x006d60,
    on: 0xffffff,
    mint: 0x0b8068,
    bar: 0xffffff,
    floor: 0xf5f6f9,
    layer: 0xffffff,
    hot: 0xe6f2ed,
    chip: 0xeef0f8,
    active: 0xd9f1eb,
    track: 0xdcdfea,
    danger: 0xc7304c,
    selected: 0xffffff,
    logo: 0x009e85,
    bright: 0xffab32,
    flyout: 0xfafbff,
};
pub const DARK: Palette = Palette {
    dark: true,
    ink: 0xf4f5ff,
    dim: 0xa6abc1,
    faint: 0x797f98,
    icon: 0xc5cae1,
    accent: 0x63e3c0,
    on: 0x0c3029,
    mint: 0x52e8c1,
    bar: 0x18191e,
    floor: 0x101115,
    layer: 0x212329,
    hot: 0x30333b,
    chip: 0x151622,
    active: 0x21433d,
    track: 0x393b46,
    danger: 0xff8e9d,
    selected: 0x393b54,
    logo: 0x4fe1c0,
    bright: 0xffc458,
    flyout: 0x22242b,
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
                (p.accent, p.active),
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
}
