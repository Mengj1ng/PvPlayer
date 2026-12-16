//! Playback health, sampled from the main decoder. Do not infer starvation
//! from absent cache properties or from a draining buffer near EOF.
use super::session::Status;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub vo: i64,
    pub decoder: i64,
    pub seconds: Option<f64>,
    pub seek_ms: Option<u128>,
}
pub struct Health {
    pub history: [Sample; 10],
    pub latest: Option<u128>,
    last: Instant,
    second: Instant,
    previous: (i64, i64),
    hold_until: Instant,
    low: u8,
    slow_seeks: u8,
}
impl Default for Health {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            history: [Sample::default(); 10],
            latest: None,
            last: now,
            second: now,
            previous: (0, 0),
            hold_until: now,
            low: 0,
            slow_seeks: 0,
        }
    }
}
impl Health {
    pub fn seeked(&mut self, ms: u128) {
        self.slow_seeks = if ms >= 145 {
            self.slow_seeks.saturating_add(1)
        } else {
            0
        };
        if self.slow_seeks >= 2 {
            self.hold_until = Instant::now() + Duration::from_secs(3);
        }
        self.latest = Some(ms);
        self.history[9].seek_ms = Some(ms);
    }
    pub fn constrained(&self) -> bool {
        Instant::now() < self.hold_until
    }
    pub fn sample(&mut self, s: &Status, playing: bool) -> bool {
        let now = Instant::now();
        if now.duration_since(self.last) < Duration::from_millis(200) {
            return false;
        }
        self.last = now;
        let elapsed = now.duration_since(self.second).as_secs();
        if elapsed > 0 {
            let n = elapsed.min(10) as usize;
            self.history.rotate_left(n);
            self.history[10 - n..].fill(Sample::default());
            self.second += Duration::from_secs(elapsed);
        }
        let (a, b) = self.previous;
        let added = (s.drops - a).max(0) + (s.decoder_drops - b).max(0);
        let cur = &mut self.history[9];
        cur.vo += (s.drops - a).max(0);
        cur.decoder += (s.decoder_drops - b).max(0);
        cur.seconds = s.buffer;
        self.previous = (s.drops, s.decoder_drops);
        self.low = if playing && s.dur - s.pos > 1. && s.buffer.is_some_and(|n| n < 0.09) {
            self.low.saturating_add(1)
        } else {
            0
        };
        if playing && (added >= 2 || (added > 0 && cur.vo + cur.decoder >= 2) || self.low >= 3) {
            self.hold_until = now + Duration::from_secs(3);
        }
        true
    }
    pub fn summary(&self) -> String {
        let (v, d) = self
            .history
            .iter()
            .fold((0, 0), |(a, b), c| (a + c.vo, b + c.decoder));
        format!("显示 +{v}    解码 +{d}")
    }
}
#[test]
fn drops_trigger_then_recover() {
    let mut h = Health::default();
    let s = Status {
        drops: 3,
        ..Default::default()
    };
    h.last -= Duration::from_secs(1);
    h.sample(&s, true);
    assert!(h.constrained());
    h.hold_until = Instant::now();
    h.last -= Duration::from_secs(1);
    h.second -= Duration::from_secs(11);
    h.sample(&s, true);
    assert!(!h.constrained() && h.history.iter().all(|x| x.vo == 0));
}

#[cfg(test)]
proptest::proptest! {
    #[test]
    fn pressure_is_temporary_and_ignores_eof(added in 2i64..10000,duration in 2u32..86400) {
        let mut h=Health::default();
        let mut s=Status{dur:duration as f64,pos:duration as f64-0.5,buffer:Some(0.),..Default::default()};
        for _ in 0..5 {
            h.last-=Duration::from_secs(1);
            h.sample(&s,true);
        }
        proptest::prop_assert!(!h.constrained());
        s.decoder_drops=added;
        h.last-=Duration::from_secs(1);
        h.sample(&s,true);
        proptest::prop_assert!(h.constrained());
        h.hold_until=Instant::now();
        h.second-=Duration::from_secs(11);
        h.last-=Duration::from_secs(1);
        h.sample(&s,true);
        proptest::prop_assert!(!h.constrained() && h.history.iter().all(|x|x.decoder==0));
    }
}
