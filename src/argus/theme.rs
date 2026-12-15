// SPDX-License-Identifier: AGPL-3.0-or-later
// Argus contributors, Ray-lea/Argus @ acddf326d76863180b2b4ccaf1eb55c910cc7e91.
// Modified 2026-12-14 for PvPlayer. Extracted toolkit-independent portions.
// theme.rs, adapted curve implementations, lines 698–716 and 736–754.
/// A CSS cubic-bezier timing function sampled at `t`.
pub fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    // Settled controls share this path on every paint. Avoid solving the
    // cubic when the time and the result already coincide at an endpoint.
    if t <= 0. {
        return 0.;
    }
    if t >= 1. {
        return 1.;
    }
    let curve = |a: f32, b: f32, s: f32| {
        let u = 1. - s;
        3. * u * u * s * a + 3. * u * s * s * b + s * s * s
    };
    // Solve x(s) = t by bisection; the curves used here are monotonic in x.
    let (mut low, mut high) = (0f32, 1f32);
    for _ in 0..24 {
        let mid = (low + high) / 2.;
        if curve(x1, x2, mid) < t {
            low = mid;
        } else {
            high = mid;
        }
    }
    curve(y1, y2, (low + high) / 2.)
}
/// Fluent's decelerating entrance curve.
pub fn ease_out(t: f32) -> f32 {
    bezier(0.1, 0.9, 0.2, 1., t)
}
/// The page's entrance, which slides in without fading: an ease-out cubic.
/// Fluent's entrance curve leaves the move to a fade and front-loads it: a
/// page drawn in place at once jumped most of the way in its first frames,
/// then crept the last pixels.
pub fn ease_enter(t: f32) -> f32 {
    bezier(0.33, 1., 0.68, 1., t)
}
/// Short, responsive fade after a notification's full reading interval.
pub fn feedback_exit(t: f32) -> f32 {
    bezier(0.23, 1., 0.32, 1., t)
}
/// Fluent's curve for things moving between two places.
pub fn ease_move(t: f32) -> f32 {
    bezier(0.33, 0., 0.1, 1., t)
}

#[test]
fn all_curves_snap_to_exact_idle_values() {
    for curve in [ease_out, ease_enter, ease_move, feedback_exit] {
        for t in [-1., 0., 1., 2.] {
            assert_eq!(curve(t), t.clamp(0., 1.));
        }
    }
}
