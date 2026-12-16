// SPDX-License-Identifier: Apache-2.0
// Adapted from COOLJAPAN OU (Team Kitasan), OxiMedia 0.2.1.
// overlay.rs blob b03178572f11f8e1b57c06ef04539009170ba473
// preview_downsample.rs blob 3d30d55f1f3f232bdd1484894a6f4b3ea9743973
// Changes for PvPlayer: BGRA destinations, size-independent stride,
// integer steps without materializing an RGB intermediate.
pub fn draw_grid(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    cols: u32,
    rows: &[usize],
    color: [u8; 4],
) {
    if cols == 0 || rows.is_empty() {
        return;
    }
    // Vertical lines.
    for c in 0..=cols {
        let x = (c * width / cols).min(width.saturating_sub(1));
        for y in 0..height {
            let offset = ((y * width + x) * 4) as usize;
            if offset + 3 < pixels.len() {
                blend_pixel(pixels, offset, color);
            }
        }
    }
    // Horizontal lines.
    for &row in rows {
        let y = (row as u32).min(height.saturating_sub(1));
        for x in 0..width {
            let offset = ((y * width + x) * 4) as usize;
            if offset + 3 < pixels.len() {
                blend_pixel(pixels, offset, color);
            }
        }
    }
}

/// Alpha-blend a source BGRA `src` pixel over the destination at `offset` (byte index).
///
/// Standard "over" compositing: `out = src_alpha * src + (1 − src_alpha) * dst`.
pub fn blend_pixel(dst: &mut [u8], offset: usize, src: [u8; 4]) {
    if offset + 3 >= dst.len() {
        return;
    }
    let alpha = src[3] as f32 / 255.0;
    let inv_alpha = 1.0 - alpha;
    for i in 0..3 {
        let blended = alpha * src[i] as f32 + inv_alpha * dst[offset + i] as f32;
        dst[offset + i] = blended.round().clamp(0.0, 255.0) as u8;
    }
    // Composite alpha: result is at least as opaque as whichever is higher.
    let out_alpha = (src[3] as f32 + dst[offset + 3] as f32 * inv_alpha)
        .clamp(0.0, 255.0)
        .round() as u8;
    dst[offset + 3] = out_alpha;
}

pub fn adaptive_factor(width: u32, height: u32, max_pixels: u32) -> usize {
    let max_pixels = max_pixels.max(1);
    let candidates = [1usize, 2, 4, 8];

    for &factor in &candidates {
        let s = factor as u32;
        let out_w = width.div_ceil(s);
        let out_h = height.div_ceil(s);
        if out_w * out_h <= max_pixels {
            return factor;
        }
    }

    // Fall back to Custom with the minimum step that fits.
    let total = (width as u64) * (height as u64);
    let step = ((total as f64 / max_pixels as f64).sqrt().ceil() as u32).max(1);
    step as usize
}
