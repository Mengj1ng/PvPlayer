//! Double-buffered Win32 drawing. Coordinates are 96 dpi logical pixels.
use lumaplayer::win::wide;
use std::{cell::RefCell, collections::HashMap, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::RECT,
    Graphics::{Gdi::*, GdiPlus::*},
};

pub use crate::argus::palette::*;
pub const MINT: u32 = ACCENT;
pub const HOT: u32 = 0x363636;
pub const LAYER: u32 = 0x282828;
pub const ACTIVE: u32 = 0x263945;
pub const EDGE: u32 = 0x3b3b3b;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct R(pub i32, pub i32, pub i32, pub i32);
impl R {
    pub fn hit(self, (x, y): (i32, i32)) -> bool {
        x >= self.0 && x < self.0 + self.2 && y >= self.1 && y < self.1 + self.3
    }
    pub fn mid(self) -> (i32, i32) {
        (self.0 + self.2 / 2, self.1 + self.3 / 2)
    }
}
pub struct Canvas {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    g: *mut GpGraphics,
    scale: f32,
    size: (i32, i32),
    fonts: RefCell<HashMap<(i32, bool), HFONT>>,
}
impl Canvas {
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
                dc,
                bmp,
                old,
                g,
                scale,
                size,
                fonts: RefCell::default(),
            }
        }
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
                GdipFillRectangle(self.g, b, x as f32, y as f32, w as f32, h as f32);
            })
        }
    }
    pub fn round(&self, R(x, y, w, h): R, r: i32, c: u32) {
        if w <= 0 || h <= 0 {
            return;
        }
        self.fill(c, |b| unsafe {
            let d = (r * 2).min(w).min(h);
            let mut path = null_mut();
            GdipCreatePath(FillModeWinding, &mut path);
            for (xx, yy, a) in [
                (x, y, 180),
                (x + w - d, y, 270),
                (x + w - d, y + h - d, 0),
                (x, y + h - d, 90),
            ] {
                GdipAddPathArc(
                    path, xx as f32, yy as f32, d as f32, d as f32, a as f32, 90.,
                );
            }
            GdipClosePathFigure(path);
            GdipFillPath(self.g, b, path);
            GdipDeletePath(path);
        })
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
    pub fn poly(&self, p: &[(i32, i32)], c: u32) {
        let pts = p
            .iter()
            .map(|&(x, y)| PointF {
                X: x as f32,
                Y: y as f32,
            })
            .collect::<Vec<_>>();
        self.fill(c, |b| unsafe {
            GdipFillPolygon(self.g, b, pts.as_ptr(), pts.len() as i32, FillModeWinding);
        })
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
    pub fn text(&self, R(x, y, w, h): R, text: &str, size: i32, c: u32, center: bool) {
        if w <= 0 {
            return;
        }
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            let f = |n: i32| (n as f32 * self.scale).round() as i32;
            let mut r = RECT {
                left: f(x),
                top: f(y),
                right: f(x + w),
                bottom: f(y + h),
            };
            let font = *self
                .fonts
                .borrow_mut()
                .entry((size, text.is_ascii()))
                .or_insert_with(|| {
                    CreateFontW(
                        -f(size.abs()),
                        0,
                        0,
                        0,
                        if size < 0 { 600 } else { 400 },
                        0,
                        0,
                        0,
                        1,
                        0,
                        0,
                        5,
                        0,
                        wide(if text.is_ascii() {
                            "Segoe UI"
                        } else {
                            "Microsoft YaHei UI"
                        })
                        .as_ptr(),
                    )
                });
            let old = SelectObject(self.dc, font);
            SetTextColor(self.dc, ((c & 255) << 16) | (c & 0xff00) | (c >> 16));
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut r,
                DT_NOPREFIX
                    | DT_SINGLELINE
                    | DT_VCENTER
                    | DT_END_ELLIPSIS
                    | if center { DT_CENTER } else { 0 },
            );
            SelectObject(self.dc, old);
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
    pub fn gear(&self, x: i32, y: i32, col: u32, base: u32) {
        let points = (0..24)
            .map(|i| {
                let angle = (i as f32 - 0.5) * std::f32::consts::TAU / 24.;
                let radius = if i % 4 < 2 { 10. } else { 7. };
                (
                    x + (angle.cos() * radius).round() as i32,
                    y + (angle.sin() * radius).round() as i32,
                )
            })
            .collect::<Vec<_>>();
        self.poly(&points, col);
        self.circle(x, y, 4, base);
    }
    pub fn logo(&self, x: i32, y: i32, k: i32) {
        let pts = |p: &[(i32, i32)], c| {
            self.poly(
                &p.iter()
                    .map(|(a, b)| (x + a * k / 24, y + b * k / 24))
                    .collect::<Vec<_>>(),
                c,
            )
        };
        pts(&[(-10, -12), (11, 0), (3, 4), (-10, -3)], 0x4cc2ff);
        pts(&[(-10, -12), (-3, -8), (-3, 8), (-10, 12)], 0x398ad8);
        pts(&[(-10, 12), (-10, 4), (4, -4), (11, 0)], 0x90ddff);
    }
    pub fn matches(&self, size: (i32, i32), scale: f32) -> bool {
        self.size == size && self.scale == scale
    }
    pub fn image(&self, img: &crate::preview::Image) {
        let (w, h) = (img.width, img.height);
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
            GdipFlush(self.g, FlushIntentionSync);
            StretchDIBits(
                self.dc,
                f(118 - w / 2),
                f(69 - h / 2),
                f(w),
                f(h),
                0,
                0,
                w,
                h,
                img.pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }
    pub fn welcome(&self, r: R) {
        let (cx, cy) = r.mid();
        self.rect(r, FLOOR);
        // A restrained field of dots around the mark, independent of window area.
        for i in -17i32..=17 {
            for j in -6i32..=6 {
                let d = i * i + j * j * 3;
                if d > 25 && d < 290 && j < 3 && r.hit((cx + i * 13, cy + j * 13)) {
                    let strength = (32 - d / 10).max(1) as u32;
                    self.rect(
                        R(cx + i * 13, cy + j * 13, 1, 1),
                        0x1f2023 + strength * 0x010102,
                    );
                }
            }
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
#[cfg(test)]
impl Canvas {
    pub fn save_frame(&self, path: std::path::PathBuf) {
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
            let mut b = vec![0u8; (w * h * 4) as usize];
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
            assert_eq!(rows, h);
            std::fs::write(path, b).unwrap()
        }
    }
}
