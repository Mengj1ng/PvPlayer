//! Safe boundary to the optional, bundled HDRScopes backend. Only this
//! worker owns ImGui. Teardown of an old dock cannot race a newly opened one.
use super::*;
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};

#[derive(Default, Clone, Copy, PartialEq)]
pub(super) struct Mouse {
    pub pos: (i32, i32),
    pub down: i32,
    pub wheel: i32,
}
#[derive(Default, Clone, Copy)]
pub(super) struct Display {
    pub area: R,
    pub video: R,
    pub video_mouse: (i32, i32),
    pub mouse: Mouse,
    pub gain: usize,
    pub legacy: bool,
    pub dpi: i32,
    pub large: bool,
    pub period: u64,
    pub precision: usize,
    pub aa: usize,
}
impl Display {
    fn px(self, v: i32) -> i32 {
        (v as f32 * self.dpi.max(1000) as f32 / 1000.).round() as i32
    }
    pub fn pixels(self) -> (i32, i32) {
        (self.px(self.area.2), self.px(self.area.3))
    }
}

type Render = unsafe extern "C" fn(*const i32, *const u8, *mut u8) -> i32;
pub(super) struct Gpu {
    module: HMODULE,
    render: Render,
    _guard: std::sync::MutexGuard<'static, ()>,
}
impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: the render loop has exited, and the lock remains held.
        unsafe {
            (self.render)(null(), null(), null_mut());
            FreeLibrary(self.module);
        }
    }
}
impl Gpu {
    pub fn load() -> Option<Self> {
        static SINGLE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let dll = std::env::current_exe().ok()?.with_file_name("PvScopes.dll");
        let guard = SINGLE.lock().ok()?;
        // SAFETY: Load the packaged module only by its absolute path. Its
        // versioned ABI is defined in native/adapter.cpp and takes no ownership.
        unsafe {
            let module =
                LoadLibraryExW(wide(dll).as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if module.is_null() {
                return None;
            }
            let Some(addr) = GetProcAddress(module, c"pv_scopes_v3".as_ptr().cast()) else {
                FreeLibrary(module);
                return None;
            };
            Some(Self {
                module,
                render: std::mem::transmute::<unsafe extern "system" fn() -> isize, Render>(addr),
                _guard: guard,
            })
        }
    }
    pub fn draw(&mut self, pixels: &[u8], size: [usize; 3], s: Input) -> Option<(Vec<u8>, i32)> {
        let [width, height, pitch] = size;
        let Display {
            area: R(x, y, ..),
            video,
            mouse,
            gain,
            ..
        } = s.display;
        let (w, h) = s.display.pixels();
        let row = width * if s.depth { 8 } else { 4 };
        if !(240..=4096).contains(&w)
            || !(120..=4096).contains(&h)
            || width == 0
            || height == 0
            || pitch > i32::MAX as usize
            || pitch < row
            || pixels.len() < (height - 1).checked_mul(pitch)?.checked_add(row)?
            || gain >= 3
        {
            return None;
        }
        let [ow, oh, l, t, ..] = s.crop;
        let (mx, my) = mouse.pos;
        let (vx, vy) = s.display.video_mouse;
        let probe = if video.hit((vx, vy)) && video.2 > 0 && video.3 > 0 {
            let tx = (vx - video.0) as usize * ow / video.2 as usize;
            let ty = (vy - video.1) as usize * oh / video.3 as usize;
            (tx as i32 - l as i32, ty as i32 - t as i32)
        } else {
            (-1, -1)
        };
        let trc = match s.trc {
            "PQ" => 1,
            "HLG" => 2,
            "sRGB" => 3,
            "γ2.2" => 4,
            "Linear" => 5,
            _ => 0,
        };
        let args = [
            width as i32,
            height as i32,
            pitch as i32,
            s.depth as i32,
            trc,
            s.wide as i32,
            w,
            h,
            s.display.px(mx - x),
            s.display.px(my - y),
            mouse.down,
            mouse.wheel,
            probe.0,
            probe.1,
            gain as i32,
            s.display.dpi,
            if s.full || s.display.aa == 2 || (s.display.aa == 1 && w * h < 240000) {
                2
            } else {
                1
            },
            s.display.large as i32,
            if s.full || s.display.aa == 2 {
                100
            } else if s.display.aa == 0 {
                200
            } else {
                ((width * height) as f64 / 1200000.)
                    .sqrt()
                    .clamp(1., 4.)
                    .mul_add(100., 0.) as i32
            },
            crate::locale::language() as i32,
        ];
        let mut buf = vec![0u8; 4 * w as usize * h as usize];
        // SAFETY: 20 consecutive 32-bit fields, validated input stride and
        // tightly packed output. Pointers are borrowed until the call returns.
        let count = unsafe { (self.render)(args.as_ptr(), pixels.as_ptr(), buf.as_mut_ptr()) };
        matches!(count, 1 | 2 | 4).then_some((buf, count))
    }
}
