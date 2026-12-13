//! Digital reference patches. CIE 1976 Lab and CIEDE2000 (kL=kC=kH=1).
//! Reference white is D65, 100 cd/m². BT.1886 assumes an ideal zero black.
pub type Triple = [f64; 3];
pub const COUNT: usize = 64;
pub const MODES: [&str; 4] = ["709-tv", "709-pc", "2020-pq", "2020-hlg"];
pub fn pq(nits: f64) -> f64 {
    let z = (nits / 10000.).powf(2610. / 16384.);
    ((3424. / 4096. + 2413. / 128. * z) / (1. + 2392. / 128. * z)).powf(2523. / 32.)
}
pub fn hlg(e: f64) -> f64 {
    if e <= 1. / 12. {
        (3. * e).sqrt()
    } else {
        0.17883277 * (12. * e - 0.28466892).ln() + 0.55991073
    }
}
fn swatch(i: usize) -> Triple {
    match i {
        0..16 => {
            [[
                0., 1., 2., 4., 8., 16., 32., 48., 64., 96., 128., 160., 192., 224., 248., 255.,
            ][i] / 255.; 3]
        }
        16..32 => [4, 2, 1].map(|bit| {
            if (31 - i) & bit == 0 {
                0.
            } else if i < 24 {
                0.75
            } else {
                1.
            }
        }),
        32..56 => [
            [198, 134, 100],
            [119, 73, 52],
            [253, 213, 178],
            [87, 45, 37],
            [42, 166, 157],
            [148, 218, 196],
            [244, 230, 169],
            [242, 159, 41],
            [221, 60, 88],
            [92, 66, 139],
            [118, 97, 215],
            [35, 54, 120],
            [137, 200, 242],
            [83, 127, 42],
            [16, 61, 49],
            [146, 109, 78],
            [219, 124, 182],
            [20, 130, 196],
            [69, 213, 101],
            [211, 191, 176],
            [232, 238, 241],
            [23, 29, 42],
            [97, 161, 136],
            [250, 199, 81],
        ][i - 32]
            .map(|v| f64::from(v) / 255.),
        _ => [[0., 1., 2., 3., 1020., 1021., 1022., 1023.][i - 56] / 1023.; 3],
    }
}
pub fn patch(mode: usize, i: usize) -> [u16; 3] {
    if mode >= 2 {
        let f = i as f64 / 63.;
        let e = if mode == 2 {
            pq(10000. * f.powi(4))
        } else {
            hlg(f * f)
        };
        return [(64. + 876. * e).round() as u16, 512, 512];
    }
    let [r, g, b] = swatch(i);
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let [base, range, span] = levels(mode);
    [
        base + y * range,
        512. + (b - y) * span / 1.8556,
        512. + (r - y) * span / 1.5748,
    ]
    .map(|x| x.round().clamp(0., 1023.) as u16)
}
fn levels(mode: usize) -> Triple {
    if mode == 1 {
        [0., 1023., 1023.]
    } else {
        [64., 876., 896.]
    }
}
pub fn reference(mode: usize, i: usize) -> Triple {
    let [base, range, span] = levels(mode);
    let [y, u, v] = patch(mode, i).map(f64::from);
    let y = (y - base) / range;
    let r = y + 1.5748 * (v - 512.) / span;
    let b = y + 1.8556 * (u - 512.) / span;
    [r, (y - 0.2126 * r - 0.0722 * b) / 0.7152, b].map(|x| x.clamp(0., 1.))
}
pub fn xyz(rgb: Triple) -> Triple {
    let [r, g, b] = rgb.map(|v| 100. * v.powf(2.4));
    [
        0.4123908 * r + 0.35758434 * g + 0.18048079 * b,
        0.21263901 * r + 0.71516868 * g + 0.07219232 * b,
        0.01933082 * r + 0.11919478 * g + 0.95053215 * b,
    ]
}
pub fn lab(xyz: Triple) -> Triple {
    let f = |q: f64| {
        if q > 216. / 24389. {
            q.cbrt()
        } else {
            q * 841. / 108. + 4. / 29.
        }
    };
    let [x, y, z] = [
        f(xyz[0] / 95.045593),
        f(xyz[1] / 100.),
        f(xyz[2] / 108.905775),
    ];
    [116. * y - 16., 500. * (x - y), 200. * (y - z)]
}
pub fn delta([l, a, b]: Triple, [m, x, y]: Triple) -> f64 {
    let q = |c: f64| (c.powi(7) / (c.powi(7) + 25f64.powi(7))).sqrt();
    let gain = 1. + 0.5 * (1. - q((a.hypot(b) + x.hypot(y)) / 2.));
    let polar = |a: f64, b: f64| {
        let u = a * gain;
        (u.hypot(b), b.atan2(u).to_degrees().rem_euclid(360.))
    };
    let ((c, h), (d, k)) = (polar(a, b), polar(x, y));
    let chroma = (c + d) / 2.;
    let dl = ((l + m) / 2. - 50.).powi(2);
    let light = (m - l) / (1. + 0.015 * dl / (20. + dl).sqrt());
    let sat = (d - c) / (1. + 0.045 * chroma);
    let sum = h + k;
    let (dh, av) = if c * d == 0. {
        (0., sum)
    } else if (k - h).abs() <= 180. {
        (k - h, sum / 2.)
    } else {
        (
            k - h - 360. * (k - h).signum(),
            if sum < 360. {
                (sum + 360.) / 2.
            } else {
                (sum - 360.) / 2.
            },
        )
    };
    let cos = |n: f64| n.to_radians().cos();
    let t = 1. - 0.17 * cos(av - 30.) + 0.24 * cos(2. * av) + 0.32 * cos(3. * av + 6.)
        - 0.2 * cos(4. * av - 63.);
    let hue = 2. * (c * d).sqrt() * (dh * 0.5).to_radians().sin() / (1. + 0.015 * chroma * t);
    let twist = -2.
        * q(chroma)
        * (60. * (-((av - 275.) / 25.).powi(2)).exp())
            .to_radians()
            .sin();
    (light * light + sat * sat + hue * hue + twist * sat * hue).sqrt()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ciede2000_pairs() {
        for (a, b, expected) in [
            ([50., 2.6772, -79.7751], [50., 0., -82.7485], 2.0425),
            ([50., 0., 0.], [50., -1., 2.], 2.3669),
            ([50., 2.49, -0.001], [50., -2.49, 0.0011], 7.2195),
            ([50., 2.5, 0.], [50., 0., -2.5], 4.3065),
        ] {
            for value in [delta(a, b), delta(b, a)] {
                assert!((value - expected).abs() < 0.0001, "{value}");
            }
        }
    }
    #[test]
    fn d65_and_curves() {
        assert!((pq(100.) - 0.508078).abs() < 1e-5);
        assert!((pq(1000.) - 0.751827).abs() < 1e-5);
        assert_eq!(hlg(1. / 12.), 0.5);
        assert_eq!(patch(0, 0), [64, 512, 512]);
        assert_eq!(patch(0, 15), [940, 512, 512]);
        assert_eq!(patch(1, 15), [1023, 512, 512]);
        assert!(delta(lab(xyz([1.; 3])), [100., 0., 0.]) < 0.0001);
    }
}
