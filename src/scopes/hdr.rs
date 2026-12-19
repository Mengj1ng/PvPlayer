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
    pub vectors: Vectors,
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

pub(super) static WORKSPACE: std::sync::Mutex<[i32; 24]> = std::sync::Mutex::new([0; 24]);
type Workspace = unsafe extern "C" fn(*mut i32, i32);
type ConfigureVectors = unsafe extern "C" fn(f32, i32) -> f32;
type Render = unsafe extern "C" fn(*const i32, *const u8, *mut u8) -> i32;
pub(super) struct Gpu {
    vectors: ConfigureVectors,
    module: HMODULE,
    workspace: Option<Workspace>,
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
            // Older plugins cannot move the graticule. Use Basic rather than
            // displaying a target label that disagrees with the native image.
            let Some(config) = GetProcAddress(module, c"pv_vectors_v1".as_ptr().cast()) else {
                FreeLibrary(module);
                return None;
            };
            let workspace = GetProcAddress(module, c"pv_workspace_v1".as_ptr().cast())
                .map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Workspace>(f));
            if let Some(sync) = workspace
                && let Ok(mut data) = WORKSPACE.lock()
            {
                sync(data.as_mut_ptr(), 1);
            }
            Some(Self {
                vectors: std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    ConfigureVectors,
                >(config),
                workspace,
                module,
                render: std::mem::transmute::<unsafe extern "system" fn() -> isize, Render>(addr),
                _guard: guard,
            })
        }
    }
    pub fn draw(
        &mut self,
        pixels: &[u8],
        size: [usize; 3],
        s: &mut Input,
    ) -> Option<(Vec<u8>, i32)> {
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
        let count = unsafe {
            let config = &mut s.display.vectors;
            (self.vectors)(config.scale, config.full_targets as i32);
            let count = (self.render)(args.as_ptr(), pixels.as_ptr(), buf.as_mut_ptr());
            config.scale = (self.vectors)(0., 0).clamp(0.06, 1.);
            count
        };
        if count > 0
            && let Some(sync) = self.workspace
            && let Ok(mut data) = WORKSPACE.lock()
        {
            // SAFETY: the module exports the versioned 24-element layout API.
            unsafe {
                sync(data.as_mut_ptr(), 0);
            }
        }
        matches!(count, 1 | 2 | 4).then_some((buf, count))
    }
}

/// Hold a neutral input at several display codes. Validate the final D3D11
/// waveform against the visible 10-bit axis, including the two endpoints.
#[test]
#[ignore = "requires the release D3D11 runtime and shaders"]
fn display_code_axis_matches_sdr_patches() {
    let Some(gpu) = Gpu::load() else {
        assert!(std::env::var_os("PV_REQUIRE_HDR").is_none());
        return;
    };
    let mut surface = vec![0; 1200 * 800 * 4];
    let args = [
        640, 360, 2560, 0, 0, 0, 1200, 800, -1, -1, 0, 0, -1, -1, 0, 1000, 2, 0, 100, 0,
    ];
    for level in [0u8, 16, 64, 127, 180, 235, 255] {
        let frame = [level, level, level, 255].repeat(640 * 360);
        // SAFETY: same synchronous call as Gpu::render with fixed 8-bit RGBA
        // stride and a 1200x800 BGRA destination.
        let count = unsafe { (gpu.render)(args.as_ptr(), frame.as_ptr(), surface.as_mut_ptr()) };
        assert_eq!(count, 4);
        // 100% scale, quad layout. Use the weakest RGB component to ignore
        // the colored graticule. No cursor, labels or overlay in this patch.
        let (peak, y) = (78..410)
            .map(|y| {
                let sum: u32 = (100..540)
                    .map(|x| {
                        let i = (y * 1200 + x) * 4;
                        u32::from(surface[i].min(surface[i + 1]).min(surface[i + 2]))
                    })
                    .sum();
                (sum, y)
            })
            .max()
            .unwrap();
        let expected = 79. + 328. * (1. - f64::from(level) / 255.);
        eprintln!("SDR {level} expected {expected:.2} row {y}");
        assert!(
            peak > 440 * 22 && (y as f64 - expected).abs() <= 2.0,
            "SDR level {level} expected row {expected:.2}, got {y} energy {peak}"
        );
    }
    // 75% Rec.709 primaries on a 16-bit surface. Check the final image,
    // independently of shader binning, including the two 2D density maps.
    let mut args = args;
    args[2] = 640 * 8;
    args[3] = 1;
    for (k, (cx, cy)) in [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)]
        .into_iter()
        .enumerate()
    {
        let mut pixel = [0u16, 0, 0, u16::MAX];
        pixel[k] = 49151;
        let frame = pixel
            .into_iter()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
            .repeat(640 * 360);
        // SAFETY: 640 x 360 RGBA16 with stride 5120 and the same BGRA target.
        assert_eq!(
            unsafe { (gpu.render)(args.as_ptr(), frame.as_ptr(), surface.as_mut_ptr()) },
            4
        );
        let signal = |x: usize, y: usize| {
            let p = (y * 1200 + x) * 4;
            let channels = [surface[p + 2], surface[p + 1], surface[p]];
            channels[k].saturating_sub(channels[(k + 1) % 3].max(channels[(k + 2) % 3]))
        };
        let center = |hits: Vec<usize>| {
            assert!(!hits.is_empty(), "missing primary {k}");
            (hits[0] + hits[hits.len() - 1]) as f64 / 2.
        };
        let wave = center((80..405).filter(|&y| signal(255, y) > 40).collect());
        let hist = center(
            (42..790)
                .filter(|&x| signal(x, 510 + 105 * k) > 26)
                .collect(),
        );
        eprintln!("primary {k} waveform row {wave} histogram col {hist}");
        assert!((wave - (79. + 328. * 0.25)).abs() <= 2.);
        assert!((hist - (12. + 784. * 0.75)).abs() <= 2.);
        let y = [0.2126, 0.7152, 0.0722][k] * 0.75;
        let cb = (if k == 2 { 0.75 } else { 0. } - y) / 1.8556;
        let cr = (if k == 0 { 0.75 } else { 0. } - y) / 1.5748;
        for (label, x, y) in [
            ("CbCr", 1010.5 + 329. * 0.83 * cb, 625.5 - 329. * 0.83 * cr),
            ("xy", 847. + 328. * cx / 0.75, 407. - 328. * cy / 0.85),
        ] {
            let (u, v) = (x as usize, y as usize);
            let (power, i, j) = (u - 5..=u + 5)
                .flat_map(|i| (v - 5..=v + 5).map(move |j| (signal(i, j), i, j)))
                .max()
                .unwrap();
            let err = (i as f64 - x).hypot(j as f64 - y);
            eprintln!("primary {k} {label} ({i}, {j}) distance {err:.3}px");
            assert!(
                power > 30 && err <= 2.,
                "{label} {k} delta {err} power {power}"
            );
        }
    }
    // Saturated blue and cyan reach the right/bottom edges at 1x.
    // Check the final filtered texture, not just the compute bins.
    args[16] = 1;
    for (rgb, x, y, opposite_x, opposite_y) in [
        ([0, 0, 255], 1174, 640, 846, 640),
        ([0, 255, 255], 1048, 789, 1048, 461),
    ] {
        let frame = [rgb[0], rgb[1], rgb[2], 255u8].repeat(640 * 360);
        args[2] = 640 * 4;
        args[3] = 0;
        for full in [0, 1] {
            // SAFETY: same owned renderer and correctly sized buffers as above, now RGBA8.
            unsafe {
                (gpu.vectors)(1., full);
                assert_eq!(
                    (gpu.render)(args.as_ptr(), frame.as_ptr(), surface.as_mut_ptr()),
                    4
                );
            }
            let blue = |i: usize, j: usize| {
                let p = (j * 1200 + i) * 4;
                surface[p].saturating_sub(surface[p + 2])
            };
            let peak = |i: usize, j: usize| {
                (i - 1..=i + 1)
                    .flat_map(|u| (j - 1..=j + 1).map(move |v| blue(u, v)))
                    .max()
                    .unwrap()
            };
            let real = peak(x, y);
            let ghost = peak(opposite_x, opposite_y);
            eprintln!("full={full} rgb={rgb:?} edge={real} opposite={ghost}");
            assert!(real > 45 && ghost < 32);
        }
    }
}
