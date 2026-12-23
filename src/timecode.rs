//! SMPTE-style CFR labels. Drop-frame skips labels, never decoded frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timeline {
    rate: f64,
    nominal: u64,
    drop: u64,
    origin: u64,
    pub sourced: bool,
}
impl Timeline {
    pub fn new(fps: f64, tag: &str) -> Option<Self> {
        if !fps.is_finite() || !(1.0..=240.).contains(&fps) {
            return None;
        }
        let nominal = fps.round() as u64;
        let ntsc = nominal as f64 * 1000. / 1001.;
        let rate = if (fps - ntsc).abs() < 0.0006 {
            ntsc
        } else {
            fps
        };
        let mut tc = Self {
            rate,
            nominal,
            drop: 0,
            origin: 0,
            sourced: false,
        };
        let can_drop = matches!(nominal, 30 | 60) && (rate - ntsc).abs() < 0.00001;
        if tag.as_bytes().get(8) == Some(&b';') && can_drop {
            tc.drop = nominal / 15;
        }
        if let Some(frame) = tc.parse(tag) {
            tc.origin = frame;
            tc.sourced = true
        } else if can_drop {
            tc.drop = nominal / 15
        }
        Some(tc)
    }
    pub fn drop_frame(self) -> bool {
        self.drop > 0
    }
    pub fn rate(self) -> f64 {
        self.rate
    }
    pub fn frame(self, t: f64) -> u64 {
        (t.max(0.) * self.rate).round() as u64
    }
    pub fn seconds(self, index: u64) -> f64 {
        index as f64 / self.rate
    }
    pub fn relative(self) -> Self {
        Self {
            origin: 0,
            sourced: false,
            ..self
        }
    }
    pub fn offset_to(self, other: Self) -> Option<f64> {
        if !self.sourced
            || !other.sourced
            || self.nominal != other.nominal
            || (self.rate - other.rate).abs() > 0.0001
            || self.drop != other.drop
        {
            return None;
        }
        let day = self.day() as i64;
        let raw = self.origin as i64 - other.origin as i64;
        // Exactly half a day is tied. Keep the incoming sign so swapping
        // A and B always reverses the offset.
        let diff = if raw.abs() <= day / 2 {
            raw
        } else {
            raw - raw.signum() * day
        };
        Some(diff as f64 / self.rate)
    }
    fn day(self) -> u64 {
        (600 * self.nominal - 9 * self.drop) * 144
    }
    fn parse(self, text: &str) -> Option<u64> {
        let bytes = text.as_bytes();
        if !(11..=12).contains(&bytes.len())
            || bytes
                .iter()
                .enumerate()
                .any(|(i, x)| !matches!(i, 2 | 5 | 8) && !x.is_ascii_digit())
            || bytes[2] != b':'
            || bytes[5] != b':'
            || bytes[8] != if self.drop_frame() { b';' } else { b':' }
        {
            return None;
        }
        let parts = text.split([':', ';']).map(|v| v.parse::<u64>().ok());
        let mut it = parts;
        let (h, m, s, f) = (it.next()??, it.next()??, it.next()??, it.next()??);
        if it.next().is_some()
            || h >= 24
            || m >= 60
            || s >= 60
            || f >= self.nominal
            || (m % 10 != 0 && s == 0 && f < self.drop)
        {
            return None;
        }
        let min = h * 60 + m;
        Some((min * 60 + s) * self.nominal + f - self.drop * (min - min / 10))
    }
    /// Accept compact HHMMSSFF as well as a displayed timecode.
    pub fn address(self, text: &str) -> Option<f64> {
        let formatted;
        let text = if (8..=9).contains(&text.len()) && text.bytes().all(|v| v.is_ascii_digit()) {
            formatted = format!(
                "{}:{}:{}{}{}",
                &text[..2],
                &text[2..4],
                &text[4..6],
                if self.drop_frame() { ';' } else { ':' },
                &text[6..]
            );
            &formatted
        } else {
            text
        };
        Some(self.seconds((self.parse(text)? + self.day() - self.origin) % self.day()))
    }
    pub fn format(self, t: f64) -> String {
        let actual = (self.origin + self.frame(t) % self.day()) % self.day();
        let block = self.nominal * 600 - 9 * self.drop;
        let short = self.nominal * 60 - self.drop;
        let labels = actual
            + self.drop
                * (9 * (actual / block) + (actual % block).saturating_sub(self.drop) / short);
        let s = labels / self.nominal;
        format!(
            "{:02}:{:02}:{:02}{}{:02}",
            s / 3600,
            s / 60 % 60,
            s % 60,
            if self.drop_frame() { ';' } else { ':' },
            labels % self.nominal
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_and_relative_time() {
        let t = Timeline::new(60000. / 1001., "03:55:42:26").unwrap();
        let at = t.seconds(171);
        assert_eq!(t.format(at), "03:55:45:17");
        assert_eq!(t.relative().format(at), "00:00:02:51");
        assert_eq!(t.relative().address("00000251"), Some(at));
        for (rate, src, to) in [
            (23.976, "23:59:59:23", "00:00:00:00"),
            (25., "00:00:00:00", "00:00:00:01"),
            (29.97, "00:00:59;29", "00:01:00;02"),
            (59.94, "00:00:59;59", "00:01:00;04"),
        ] {
            let a = Timeline::new(rate, src).unwrap();
            let b = Timeline::new(rate, to).unwrap();
            assert_eq!(a.offset_to(b), Some(-a.seconds(1)));
            assert_eq!(b.offset_to(a), Some(a.seconds(1)));
        }
        assert_eq!(t.offset_to(t.relative()), None);
    }
    #[test]
    fn df_boundaries() {
        for (n, d) in [(30, 2), (60, 4)] {
            let tc = Timeline::new(n as f64 * 1000. / 1001., "").unwrap();
            assert_eq!(tc.format(tc.seconds(n * 60)), format!("00:01:00;{d:02}"));
            assert_eq!(tc.format(tc.seconds(n * 600 - 9 * d)), "00:10:00;00");
            assert!(tc.address("00010000").is_none());
            for f in [0, 1, 1799, 1800, 3599, 17982, 107892, tc.day() - 1] {
                assert_eq!(tc.frame(tc.address(&tc.format(tc.seconds(f))).unwrap()), f)
            }
        }
    }
    #[test]
    fn half_day_source_offset_is_reversible() {
        for fps in [24., 29.97, 59.94, 120.] {
            let tc = Timeline::new(fps, "").unwrap();
            let a = Timeline::new(fps, &tc.format(0.)).unwrap();
            let b = Timeline::new(fps, &tc.format(tc.seconds(tc.day() / 2))).unwrap();
            assert_eq!(a.offset_to(b).unwrap(), -b.offset_to(a).unwrap());
        }
    }
    #[test]
    fn signed_fields_are_not_timecode() {
        let tc = Timeline::new(24., "").unwrap();
        for text in ["+1:00:00:00", "00:00:00:+1", "00:+1:00:00"] {
            assert!(tc.address(text).is_none());
        }
    }
    #[test]
    fn source_and_rollover() {
        let tc = Timeline::new(23.976, "23:59:59:23").unwrap();
        assert_eq!(tc.format(1001. / 24000.), "00:00:00:00");
        assert_eq!(tc.frame(tc.address("00000000").unwrap()), 1);
        assert_eq!(
            Timeline::new(29.97, "01:00:00:00").unwrap().format(60.06),
            "01:01:00:00"
        );
        assert_eq!(
            Timeline::new(29.97, "01:00:00;00").unwrap().format(60.06),
            "01:01:00;02"
        );
        assert!(Timeline::new(0., "").is_none());
    }
}
