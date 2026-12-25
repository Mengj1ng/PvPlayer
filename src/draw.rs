//! Double-buffered Win32 drawing. Coordinates are 96 dpi logical pixels.
use pvplayer::win::wide;
use std::{cell::RefCell, collections::HashMap, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::{Gdi::*, GdiPlus::*},
};

#[path = "../assets/gpui-icons.rs"]
pub mod icons;
pub use crate::argus::palette::*;
use crate::skin::{self, Palette};
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Role {
    Text,
    Display,
    Cjk,
    Mono,
}
thread_local! {static TEXT_DELTA: std::cell::Cell<i32>=const{std::cell::Cell::new(0)};}
pub fn set_font(n: usize) {
    TEXT_DELTA.set([0, 1, 2][n]);
}
fn font_delta() -> i32 {
    TEXT_DELTA.get()
}
fn face(dc: HDC, role: Role) -> &'static str {
    use std::sync::OnceLock;
    static FACES: OnceLock<[&str; 4]> = OnceLock::new();
    unsafe extern "system" fn found(
        _: *const LOGFONTW,
        _: *const TEXTMETRICW,
        _: u32,
        data: isize,
    ) -> i32 {
        unsafe {
            *(data as *mut bool) = true;
        }
        0
    }
    let all = FACES.get_or_init(|| {
        let installed = |name: &str| {
            let mut spec = LOGFONTW {
                lfCharSet: DEFAULT_CHARSET,
                ..Default::default()
            };
            for (dst, u) in spec.lfFaceName.iter_mut().zip(name.encode_utf16()) {
                *dst = u;
            }
            let mut seen = false;
            unsafe {
                EnumFontFamiliesExW(dc, &spec, Some(found), (&raw mut seen) as isize, 0);
            }
            seen
        };
        let pick = |stack: &'static [&'static str]| {
            stack
                .iter()
                .copied()
                .find(|s| installed(s))
                .unwrap_or("Segoe UI")
        };
        [
            pick(SANS),
            pick(DISPLAY),
            pick(&["Microsoft YaHei UI", "Microsoft YaHei", "Segoe UI"]),
            pick(MONO),
        ]
    });
    if role == Role::Cjk {
        match crate::locale::language() {
            2 => return "Yu Gothic UI",
            3 => return "Malgun Gothic",
            _ => {}
        }
    }
    all[role as usize]
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct R(pub i32, pub i32, pub i32, pub i32);
impl R {
    pub fn hit(self, (x, y): (i32, i32)) -> bool {
        x >= self.0 && x < self.0 + self.2 && y >= self.1 && y < self.1 + self.3
    }
    pub fn mid(self) -> (i32, i32) {
        (self.0 + self.2 / 2, self.1 + self.3 / 2)
    }
    pub fn intersect(self, bounds: R) -> Option<R> {
        let left = self.0.max(bounds.0);
        let top = self.1.max(bounds.1);
        let right = (self.0 + self.2).min(bounds.0 + bounds.2);
        let bottom = (self.1 + self.3).min(bounds.1 + bounds.3);
        (left < right && top < bottom).then_some(R(left, top, right - left, bottom - top))
    }
}
fn compact_radius(side: i32, requested: i32) -> i32 {
    requested.min(match side {
        ..=24 => 3,
        25..=32 => 4,
        33..=40 => 5,
        _ => 6,
    })
}
fn coverage(dark: [u8; 3], light: [u8; 3]) -> u8 {
    255 - (0..3)
        .map(|i| light[i].saturating_sub(dark[i]))
        .min()
        .unwrap()
}
#[test]
fn aa_preserves_coverage_on_white() {
    for a in 0..=255u8 {
        let dark = [0, a / 3, a];
        let light = dark.map(|v| v + (255 - a));
        assert_eq!(coverage(dark, light), a);
    }
}
pub struct Canvas {
    pub p: Palette,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    g: *mut GpGraphics,
    scale: f32,
    size: (i32, i32),
    fonts: RefCell<HashMap<(i32, &'static str), HFONT>>,
    proxy_pixels: RefCell<Vec<u8>>,
}
type Text =
    unsafe extern "system" fn(HDC, *const RECT, *const u16, *const u16, i32, i32, i32, u32) -> i32;
static RENDER: std::sync::OnceLock<Option<Text>> = std::sync::OnceLock::new();
pub fn prepare_text() {
    fn load() -> Option<Text> {
        unsafe {
            use windows_sys::Win32::System::LibraryLoader::*;
            let file = std::env::current_exe().ok()?.with_file_name("PvScopes.dll");
            let module = LoadLibraryExW(
                wide(file).as_ptr(),
                null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            if module.is_null() {
                return None;
            }
            let proc = GetProcAddress(module, c"pv_text_v1".as_ptr().cast())?;
            let draw = std::mem::transmute::<unsafe extern "system" fn() -> isize, Text>(proc);
            // Loading a cold system font collection can take hundreds of ms.
            // Measure once on a private DC and publish only a ready renderer.
            let dc = GetDC(null_mut());
            if !dc.is_null() {
                let r = RECT {
                    left: 0,
                    top: 0,
                    right: 600,
                    bottom: 48,
                };
                draw(
                    dc,
                    &r,
                    wide("Segoe UI").as_ptr(),
                    wide("PvPlayer 00:00").as_ptr(),
                    13,
                    400,
                    3,
                    0,
                );
                ReleaseDC(null_mut(), dc);
            }
            Some(draw)
        }
    }

    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("text-warmup".into())
            .spawn(|| {
                let _ = RENDER.set(load());
            });
    });
}

impl Canvas {
    pub fn reuse(previous: Option<Self>, target: HDC, size: (i32, i32), scale: f32) -> Self {
        previous
            .filter(|c| c.matches(size, scale))
            .unwrap_or_else(|| Self::new(target, size, scale))
    }
    pub fn new(target: HDC, size: (i32, i32), scale: f32) -> Self {
        unsafe {
            let dc = CreateCompatibleDC(target);
            let bmp = CreateCompatibleBitmap(target, size.0, size.1);
            let old = SelectObject(dc, bmp);
            SetBkMode(dc, TRANSPARENT as i32);
            let mut g = null_mut();
            GdipCreateFromHDC(dc, &mut g);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipScaleWorldTransform(g, scale, scale, MatrixOrderPrepend);
            Self {
                p: skin::current(),
                dc,
                bmp,
                old,
                g,
                scale,
                size,
                fonts: RefCell::default(),
                proxy_pixels: RefCell::default(),
            }
        }
    }
    // GDI text has no reliable alpha channel. Two opaque passes recover true
    // coverage, including rounded corners, text and anti-aliased stroke edges.
    pub fn composite(
        &self,
        win: windows_sys::Win32::Foundation::HWND,
        paint: impl Fn(&Canvas),
    ) -> bool {
        use windows_sys::Win32::{
            Foundation::SIZE,
            UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
        };
        let (w, h) = self.size;
        if w <= 0 || h <= 0 {
            return false;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                return false;
            }
            let target = CreateCompatibleDC(self.dc);
            if target.is_null() {
                DeleteObject(bitmap);
                return false;
            }
            let old = SelectObject(target, bitmap);
            let mut light = self.proxy_pixels.borrow_mut();
            let count = w as usize * h as usize * 4;
            light.resize(count, 0);
            for color in [0xffffff, 0] {
                self.rect(R(0, 0, w, h), color);
                paint(self);
                self.present(target);
                GdiFlush();
                let raw = std::slice::from_raw_parts_mut(bits.cast::<u8>(), count);
                if color != 0 {
                    light.copy_from_slice(raw);
                } else {
                    for (p, q) in raw
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(light.as_chunks::<4>().0)
                    {
                        p[3] = coverage([p[0], p[1], p[2]], [q[0], q[1], q[2]]);
                    }
                }
            }
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let ok = UpdateLayeredWindow(
                win,
                null_mut(),
                std::ptr::null(),
                &SIZE { cx: w, cy: h },
                target,
                &Default::default(),
                0,
                &blend,
                ULW_ALPHA,
            ) != 0;
            SelectObject(target, old);
            DeleteObject(bitmap);
            DeleteDC(target);
            ok
        }
    }
    pub fn present_region(&self, target: HDC, r: RECT) {
        if r.right > r.left && r.bottom > r.top {
            unsafe {
                GdipFlush(self.g, FlushIntentionSync);
                BitBlt(
                    target,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    self.dc,
                    r.left,
                    r.top,
                    SRCCOPY,
                );
            }
        }
    }
    pub fn paragraph(&self, r: R, text: &str, size: i32, ink: u32) {
        self.label(r, text, (size, Self::name_role(text)), ink, 2);
    }
    pub fn present(&self, target: HDC) {
        self.blit(target, 0, 0)
    }
    pub fn blit(&self, target: HDC, x: i32, y: i32) {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            BitBlt(
                target,
                x,
                y,
                self.size.0,
                self.size.1,
                self.dc,
                0,
                0,
                SRCCOPY,
            );
        }
    }
    fn fill(&self, color: u32, draw: impl FnOnce(*mut GpBrush)) {
        unsafe {
            let mut brush = null_mut();
            GdipCreateSolidFill(0xff000000 | color, &mut brush);
            draw(brush.cast());
            GdipDeleteBrush(brush.cast());
        }
    }
    pub fn rect(&self, R(x, y, w, h): R, c: u32) {
        if w > 0 && h > 0 {
            self.fill(c, |b| unsafe {
                // Adjacent filled panels share pixel boundaries, including on fractional DPI.
                GdipSetSmoothingMode(self.g, SmoothingModeNone);
                GdipFillRectangle(self.g, b, x as f32, y as f32, w as f32, h as f32);
                GdipSetSmoothingMode(self.g, SmoothingModeAntiAlias);
            })
        }
    }
    /// Two cubic segments per corner. First and last handles are collinear
    /// with the straight side, making curvature zero where the corner begins.
    pub fn round(&self, R(x, y, w, h): R, r: i32, c: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        let side = w.min(h);
        // Compact controls use circular corners. Preserve true caps for slider
        // stems and indicators, and continuous curvature on large surfaces.
        if (16..=56).contains(&side) && r > 0 {
            let radius = compact_radius(side, r) as f32;
            self.fill(c, |brush| unsafe {
                let mut path = null_mut();
                GdipCreatePath(FillModeWinding, &mut path);
                let d = 2. * radius;
                let (l, t, b, right) = (x as f32, y as f32, (y + h) as f32 - d, (x + w) as f32 - d);
                for (a, b, angle) in [(l, t, 180.), (right, t, 270.), (right, b, 0.), (l, b, 90.)] {
                    GdipAddPathArc(path, a, b, d, d, angle, 90.);
                }
                GdipClosePathFigure(path);
                GdipFillPath(self.g, brush, path);
                GdipDeletePath(path);
            });
            return;
        }
        let a = (r as f32 * 1.36).min(side as f32 / 2.);
        if a < 0.5 {
            return self.rect(R(x, y, w, h), c);
        }
        let (l, t, b, right) = (x as f32, y as f32, (y + h) as f32, (x + w) as f32);
        self.fill(c, |brush| unsafe {
            let mut path = null_mut();
            GdipCreatePath(FillModeWinding, &mut path);
            for (cx, cy, ux, uy) in [
                (right, t, 1., 0.),
                (right, b, 0., 1.),
                (l, b, -1., 0.),
                (l, t, 0., -1.),
            ] {
                let point = |u: f32, v: f32| PointF {
                    X: cx - a * (ux * u + uy * v),
                    Y: cy + a * (ux * v - uy * u),
                };
                let pts = [
                    point(1., 0.),
                    point(0.58, 0.),
                    point(0.34, 0.),
                    point(0.17, 0.17),
                    point(0., 0.34),
                    point(0., 0.58),
                    point(0., 1.),
                ];
                GdipAddPathBeziers(path, pts.as_ptr(), 7);
            }
            GdipClosePathFigure(path);
            GdipFillPath(self.g, brush, path);
            GdipDeletePath(path);
        })
    }
    /// Backing for an outlined control. Draw its regular fill over the centre.
    pub fn outline(&self, R(x, y, w, h): R, color: u32) {
        self.round(R(x - 1, y - 1, w + 2, h + 2), 6, color);
    }
    pub fn close_button(&self, r: R, hot: bool, pressed: bool) {
        if hot {
            self.round(r, 4, if pressed { self.p.danger } else { self.p.hot });
        }
        let (x, y) = r.mid();
        let color = if hot && pressed {
            self.p.on
        } else if hot {
            self.p.danger
        } else {
            self.p.icon
        };
        self.glyph(icons::CLOSE, x, y, 14, color);
    }
    /// A circular cap for sliders and switches is distinct from a continuous corner.
    pub fn pill(&self, r: R, c: u32) {
        let R(x, y, w, h) = r;
        if w <= 0 || h <= 0 {
            return;
        }
        if w < h {
            return self.round(r, h / 2, c);
        }
        self.fill(c, |b| unsafe {
            let mut path = null_mut();
            GdipCreatePath(FillModeWinding, &mut path);
            GdipAddPathArc(path, x as f32, y as f32, h as f32, h as f32, 90., 180.);
            GdipAddPathArc(
                path,
                (x + w - h) as f32,
                y as f32,
                h as f32,
                h as f32,
                270.,
                180.,
            );
            GdipClosePathFigure(path);
            GdipFillPath(self.g, b, path);
            GdipDeletePath(path);
        });
    }
    pub fn circle(&self, x: i32, y: i32, r: i32, c: u32) {
        self.fill(c, |b| unsafe {
            GdipFillEllipse(
                self.g,
                b,
                (x - r) as f32,
                (y - r) as f32,
                (2 * r) as f32,
                (2 * r) as f32,
            );
        })
    }
    pub fn solid_triangle(&self, points: [(i32, i32); 3], color: u32) {
        let pts = points.map(|(x, y)| PointF {
            X: x as f32,
            Y: y as f32,
        });
        self.fill(color, |brush| unsafe {
            GdipFillPolygon(self.g, brush, pts.as_ptr(), 3, FillModeWinding);
        });
    }
    pub fn stroke(&self, p: &[(i32, i32)], width: f32, c: u32) {
        let pts = p
            .iter()
            .map(|&(x, y)| PointF {
                X: x as f32,
                Y: y as f32,
            })
            .collect::<Vec<_>>();
        self.path(&pts, width, 0xff000000 | c);
    }
    pub fn smooth_line(&self, pts: &[(f32, f32)], width: f32, color: u32) {
        let pts: Vec<_> = pts.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
        self.path(&pts, width, 0xff000000 | color);
    }
    fn path(&self, pts: &[PointF], width: f32, c: u32) {
        unsafe {
            let mut pen = null_mut();
            GdipCreatePen1(c, width, UnitPixel, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
            GdipSetPenLineJoin(pen, LineJoinRound);
            GdipDrawLines(self.g, pen, pts.as_ptr(), pts.len() as i32);
            GdipDeletePen(pen);
        }
    }
    pub fn text(&self, r: R, text: &str, size: i32, c: u32, center: bool) {
        let localized = crate::locale::tr(text);
        self.raw_text(r, &localized, size, c, center);
    }
    pub fn raw_text(&self, r: R, text: &str, size: i32, c: u32, center: bool) {
        let role = if text.chars().any(|x| x as u32 >= 0x3000) {
            Role::Cjk
        } else if size.abs() >= 20 {
            Role::Display
        } else {
            Role::Text
        };
        self.label(r, text, (size, role), c, center as i32);
    }
    pub fn mono(&self, r: R, text: &str, size: i32, c: u32, center: bool) {
        self.label(
            r,
            &crate::locale::tr(text),
            (size, Role::Mono),
            c,
            center as i32,
        );
    }
    fn name_role(text: &str) -> Role {
        if text.chars().any(|x| x as u32 >= 0x3000) {
            Role::Cjk
        } else {
            Role::Text
        }
    }
    pub fn text_width(&self, text: &str, size: i32, mono: bool) -> i32 {
        let role = if mono {
            Role::Mono
        } else {
            Self::name_role(text)
        };
        self.label(R(0, 0, 3600, 48), text, (size, role), 0, 3)
    }
    pub fn name(&self, r: R, text: &str, size: i32, c: u32) {
        if r.2 <= 0 || r.3 <= 0 {
            return;
        }
        if self.text_width(text, size, false) <= r.2 {
            self.raw_text(r, text, size, c, false);
            return;
        }
        let mut cuts: Vec<_> = text.char_indices().map(|x| x.0).collect();
        cuts.push(text.len());
        let i = cuts.partition_point(|&offset| {
            self.text_width(&format!("…{}", &text[offset..]), size, false) > r.2
        });
        if let Some(&offset) = cuts.get(i) {
            self.raw_text(r, &format!("…{}", &text[offset..]), size, c, false);
        }
    }
    // Mode 0/1 draw a single line, 2 wraps, 3/4 measure width/wrapped height.
    fn label(
        &self,
        R(x, y, w, h): R,
        text: &str,
        (size, role): (i32, Role),
        c: u32,
        mode: i32,
    ) -> i32 {
        if w <= 0 || h <= 0 || text.is_empty() {
            return 0;
        }
        unsafe {
            if mode < 3 {
                GdipFlush(self.g, FlushIntentionSync);
            }
            let f = |n: i32| (n as f32 * self.scale).round() as i32;
            let mut r = RECT {
                left: f(x),
                top: f(y),
                right: f(x + w),
                bottom: f(y + h),
            };
            let render = RENDER.get().copied().flatten();
            let extra = if size.abs() <= 17 { font_delta() } else { 0 };
            let size = size.signum() * (size.abs() + extra);
            if let Some(draw) = render {
                let family = wide(face(self.dc, role));
                let value = draw(
                    self.dc,
                    &r,
                    family.as_ptr(),
                    wide(text).as_ptr(),
                    f(size.abs()),
                    if size < 0 { 600 } else { 400 },
                    mode,
                    c,
                );

                if value != 0 {
                    return (value as f32 / self.scale).ceil() as i32;
                }
            }
            // The same backing canvas survives live language previews. A CJK
            // role can resolve to a different family after switching language.
            let family = face(self.dc, role);
            let font = *self
                .fonts
                .borrow_mut()
                .entry((size, family))
                .or_insert_with(|| {
                    CreateFontW(
                        -f(size.abs()),
                        0,
                        0,
                        0,
                        if size < 0 {
                            if role == Role::Cjk && size.abs() < 18 {
                                500
                            } else {
                                600
                            }
                        } else {
                            400
                        },
                        0,
                        0,
                        0,
                        1,
                        0,
                        0,
                        ANTIALIASED_QUALITY as u32,
                        0,
                        wide(family).as_ptr(),
                    )
                });
            let old = SelectObject(self.dc, font);
            SetTextColor(self.dc, ((c & 255) << 16) | (c & 0xff00) | (c >> 16));
            let flags = DT_NOPREFIX
                | match mode {
                    2 | 4 => DT_WORDBREAK | DT_EDITCONTROL,
                    _ => {
                        DT_SINGLELINE
                            | DT_VCENTER
                            | DT_END_ELLIPSIS
                            | if mode == 1 { DT_CENTER } else { 0 }
                    }
                };
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut r,
                flags | if mode >= 3 { DT_CALCRECT } else { 0 },
            );
            SelectObject(self.dc, old);
            ((if mode == 3 {
                r.right - r.left
            } else {
                r.bottom - r.top
            }) as f32
                / self.scale)
                .ceil() as i32
        }
    }

    pub fn icon(
        &self,
        x: i32,
        y: i32,
        pose: Option<crate::argus::icon_motion::Pose>,
        draw: impl FnOnce(f32),
    ) {
        let Some(p) = pose else {
            draw(1.);
            return;
        };
        unsafe {
            let mut state = 0;
            GdipSaveGraphics(self.g, &mut state);
            GdipTranslateWorldTransform(
                self.g,
                x as f32 + p.shift.0,
                y as f32 + p.shift.1,
                MatrixOrderPrepend,
            );
            GdipRotateWorldTransform(self.g, p.turn.to_degrees(), MatrixOrderPrepend);
            GdipScaleWorldTransform(self.g, p.scale.0, p.scale.1, MatrixOrderPrepend);
            GdipTranslateWorldTransform(self.g, -x as f32, -y as f32, MatrixOrderPrepend);
            draw(p.alpha);
            GdipRestoreGraphics(self.g, state);
        }
    }
    pub fn glyph(&self, icon: icons::Glyph, x: i32, y: i32, size: i32, color: u32) {
        let half = size as f32 / 2.;
        let scale = size as f32 / 4096.;
        // GPUI Kit adaptations are closed silhouettes. Even-odd cutouts reveal
        // the actual hover, selection or menu surface, including during motion.
        self.curves((x as f32 - half, y as f32 - half), scale, icon.0, color);
    }
    fn curves(&self, origin: (f32, f32), scale: f32, loops: &[&[i16]], color: u32) {
        self.draw_path(origin, scale, loops, color, FillModeAlternate);
    }
    fn draw_path(
        &self,
        origin: (f32, f32),
        scale: f32,
        loops: &[&[i16]],
        color: u32,
        mode: FillMode,
    ) {
        self.fill(color, |brush| unsafe {
            let mut path = null_mut();
            GdipCreatePath(mode, &mut path);
            let mut pts = [PointF { X: 0., Y: 0. }; icons::MAX_POINTS];
            for shape in loops {
                assert!(shape.len() <= pts.len() * 2);
                for (p, xy) in pts.iter_mut().zip(shape.as_chunks::<2>().0) {
                    p.X = origin.0 + xy[0] as f32 * scale;
                    p.Y = origin.1 + xy[1] as f32 * scale;
                }
                GdipStartPathFigure(path);
                GdipAddPathBeziers(path, pts.as_ptr(), (shape.len() / 2) as i32);
                GdipClosePathFigure(path);
            }
            GdipFillPath(self.g, brush, path);
            GdipDeletePath(path);
        });
    }
    // Closed paths on a 48-unit grid. Hollow tools use even/odd cutouts
    // so selected and hovered backgrounds remain visible through the icon.
    #[rustfmt::skip]
    pub fn note_icon(&self,tool:crate::ink::Tool,r:R,fg:u32){
        use crate::ink::Tool::*;
        let (x,y)=r.mid();
        let paths:&[&[i16]]=match tool{
            Cursor=>&[&[
                8,6, 8,3,10,2,13,4, 13,4,40,22,40,22, 43,24,42,27,39,27,
                39,27,28,28,28,28, 28,28,34,39,34,39, 36,43,29,47,27,43,
                27,43,21,31,21,31, 21,31,12,39,12,39, 10,41,8,40,8,37, 8,37,8,6,8,6
            ]],
            Arrow=>&[&[
                7,36, 7,36,25,18,25,18, 25,18,18,14,18,14, 16,13,16,10,19,10,
                19,10,40,5,40,5, 42,5,43,6,43,8, 43,8,38,29,38,29, 38,32,35,32,34,30,
                34,30,30,23,30,23, 30,23,12,41,12,41, 8,45,3,40,7,36
            ]],
            Box=>&[&[
                11,7, 11,7,37,7,37,7, 42,7,44,9,44,14, 44,14,44,34,44,34, 44,39,42,41,37,41,
                37,41,11,41,11,41, 6,41,4,39,4,34, 4,34,4,14,4,14, 4,9,6,7,11,7
            ],&[
                12,12, 12,12,36,12,36,12, 38,12,39,13,39,15, 39,15,39,33,39,33, 39,35,38,36,36,36,
                36,36,12,36,12,36, 10,36,9,35,9,33, 9,33,9,15,9,15, 9,13,10,12,12,12
            ]],
            Oval=>&[&[
                24,6, 36,6,45,14,45,24, 45,34,36,42,24,42, 12,42,3,34,3,24, 3,14,12,6,24,6
            ],&[
                24,11, 33,11,40,17,40,24, 40,31,33,37,24,37, 15,37,8,31,8,24, 8,17,15,11,24,11
            ]],
            Pen=>return self.glyph(icons::EDIT,x,y,21,fg),
            Text=>&[&[
                9,6, 9,6,39,6,39,6, 41,6,42,7,42,9, 42,9,42,15,42,15, 42,18,37,18,37,15,
                37,15,37,12,37,12, 37,12,27,12,27,12, 27,12,27,37,27,37, 27,37,31,37,31,37,
                35,37,35,42,31,42, 31,42,17,42,17,42, 13,42,13,37,17,37, 17,37,21,37,21,37,
                21,37,21,12,21,12, 21,12,11,12,11,12, 11,12,11,15,11,15, 11,18,6,18,6,15,
                6,15,6,9,6,9, 6,7,7,6,9,6
            ]],
        };
        self.curves((x as f32-10.,y as f32-10.),20./48.,paths,fg)
    }
    pub fn history_icon(&self, redo: bool, r: R, fg: u32) {
        let (x, y) = r.mid();
        let pos = |dx: i32, dy| (x + if redo { -dx } else { dx }, y + dy);
        self.stroke(&[pos(-2, -7), pos(-7, -2), pos(-2, 3)], 2., fg);
        self.stroke(
            &[
                pos(-6, -2),
                pos(3, -2),
                pos(5, -1),
                pos(7, 1),
                pos(7, 3),
                pos(6, 5),
                pos(4, 6),
                pos(0, 6),
            ],
            2.,
            fg,
        );
    }
    pub fn logo(&self, x: i32, y: i32, width: i32) {
        let scale = width as f32 / 1000.;
        let origin = (x as f32 - width as f32 * 0.5, y as f32 - width as f32 * 0.5);
        self.curves(origin, scale, &[MARK_0_0], self.p.bright);
        self.curves(origin, scale, &[MARK_1_0], self.p.logo);
    }
    pub fn matches(&self, size: (i32, i32), scale: f32) -> bool {
        self.size == size && self.scale == scale && self.p == skin::current()
    }
    // The preview plane already uses physical pixels. Decode only at proxy
    // size, then blit packed BGRA without resampling to a full-size GDI+ image.
    pub fn jpeg(&self, r: R, bytes: &[u8]) -> bool {
        self.jpeg_to(self.dc, r, bytes)
    }
    pub(crate) fn jpeg_to(&self, dc: HDC, r: R, bytes: &[u8]) -> bool {
        use zune_jpeg::{
            JpegDecoder,
            zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
        };
        let options = DecoderOptions::default()
            .set_max_width(4096)
            .set_max_height(2160)
            .jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
        if decoder.decode_headers().is_err() {
            return false;
        }
        let Some(info) = decoder.info() else {
            return false;
        };
        let (w, h) = (info.width as i32, info.height as i32);
        if w <= 0 || h <= 0 || w > 4096 || h > 2160 {
            return false;
        }
        let mut pixels = self.proxy_pixels.borrow_mut();
        pixels.resize((w * h * 4) as usize, 0);
        if decoder.output_buffer_size() != Some(pixels.len())
            || decoder.decode_into(&mut pixels).is_err()
        {
            return false;
        }
        // zune's vectorized decoder emits RGBA. Windows DIBs consume BGRA.
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        self.stretch(dc, r, w, h, &pixels, COLORONCOLOR)
    }
    pub fn image(&self, img: &crate::preview::Image, width: i32, height: i32) {
        let (w, h) = (img.width, img.height);
        let factor = (width as f32 / w as f32).min(height as f32 / h as f32);
        let (iw, ih) = ((w as f32 * factor) as i32, (h as f32 * factor) as i32);
        self.bitmap(
            R(6 + (width - iw) / 2, 6 + (height - ih) / 2, iw, ih),
            w,
            h,
            &img.pixels,
        )
    }
    pub fn with_clip(&self, r: R, paint: impl FnOnce()) {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            let state = SaveDC(self.dc);
            if state == 0 {
                return;
            }
            let f = |x: i32| (x as f32 * self.scale).round() as i32;
            IntersectClipRect(self.dc, f(r.0), f(r.1), f(r.0 + r.2), f(r.1 + r.3));
            GdipSetClipRectI(self.g, r.0, r.1, r.2, r.3, CombineModeIntersect);
            paint();
            GdipFlush(self.g, FlushIntentionSync);
            GdipResetClip(self.g);
            RestoreDC(self.dc, state);
        }
    }
    pub fn clipped_bitmap(&self, r: R, width: i32, pixels: &[u8]) {
        let f = |v| (v as f32 * self.scale).round() as i32;
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            let state = SaveDC(self.dc);
            if state == 0 {
                return;
            }
            let region = CreateRoundRectRgn(
                f(r.0),
                f(r.1),
                f(r.0 + r.2) + 1,
                f(r.1 + r.3) + 1,
                f(r.3),
                f(r.3),
            );
            if !region.is_null() {
                ExtSelectClipRgn(self.dc, region, RGN_AND);
                DeleteObject(region);
                self.bitmap(r, width, 1, pixels);
            }
            RestoreDC(self.dc, state);
        }
    }
    pub fn bitmap(&self, dest: R, w: i32, h: i32, pixels: &[u8]) {
        self.stretch(self.dc, dest, w, h, pixels, HALFTONE);
    }
    fn stretch(&self, dc: HDC, dest: R, w: i32, h: i32, pixels: &[u8], filter: i32) -> bool {
        if w <= 0 || h <= 0 || pixels.len() / 4 < w as usize * h as usize {
            return false;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let f = |v| (v as f32 * self.scale).round() as i32;
        unsafe {
            if dc == self.dc {
                GdipFlush(self.g, FlushIntentionSync);
            }
            let mode = SetStretchBltMode(dc, filter);
            SetBrushOrgEx(dc, 0, 0, null_mut());
            let rows = StretchDIBits(
                dc,
                f(dest.0),
                f(dest.1),
                f(dest.2),
                f(dest.3),
                0,
                0,
                w,
                h,
                pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            SetStretchBltMode(dc, mode);
            rows > 0
        }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            for (_, font) in self.fonts.get_mut().drain() {
                DeleteObject(font);
            }
            GdipDeleteGraphics(self.g);
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
impl Canvas {
    #[cfg(test)]
    pub fn save_frame(&self, path: std::path::PathBuf) {
        let mut b = vec![0u8; (self.size.0 * self.size.1 * 4) as usize];
        assert!(self.read_bgra(&mut b));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, b).unwrap()
    }
    pub fn read_bgra(&self, b: &mut [u8]) -> bool {
        if self.size.0 <= 0
            || self.size.1 <= 0
            || self.size.0 as usize * self.size.1 as usize * 4 != b.len()
        {
            return false;
        }
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            let (w, h) = self.size;
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            SelectObject(self.dc, self.old);
            let rows = GetDIBits(
                self.dc,
                self.bmp,
                0,
                h as u32,
                b.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            );
            SelectObject(self.dc, self.bmp);
            rows == h
        }
    }
}

#[cfg(test)]
#[test]
fn icon_weight_follows_display_scale() {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    unsafe {
        let mut token = 0;
        GdiplusStartup(
            &mut token,
            &GdiplusStartupInput {
                GdiplusVersion: 1,
                ..Default::default()
            },
            std::ptr::null_mut(),
        );
        let dc = GetDC(null_mut());
        let weight = |scale: f32| {
            let c = Canvas::new(dc, (64, 64), scale);
            c.rect(R(0, 0, 32, 32), 0);
            c.glyph(icons::MINUS, 16, 16, 16, 0xffffff);
            GdipFlush(c.g, FlushIntentionSync);
            let center = (16. * scale) as i32;
            let ink = (center - 5..=center + 5)
                .map(|y| (GetPixel(c.dc, center, y) & 255) as f32 / 255.)
                .sum::<f32>();
            ink / scale
        };
        let weights = [1., 1.25, 1.5, 2.].map(weight);
        proptest::test_runner::TestRunner::new(proptest::test_runner::Config::with_source_file(
            file!(),
        ))
        .run(&(96u32..=192), |dpi| {
            let ink = weight(dpi as f32 / 96.);
            proptest::prop_assert!((1.38..=1.85).contains(&ink), "dpi={} ink={}", dpi, ink);
            Result::Ok(())
        })
        .unwrap();
        assert_eq!(icons::ALL.len(), 50);
        for &scale in &[1., 1.5, 2.] {
            let size = ((400. * scale) as i32, (200. * scale) as i32);
            let c = Canvas::new(dc, size, scale);
            c.rect(R(0, 0, 400, 200), c.p.bar);
            for (i, &icon) in icons::ALL.iter().enumerate() {
                let (x, y) = ((i % 10) as i32 * 40 + 20, (i / 10) as i32 * 40 + 20);
                c.glyph(icon, x, y, 16, c.p.icon);
            }
            GdipFlush(c.g, FlushIntentionSync);
            for (i, _) in icons::ALL.iter().enumerate() {
                let x = ((i % 10 * 40 + 20) as f32 * scale) as i32;
                let y = ((i / 10 * 40 + 20) as f32 * scale) as i32;
                let pad = (9. * scale) as i32;
                let bg = GetPixel(c.dc, 0, 0);
                let ink = (y - pad..y + pad)
                    .flat_map(|yy| (x - pad..x + pad).map(move |xx| (xx, yy)))
                    .filter(|&(xx, yy)| GetPixel(c.dc, xx, yy) != bg)
                    .count();
                assert!(ink > 10, "empty icon {i} at {scale}");
            }
            if let Some(out) = std::env::var_os("MPLAYER_TEST_FRAMES") {
                c.save_frame(
                    std::path::PathBuf::from(out).join(format!("icons-{}x{}.bgr", size.0, size.1)),
                );
            }
        }
        ReleaseDC(null_mut(), dc);
        GdiplusShutdown(token);
        eprintln!("16 DIP icon coverage, 100/125/150/200%: {weights:?}");
        assert!(
            weights.iter().all(|v| (1.38..=1.85).contains(v)),
            "icons too thin or heavy at DPI {weights:?}"
        );
    }
}

#[test]
fn compact_controls_respect_their_short_edge() {
    for side in 16..=56 {
        for r in 1..=16 {
            let n = compact_radius(side, r);
            assert!(n <= r && n <= 6 && n * 5 <= side);
        }
    }
}
