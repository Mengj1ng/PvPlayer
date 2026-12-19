//! Independent code-domain oracle, including actual capture ingestion and plot buffers.
use super::*;

#[test]
fn scales_and_pointer_reach_both_endpoints() {
    for pixels in [67, 180, 255, 256, 361, 512, 719, 1024, 1440, 1921, 2560] {
        for levels in [256, 1024] {
            for col in 0..pixels {
                let bin = code_pixel(col, pixels, levels);
                let exact = col as f64 * (levels - 1) as f64 / (pixels - 1) as f64;
                assert!((bin as f64 - exact).abs() <= 0.500001);
            }
            for steps in [4, 10] {
                for j in 0..=steps {
                    let (code, col) = histogram_tick(j, steps, levels, pixels);
                    assert!(
                        (code as f64 - (levels - 1) as f64 * j as f64 / steps as f64).abs()
                            <= 0.500001
                    );
                    assert_eq!(col, code_pixel(code, levels, pixels));
                }
            }
        }
        for steps in [2, 4, 8] {
            for j in 0..=steps {
                let (code, row) = wave_tick(j, steps, pixels);
                let predicted = (1. - code as f64 / 1023.) * (pixels - 1) as f64;
                assert!((row as f64 - predicted).abs() <= 0.500001);
                let mut trace = vec![0.; pixels];
                deposit(&mut trace, (1, pixels), 0, 1, code as f32 / 1023.);
                assert!(trace[row] >= 0.4999);
            }
        }
    }
}

fn analyze_row(pixels: &[[u16; 3]], depth: bool, wide: bool) -> Chart {
    let w = pixels.len() + 2;
    let mut bytes = vec![];
    // Guard pixels and row padding must not appear in the sampled values.
    for rgb in [[0u16; 3]].iter().chain(pixels).chain([[0u16; 3]].iter()) {
        for &v in rgb.iter().chain([65535].iter()) {
            if depth {
                bytes.extend(v.to_le_bytes())
            } else {
                bytes.push((v / 257) as u8)
            }
        }
    }
    bytes.extend([0xff; 16]);
    let shot = Value::Map(vec![
        ("w".into(), Value::Int(w as i64)),
        ("h".into(), Value::Int(1)),
        (
            "format".into(),
            Value::Str(if depth { "rgba64" } else { "rgba" }.into()),
        ),
        ("stride".into(), Value::Int(bytes.len() as i64)),
        ("data".into(), Value::Bytes(bytes)),
    ]);
    let sample = Input {
        style: [0; 4],
        display: Display {
            area: R(0, 0, 1094, 1143),
            dpi: 1000,
            legacy: true,
            ..Default::default()
        },
        wide,
        crop: [w, 1, 1, 0, 1, 0],
        epoch: 0,
        depth,
        time: 0.,
        full: true,
        gain: 1.,
        trc: "BT.1886",
    };
    analyze(shot, sample, &mut None).unwrap()
}
fn brightness(data: &[u8], p: usize) -> u32 {
    data[4 * p..4 * p + 3].iter().map(|v| *v as u32).sum()
}

#[test]
fn captured_grey_steps_match_waveform_parade_histogram_and_exposure() {
    for (levels, depth) in [(256, false), (1024, true)] {
        let input: Vec<_> = (0..levels)
            .map(|i| [code_pixel(i, levels, 65536) as u16; 3])
            .collect();
        let chart = analyze_row(&input, depth, false);
        assert_eq!((chart.low, chart.high, chart.count), (0, 1023, levels));
        let (w, h) = chart.raster;
        assert_eq!((w, h), (1024, 1024));
        assert_eq!(chart.bins, vec![[1; 4]; levels]);
        let mut exposure = [0; 7];
        let mut max_error = 0f64;
        for i in 0..levels {
            let code = (1023. * i as f64 / (levels - 1) as f64).round() as usize;
            exposure[[32, 103, 410, 462, 921, 992]
                .iter()
                .filter(|&&v| v <= code)
                .count()] += 1;
            let x = i * w / levels;
            let peak = (0..h)
                .max_by_key(|&y| brightness(&chart.image[0], y * w + x))
                .unwrap();
            max_error = max_error
                .max(((h - 1 - peak) as f64 - 1023. * i as f64 / (levels - 1) as f64).abs());
            for channel in 0..3 {
                let px = (channel * w + x) / 3;
                assert!(
                    brightness(&chart.image[1], (1023 - code) * w + px) > 100,
                    "parade channel={channel} code={code}"
                );
            }
        }
        assert_eq!(chart.exposure.unwrap().count, exposure);
        eprintln!("CAL ramp={levels} max_waveform_error={max_error:.5} code");
        assert!(max_error <= 0.501);
    }
}

#[test]
fn six_colour_targets_match_sampled_traces() {
    let mut worst = 0f64;
    for wide in [false, true] {
        let coeff: [f64; 3] = if wide {
            [0.2627, 0.6780, 0.0593]
        } else {
            [0.2126, 0.7152, 0.0722]
        };
        let bars = [
            [1., 0., 0.],
            [0., 1., 0.],
            [0., 0., 1.],
            [0., 1., 1.],
            [1., 0., 1.],
            [1., 1., 0.],
        ];
        for (full_targets, amplitude) in [(false, 0.75f64), (true, 1.)] {
            let config = Vectors {
                full_targets,
                ..Default::default()
            };
            let chart = analyze_row(
                &bars.map(|rgb| rgb.map(|v| (v * amplitude * 65535.).round() as u16)),
                true,
                wide,
            );
            for [r, g, b] in bars {
                let y = amplitude * (r * coeff[0] + g * coeff[1] + b * coeff[2]);
                let p = 0.5 + 0.44 * 0.83 * (amplitude * b - y) / (1. - coeff[2]);
                let q = 0.5 - 0.44 * 0.83 * (amplitude * r - y) / (1. - coeff[0]);
                let primary = [r, g, b].map(|v| v as f32);
                let rgb = primary.map(|v| v * amplitude as f32);
                for size in [127, 256, V, 989, 1440] {
                    let (x, y) = target_pixel(primary, wide, size, config);
                    for (v, t) in [(x, p), (y, q)] {
                        worst = worst.max((v as f64 - t * (size - 1) as f64).abs());
                    }
                }
                let (x, y) = target_pixel(primary, wide, V, config);
                let j = y as usize * V + x as usize;
                assert!(brightness(&chart.image[2], j) > brightness(&backgrounds()[2], j) + 70);
                assert!(chart.bins[(y_code(rgb, coeff) * 1023.).round() as usize][3] > 0);
            }
        }
    }
    eprintln!("CAL vector target max_axis_error={worst:.5} px");
    assert!(worst <= 0.501);
}
#[test]
fn targets_switch_without_rescaling_and_restore_legacy_workspace() {
    let mut s = Scopes::default();
    let point = vector(-0.1, 0.375, s.vectors);
    let old = s
        .workspace()
        .split_whitespace()
        .take(35)
        .collect::<Vec<_>>()
        .join(" ");
    let red = |v| target_pixel([1., 0., 0.], false, V, v);
    let p = red(s.vectors);
    s.toggle_targets();
    assert_ne!(p, red(s.vectors));
    assert_eq!(point, vector(-0.1, 0.375, s.vectors));
    s.vectors.scale = 0.72;
    let mut restored = Scopes::default();
    restored.restore(&s.workspace());
    assert_eq!(restored.vectors, s.vectors);
    for workspace in [&old, &format!("{old} NaN -1")] {
        restored.restore(workspace);
        assert_eq!(restored.vectors, Vectors::default());
    }
}

fn y_code(rgb: [f32; 3], coeff: [f64; 3]) -> f64 {
    rgb.into_iter().zip(coeff).map(|(a, b)| a as f64 * b).sum()
}

// Compare a real libmpv output capture with a separately calculated integer
// histogram. Run once per test process, outside steady-state playback timings.
pub(super) fn verify_window(shot: &Value, sample: Input) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if !sample.full {
        return;
    }
    ONCE.call_once(|| verify_full(shot, sample));
}
fn verify_full(shot: &Value, mut sample: Input) {
    sample.display.legacy = true;
    sample.style[0] = 0;
    let chart = analyze(shot.clone(), sample, &mut None).expect("window capture");
    let size = |k| shot.get(k).unwrap().int().unwrap() as usize;
    let (w, h, stride) = (size("w"), size("h"), size("stride"));
    let [ow, oh, l, t, r, b] = sample.crop;
    let (l, t, r, b) = if (ow, oh) == (w, h) && l + r < w && t + b < h {
        (l, t, w - r, h - b)
    } else {
        (0, 0, w, h)
    };
    let Value::Bytes(data) = shot.get("data").unwrap() else {
        panic!("window bytes")
    };
    let levels = chart.bins.len();
    let mut bins = vec![[0usize; 4]; levels];
    let max = if sample.depth { 65535u64 } else { 255 };
    let (kr, kg, kb) = if sample.wide {
        (2627, 6780, 593)
    } else {
        (2126, 7152, 722)
    };
    for y in t..b {
        for x in l..r {
            let offset = y * stride + x * if sample.depth { 8 } else { 4 };
            let [r, g, b] = [0, 1, 2].map(|c| {
                if sample.depth {
                    let i = offset + 2 * c;
                    u64::from(data[i]) + 256 * u64::from(data[i + 1])
                } else {
                    u64::from(data[offset + c])
                }
            });
            for (i, n) in [r * 10000, g * 10000, b * 10000, kr * r + kg * g + kb * b]
                .into_iter()
                .enumerate()
            {
                let code = (n * (levels - 1) as u64 + max * 5000) / (max * 10000);
                bins[code as usize][i] += 1;
            }
        }
    }
    assert_eq!(chart.count, (r - l) * (b - t));
    let mut max_delta = 0;
    for channel in 0..4 {
        let reference = bins
            .iter()
            .enumerate()
            .flat_map(|(k, b)| std::iter::repeat_n(k, b[channel]));
        let observed = chart
            .bins
            .iter()
            .enumerate()
            .flat_map(|(k, b)| std::iter::repeat_n(k, b[channel] as usize));
        assert_eq!(observed.clone().count(), chart.count);
        let delta = reference
            .zip(observed)
            .map(|(a, b)| a.abs_diff(b))
            .max()
            .unwrap();
        assert_eq!(delta, 0);
        max_delta = max_delta.max(delta);
    }
    eprintln!(
        "CAL libmpv_window pixels={} levels={levels} Y_max_bin_delta={max_delta} RGB_max_bin_delta=0",
        chart.count
    );
}
#[test]
fn half_code_regression_and_rgb16_sweep() {
    // A near-tie that rounded to 654 in the original f32 path.
    assert_eq!(
        luma_codes([10096, 50832, 46576], false, true, 1024),
        (653, 653)
    );
    for wide in [false, true] {
        let (r, g, b) = if wide {
            (0.2627, 0.6780, 0.0593)
        } else {
            (0.2126, 0.7152, 0.0722)
        };
        for i in 0..65536 {
            let sample = [i, i * 31 % 65536, i * 89 % 65536];
            let [x, y, z] = sample.map(f64::from);
            let oracle = (r * x + g * y + b * z) / 65535.;
            let (a, c) = luma_codes(sample, wide, true, 256);
            for (code, exact) in [(a, oracle * 1023.), (c, oracle * 255.)] {
                assert!((code as f64 - exact).abs() <= 0.5000000001);
            }
        }
    }
}
