//! Audio review. R128 is measured upstream of the stereo fold-down by FFmpeg.
//! The spectrum combines channel powers so an anti-phase signal stays visible.
use super::*;
use crate::view::blend;
use std::sync::OnceLock;
pub(super) const N: usize = 4096;
pub(super) const BANDS: usize = 96;
const FLOOR: f32 = 96.;

fn db(v: f32) -> f32 {
    20. * v.max(1e-8).log10()
}

pub(super) fn spectrum(data: &mut [[f32; 2]; N]) -> [u8; BANDS] {
    static ROOTS: OnceLock<[[f32; 2]; N]> = OnceLock::new();
    let roots = ROOTS.get_or_init(|| {
        std::array::from_fn(|i| {
            let (sn, cs) = (-std::f32::consts::TAU * i as f32 / N as f32).sin_cos();
            [cs, sn]
        })
    });
    // Periodic Hann window. The real and imaginary parts carry L and R.
    for (p, [c, _]) in data.iter_mut().zip(roots) {
        let w = 0.5 * (1. - c);
        p[0] *= w;
        p[1] *= w;
    }
    for i in 0..N {
        let j = i.reverse_bits() >> (usize::BITS - N.ilog2());
        if i < j {
            data.swap(i, j);
        }
    }
    let mut span = 2;
    while span <= N {
        let half = span / 2;
        for part in data.chunks_exact_mut(span) {
            for k in 0..half {
                let [re, im] = roots[k * N / span];
                let [a, b] = part[k];
                let [u, v] = part[k + half];
                let (x, y) = (u * re - v * im, u * im + v * re);
                part[k] = [a + x, b + y];
                part[k + half] = [a - x, b - y];
            }
        }
        span *= 2;
    }
    let energy = |k: usize| {
        let mag = |[x, y]: [f32; 2]| x * x + y * y;
        mag(data[k]) + mag(data[N - k])
    };
    let at = |i: usize| 20. * 1000f32.powf(i as f32 / BANDS as f32) * N as f32 / 48000.;
    std::array::from_fn(|i| {
        let (lo, hi) = (at(i), at(i + 1));
        let center = (lo * hi).sqrt();
        let k = center as usize;
        let mut peak = energy(k) * (1. - center.fract()) + energy(k + 1) * center.fract();
        for bin in lo.ceil() as usize..=hi as usize {
            peak = peak.max(energy(bin));
        }
        let amp = peak.sqrt() / (N as f32 * 0.5);
        ((db(amp) + FLOOR) * 255. / FLOOR).round() as u8
    })
}
fn number(v: f32, ok: bool) -> String {
    if ok && v.is_finite() && v > -120. {
        format!("{v:.1}")
    } else {
        "—".into()
    }
}
fn plot(c: &Canvas, r: R, a: &Audio, history: &[Audio]) {
    let R(x, y, w, h) = r;
    let p = &c.p;
    c.round(r, 10, p.bar);
    c.text(
        R(x + 14, y + 4, w - 112, 26),
        "频谱   ·   dBFS",
        -12,
        p.ink,
        false,
    );
    c.mono(R(x + w - 106, y + 4, 98, 26), "4096  Hann", 11, p.dim, true);
    let left = x + 38;
    let width = w - 54;
    let top = y + 36;
    let height = h - 62;
    let tick = if h >= 175 { 4 } else { 2 };
    for n in 0..=tick {
        let py = top + n * height / tick;
        c.mono(
            R(x + 2, py - 9, 34, 18),
            &format!("{}", -96 * n / tick),
            10,
            p.dim,
            true,
        );
        c.rect(R(left, py, width, 1), p.track);
    }
    for (hz, label) in [
        (20f32, "20"),
        (100., "100"),
        (500., "500"),
        (2000., "2k"),
        (10000., "10k"),
        (20000., "20k"),
    ] {
        if width < 270 && hz == 10000. {
            continue;
        }
        let u = left + ((hz / 20.).log10() * width as f32 / 3.) as i32;
        c.mono(R(u - 16, top + height + 1, 32, 21), label, 10, p.dim, true);
        c.rect(R(u, top, 1, height), p.track);
    }
    // One-second peak hold independent of the UI redraw cadence, including seeks.
    let mut path = Vec::with_capacity(BANDS);
    let mut held = Vec::with_capacity(BANDS);
    for (i, n) in a.spectrum.iter().enumerate() {
        let u = left + i as i32 * width / BANDS as i32;
        let right = left + (i + 1) as i32 * width / BANDS as i32;
        let py = |v: u8| top + height - v as i32 * height / 255;
        let peak = history.iter().map(|b| b.spectrum[i]).max().unwrap_or(*n);
        held.push(((u + right) / 2, py(peak)));
        path.push(((u + right) / 2, py(*n)));
        if *n > 0 {
            c.rect(
                R(u, py(*n), right - u, top + height - py(*n)),
                blend(p.bar, p.accent, 0.26),
            );
        }
    }
    c.stroke(&held, 1., p.mint);
    c.stroke(&path, 1.5, p.accent);
}
impl Studio {
    pub fn meters(&self, v: &mut View, c: &Canvas, s: &Session, area: R) {
        let R(x, y, w, h) = area;
        let p = &c.p;
        c.rect(area, p.floor);
        let target = [-23., -24., -16., -14.][s.audio_cfg[prefs::loud_target]];
        c.text(R(x + 16, y, w - 178, 44), "响度与频谱", -15, p.ink, false);
        let r = R(x + w - 155, y + 7, 108, 30);
        let col = v.button(c, r, LoudTarget, true);
        c.text(r, &format!("目标 {target:.0} LUFS"), 12, col, true);
        let col = v.button(c, R(x + w - 40, y + 6, 32, 32), AudioDock, false);
        c.glyph(draw::icons::CLOSE, x + w - 24, y + 22, 14, col);
        let t = if v.drag == Seek { v.seek } else { s.st.time() };
        let mut at = (t * 10.).floor() as usize;
        if !self.busy() {
            at = at.min(self.sound.len().saturating_sub(1));
        }
        let Some(a) = self.sound.get(at) else {
            let msg = if self.busy() {
                format!("正在分析源音轨   {:.1} s", self.sound.len() as f32 / 10.)
            } else if !s.ready || s.st.audio.is_empty() {
                "当前没有音轨".into()
            } else if ffmpeg().is_none() {
                "音频分析需要 FFmpeg".into()
            } else {
                "暂无源音轨数据".into()
            };
            c.text(R(x, y + 48, w, (h - 48).max(20)), &msg, 12, p.dim, true);
            return;
        };
        let l = self.levels.get(at).copied().unwrap_or_default();
        let has = self.levels.get(at).is_some();
        let integrated = has && at >= 3 && l.total > -70.;
        let inner = w - 24;
        let x = x + 12;
        let y = y + 44;
        c.round(R(x, y, inner, 118), 10, p.bar);
        let delta = if integrated {
            format!("{:+.1} LU", l.total - target)
        } else {
            "— LU".into()
        };
        c.text(
            R(x + 12, y + 3, inner - 100, 24),
            "源音轨   ·   EBU R128   /   LUFS",
            11,
            p.dim,
            false,
        );
        c.mono(R(x + inner - 87, y + 3, 84, 24), &delta, 12, p.accent, true);
        let cells = [
            ("M  瞬时", l.moment, has && at >= 3),
            ("S  短时", l.short, has && at >= 29),
            ("I  综合", l.total, integrated),
        ];
        for (i, (title, value, ok)) in cells.into_iter().enumerate() {
            let xx = x + i as i32 * inner / 3;
            c.text(R(xx, y + 28, inner / 3, 18), title, 11, p.dim, true);
            c.mono(
                R(xx, y + 47, inner / 3, 32),
                &number(value, ok),
                if w >= 320 { 21 } else { 16 },
                if i == 2 { p.accent } else { p.ink },
                true,
            );
        }
        let tp = db(l.peak);
        c.mono(
            R(x, y + 82, inner / 2, 26),
            &format!("TP {} dBTP", number(tp, has)),
            12,
            if tp > -1. { p.danger } else { p.ink },
            true,
        );
        c.mono(
            R(x + inner / 2, y + 82, inner / 2, 26),
            &format!("LRA {} LU", number(l.range, has && at >= 29 && integrated)),
            12,
            p.ink,
            true,
        );
        if h < 255 {
            return;
        }
        let hist = &self.sound[at.saturating_sub(9)..=at];
        let yy = y + 126;
        c.round(R(x, yy, inner, 94), 10, p.bar);
        let width = inner - 85;
        for (k, title) in ["L", "R"].into_iter().enumerate() {
            let row = yy + 21 + k as i32 * 20;
            let amp = db(a.peak[k]);
            let px = |n: f32| (((n + 60.) / 60.).clamp(0., 1.) * width as f32).round() as i32;
            c.mono(R(x, row - 10, 32, 20), title, 12, p.ink, true);
            c.pill(R(x + 32, row - 4, width, 8), p.track);
            for (lo, hi, col) in [
                (-60., -12., p.mint),
                (-12., -3., 0xe6a446),
                (-3., 0., p.danger),
            ] {
                if amp > lo {
                    c.rect(
                        R(x + 32 + px(lo), row - 4, px(amp.min(hi)) - px(lo), 8),
                        col,
                    );
                }
            }
            let hold = hist.iter().map(|s| s.peak[k]).fold(0., f32::max);
            if hold > 0. {
                c.rect(R(x + 32 + px(db(hold)), row - 6, 2, 12), p.ink);
            }
            c.mono(
                R(x + inner - 51, row - 10, 49, 20),
                &number(amp, true),
                11,
                p.ink,
                true,
            );
        }
        let phase = a.phase;
        c.text(
            R(x + 10, yy + 58, 104, 25),
            "立体声相关度",
            11,
            p.dim,
            false,
        );
        let len = inner - 165;
        c.pill(R(x + 99, yy + 68, len, 4), p.track);
        c.rect(R(x + 99 + len / 2, yy + 65, 1, 10), p.dim);
        c.circle(
            x + 99 + ((phase + 1.) * 0.5 * len as f32) as i32,
            yy + 70,
            4,
            if phase < 0. { p.danger } else { p.accent },
        );
        c.mono(
            R(x + inner - 63, yy + 58, 60, 25),
            &format!("{phase:+.2}"),
            12,
            p.ink,
            true,
        );
        let bottom = h - 44 - 228;
        if bottom < 122 {
            return;
        }
        let show = bottom >= 260;
        let size = if show { (bottom / 3).clamp(90, 145) } else { 0 };
        plot(c, R(x, y + 228, inner, bottom - size - 10), a, hist);
        if show {
            let top = y + 228 + bottom - size;
            c.round(R(x, top, inner, size - 10), 10, p.bar);
            c.text(
                R(x + 14, top + 4, inner - 18, 24),
                "瞬时响度   ·   最近 30 s   /   LUFS",
                11,
                p.dim,
                false,
            );
            let height = size - 52;
            let py = |n: f32| {
                top + 30 + (((target + 18. - n) / 36.).clamp(0., 1.) * height as f32) as i32
            };
            c.rect(R(x + 12, py(target), inner - 24, 1), p.track);
            let points = (at.saturating_sub(299).max(3)..=at)
                .filter_map(|i| {
                    let value = self.levels.get(i)?.moment;
                    Some((
                        x + inner - 12 - (at - i) as i32 * (inner - 24) / 299,
                        py(value),
                    ))
                })
                .collect::<Vec<_>>();
            if points.len() > 1 {
                c.stroke(&points, 1.4, p.accent);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_tone() {
        let mut signal = [[0.; 2]; N];
        assert_eq!(spectrum(&mut signal), [0; BANDS]);
        for (i, p) in signal.iter_mut().enumerate() {
            let a = 0.5 * (std::f32::consts::TAU * 85. * i as f32 / N as f32).sin();
            *p = [a, -a];
        }
        let bins = spectrum(&mut signal);
        let (i, v) = bins.into_iter().enumerate().max_by_key(|e| e.1).unwrap();
        let f = 20. * 1000f32.powf((i as f32 + 0.5) / BANDS as f32);
        assert!((f - 996.).abs() < 40.);
        assert!((v as f32 * FLOOR / 255. - FLOOR + 6.02).abs() < 0.3);
    }
}
