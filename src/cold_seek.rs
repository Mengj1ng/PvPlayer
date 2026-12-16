//! A single cold seek may occupy libmpv while the cursor moves. Aborting a
//! 300-frame GOP every 95 ms can leave no completed frames at all. The view
//! already owns the most recent cursor position and re-offers it each tick;
//! do not build an extra FIFO, thread, timer, or decoder here.
use std::time::{Duration, Instant};

pub(crate) const REST: Duration = Duration::from_millis(90);

#[derive(Default)]
pub(super) struct ColdSeek {
    latest: Option<(f64, Instant)>,
}

impl ColdSeek {
    pub(super) fn reset(&mut self) {
        self.latest = None;
    }

    // Only for a new, uncached target. A unit step has its own short timeout.
    // Exact target already in flight: the caller reuses it, never requeues it.
    // The session's seek watchdog handles missing mpv replies. An explicit
    // mouse release bypasses this gate, even if playback is still seeking.
    pub(super) fn ready(&mut self, target: f64, now: Instant, busy: bool) -> bool {
        if self.latest.is_none_or(|(previous, _)| previous != target) {
            self.latest = Some((target, now));
        }
        !busy
            || self
                .latest
                .is_some_and(|(_, at)| now.duration_since(at) >= REST)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_pointer_does_not_starve_long_gops() {
        let mut gate = ColdSeek::default();
        let start = Instant::now();
        // One target every 16ms, 144ms decoder, equivalent to nine input ticks.
        // The old 95ms reissue loop cancels every request before completion.
        let mut completed = 0;
        let mut active: Option<(usize, usize)> = None;
        for frame in 0..=90 {
            let now = start + Duration::from_millis(frame as u64 * 16);
            if let Some((sent, deadline)) = active
                && frame >= deadline
            {
                assert_eq!(sent + 9, frame);
                active = None;
                completed += 1;
            }
            if gate.ready(frame as f64, now, active.is_some()) {
                assert!(active.is_none());
                active = Some((frame, frame + 9));
            }
        }
        assert_eq!(completed, 10);
    }

    #[test]
    fn stationary_pointer_can_preempt_old_work_but_not_before_rest() {
        let t = Instant::now();
        let mut gate = ColdSeek::default();
        assert!(!gate.ready(9., t, true));
        assert!(!gate.ready(9., t + REST - Duration::from_micros(1), true));
        assert!(gate.ready(9., t + REST, true));
        assert!(!gate.ready(2., t + REST, true));
        assert!(gate.ready(4., t + REST, false));
        gate.reset();
        assert!(!gate.ready(4., t + REST * 8, true));
    }

    #[test]
    fn fuzz_cold_seek_schedule() {
        // Reproducible traces with stalls, reversals, repeats, hot hits, completions
        // and new gestures. Independent integer-time reference for each offer.
        let mut seed = 0x6970_6f74_6574_6f01_u64;
        let t = Instant::now();
        for _ in 0..8192 {
            let mut gate = ColdSeek::default();
            let mut frame = 0i64;
            let mut ms = 0u64;
            let mut prior = None;
            let mut unchanged = 0;
            for _ in 0..96 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let elapsed = seed >> 58;
                ms += elapsed;
                if (seed >> 40) & 7 == 0 {
                    gate.reset();
                    prior = None;
                }
                frame += match (seed >> 52) & 3 {
                    0 => -1,
                    1 => 1,
                    _ => 0,
                };
                let busy = (seed >> 33) & 3 != 0;
                unchanged = if prior == Some(frame) {
                    unchanged + elapsed
                } else {
                    0
                };
                prior = Some(frame);
                let at = t + Duration::from_millis(ms);
                assert_eq!(
                    gate.ready(frame as f64 / 59.94, at, busy),
                    !busy || unchanged >= 90
                );
            }
        }
    }
}
