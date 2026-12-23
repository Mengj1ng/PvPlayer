use super::*;
use windows_sys::Win32::System::{DataExchange::*, Memory::*};

pub fn double(last: Option<u32>, now: u32, system: u32) -> bool {
    last.is_some_and(|t| now.wrapping_sub(t) <= system.min(280))
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scale {
    Earlier,
    Out,
    #[default]
    Fit,
    In,
    Later,
}
#[derive(Default, Clone, Copy)]
pub struct Ruler {
    pub visible: bool,
    generation: u64,
    level: u8,
    start: f64,
    browsing: bool,
}
impl Ruler {
    pub fn height(self) -> i32 {
        if self.visible { 30 } else { 0 }
    }
    fn factor(self) -> f64 {
        2f64.powi(self.level.into())
    }
    pub fn zoomed(self) -> bool {
        self.level != 0
    }
    pub fn strip(self, source: &[u8], len: usize, out: &mut Vec<u8>) {
        out.clear();
        let colors = source.as_chunks::<4>().0;
        if colors.is_empty() {
            return;
        }
        for i in 0..len {
            let t = self.at((i as f64 + 0.5) / len as f64);
            let index = ((t * colors.len() as f64) as usize).min(colors.len() - 1);
            out.extend(colors[index]);
        }
    }
    pub fn at(self, local: f64) -> f64 {
        (self.start + local / self.factor()).clamp(0., 1.)
    }
    pub fn local(self, source: f64) -> f64 {
        (source - self.start) * self.factor()
    }
    pub fn sync(&mut self, generation: u64, visible: bool, playhead: Option<f64>) {
        if self.generation != generation || !visible {
            *self = Self {
                generation,
                visible,
                ..Self::default()
            };
        }
        self.visible = visible;
        if self.level > 0
            && let Some(t) = playhead
        {
            if self.contains(t) {
                self.browsing = false;
            } else if !self.browsing {
                self.center(t);
            }
        }
    }
    pub fn contains(self, t: f64) -> bool {
        (0.0..=1.0).contains(&self.local(t))
    }
    pub fn follow(&mut self) {
        self.browsing = false;
    }
    fn center(&mut self, t: f64) {
        let width = 1. / self.factor();
        self.start = (t - width / 2.).clamp(0., 1. - width);
    }
    pub fn change(&mut self, op: Scale, t: f64, frames: f64) {
        let old = self.level;
        let anchor = if self.contains(t) { t } else { self.at(0.5) };
        match op {
            Scale::Fit => self.level = 0,
            Scale::In if self.level < 24 && frames / self.factor() >= 16. => self.level += 1,
            Scale::Out => self.level = self.level.saturating_sub(1),
            Scale::Earlier | Scale::Later => {
                let delta = if op == Scale::Earlier { -0.3 } else { 1.3 };
                self.center(self.at(delta));
                self.browsing = !self.contains(t);
            }
            _ => {}
        }
        if old != self.level {
            self.center(anchor);
            self.browsing = !self.contains(t);
        }
    }
}
fn step(min: f64, rate: u64) -> u64 {
    let rate = rate.max(1);
    for n in [
        1, 2, 3, 4, 5, 6, 8, 10, 12, 15, 20, 24, 25, 30, 40, 50, 60, 100, 120,
    ] {
        if n as f64 >= min && rate.is_multiple_of(n) {
            return n;
        }
    }
    for seconds in [
        1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 14400, 28800,
    ] {
        let n = seconds * rate;
        if n as f64 >= min {
            return n;
        }
    }
    min.ceil() as u64
}
impl View {
    pub fn paint_ruler(&mut self, c: &Canvas, s: &Session, r: R) {
        if !self.ruler.visible || r.2 < 160 || s.st.dur <= 0. {
            return;
        }
        let R(x, y, w, h) = r;
        let z = self.ruler;
        let tc =
            s.st.timeline()
                .map(|tc| if self.tc_mode == 2 { tc } else { tc.relative() });
        let fps = tc.map_or(1., |t| t.rate());
        let total = s.st.dur * fps;
        if !total.is_finite() || total <= 0. {
            return;
        }
        let visible = total / z.factor();
        let unit = w as f64 / visible;
        let text_width = c.text_width(
            if fps >= 100. {
                "00:00:00:000"
            } else {
                "00:00:00:00"
            },
            11,
            true,
        ) + 8;
        let major = step((text_width + 18) as f64 / unit, fps.round() as u64).max(1);
        let div = [10, 8, 6, 5, 4, 3, 2, 1]
            .into_iter()
            .find(|&d| major.is_multiple_of(d) && unit * (major / d) as f64 >= 6.)
            .unwrap_or(1);
        let minor = major / div;
        let first = z.start * total;
        let left = (first / minor as f64).ceil() as u64;
        let end = x + w;
        let mut right = end;
        for (op, label, width) in [
            (Scale::In, "+".into(), 26),
            (
                Scale::Fit,
                if z.level == 0 {
                    "1×".into()
                } else {
                    format!("{}×", 1u32 << z.level)
                },
                if z.level > 9 { 64 } else { 44 },
            ),
            (Scale::Out, "−".into(), 26),
            (Scale::Later, "›".into(), 24),
            (Scale::Earlier, "‹".into(), 24),
        ] {
            if matches!(op, Scale::Later | Scale::Earlier) && z.level == 0 {
                continue;
            }
            right -= width;
            let b = R(right, y + 1, width, 21);
            let fg = self.button(c, b, TimeScale(op), false);
            c.raw_text(b, &label, if op == Scale::Fit { 11 } else { 15 }, fg, true);
        }
        let mut prev = x - text_width;
        for j in 0..=(w / 5 + 2) as u64 {
            let Some(f) = left
                .checked_add(j)
                .and_then(|index| index.checked_mul(minor))
            else {
                break;
            };
            let px = x + ((f as f64 - first) * unit).round() as i32;
            if px > end || f as f64 > total {
                break;
            }
            let main = f.is_multiple_of(major);
            let high = if main { 7 } else { 3 };
            c.rect(
                R(px, y + h - high, 1, high),
                if main { c.p.dim } else { c.p.track },
            );
            let lx = (px - text_width / 2).max(x).max(prev + 4);
            if main && lx + text_width < right && lx >= prev + 4 {
                let label = tc.map_or_else(
                    || pvplayer::engine::clock(f as f64),
                    |t| t.format(t.seconds(f)),
                );
                c.mono(R(lx, y + 1, text_width, 20), &label, 11, c.p.dim, true);
                prev = lx + text_width;
            }
        }
        if prev == x - text_width && x + text_width <= right {
            let f = first.ceil();
            let px = x + ((f - first) * unit).round() as i32;
            if px <= end && f <= total {
                let label = tc.map_or_else(
                    || pvplayer::engine::clock(f),
                    |t| t.format(t.seconds(f as u64)),
                );
                c.mono(
                    R(px.min(right - text_width), y + 1, text_width, 20),
                    &label,
                    11,
                    c.p.dim,
                    false,
                );
                c.rect(R(px, y + h - 7, 1, 7), c.p.dim);
            }
        }
    }
}
impl App {
    pub fn magnet(&self, t: f64) -> f64 {
        let s = &self.session;
        let Some(tc) = s.st.timeline() else {
            return t;
        };
        let Some((r, _)) = self.v.hits.iter().find(|(_, op)| *op == Seek) else {
            return t;
        };
        let radius = s.st.dur / self.v.ruler.factor() * 8. / r.2.max(1) as f64;
        let k = s.studio.cuts.partition_point(|x| *x < t);
        s.studio.cuts[k.saturating_sub(1)..(k + 1).min(s.studio.cuts.len())]
            .iter()
            .copied()
            .chain(s.st.a)
            .chain(s.st.b)
            .chain(
                s.notes
                    .items
                    .iter()
                    .flat_map(|n| [tc.seconds(n.frame), tc.seconds(n.end)]),
            )
            .filter(|v| (*v - t).abs() <= radius)
            .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()))
            .unwrap_or(t)
    }
    pub fn copy_stamp(&mut self, frame: bool) {
        let st = &self.session.st;
        let Some(tc) = st.timeline() else {
            self.session.notice = Some("当前媒体没有有效帧率".into());
            return;
        };
        let t = st.clamp(st.time());
        let text = if frame {
            tc.frame(t).to_string()
        } else if self.v.tc_mode == 2 {
            tc.relative().format(t)
        } else {
            tc.format(t)
        };
        let utf = wide(text.clone());
        let ok = unsafe {
            let mem = GlobalAlloc(GMEM_MOVEABLE, utf.len() * 2);
            if mem.is_null() {
                false
            } else {
                let ptr = GlobalLock(mem).cast::<u16>();
                let mut copied = false;
                if !ptr.is_null() {
                    ptr.copy_from_nonoverlapping(utf.as_ptr(), utf.len());
                    GlobalUnlock(mem);
                    if OpenClipboard(self.win) != 0 {
                        copied = EmptyClipboard() != 0 && !SetClipboardData(13, mem).is_null();
                        CloseClipboard();
                    }
                }
                if !copied {
                    windows_sys::Win32::Foundation::GlobalFree(mem);
                }
                copied
            }
        };
        self.session.notice = Some(if ok {
            format!("{}  {}", locale::tr("已复制"), text)
        } else {
            "剪贴板不可用".into()
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn double_boundary() {
        assert!(double(Some(u32::MAX - 15), 12, 500));
        assert!(!double(Some(4), 285, 500));
        assert!(!double(Some(0), 201, 200));
    }
    #[test]
    fn deep_zoom_keeps_cut_at_source_time() {
        let mut z = Ruler::default();
        for _ in 0..9 {
            z.change(Scale::In, 0.4, 6000.);
        }
        let mut pixels = vec![0; 768 * 4];
        pixels[307 * 4..].fill(255);
        let mut out = vec![];
        z.strip(&pixels, 1000, &mut out);
        assert_eq!(out.len(), 4000);
        assert_eq!(out.iter().position(|&p| p == 255), Some(367 * 4));
    }
    #[test]
    fn pan_keeps_view_until_locating_and_switch_resets_it() {
        let mut z = Ruler::default();
        z.sync(7, true, None);
        for _ in 0..2 {
            z.change(Scale::In, 0.5, 6000.);
        }
        assert!((z.local(0.4) - 0.1).abs() < 1e-9 && !z.contains(0.9));
        z.change(Scale::Later, 0.5, 6000.);
        z.sync(7, true, Some(0.501));
        let center = z.at(0.5);
        assert!(!z.contains(0.501));
        z.change(Scale::In, 0.501, 6000.);
        assert_eq!(z.at(0.5), center);
        z.follow();
        z.sync(7, true, Some(0.12));
        assert!(z.contains(0.12));
        z.sync(8, true, None);
        assert_eq!(z.at(0.3), 0.3);
    }
    proptest::proptest! {
        #[test]
        fn zoom_maps_both_directions(pos in 0f64..1.,local in 0f64..1.,frames in 10f64..20000000.,level in 0..26){
            let mut ruler=Ruler::default();
            ruler.sync(1,true,None);
            for _ in 0..level{ruler.change(Scale::In,pos,frames);}
            proptest::prop_assert!((0.0..=1.0).contains(&ruler.local(pos)));
            for op in [Scale::Earlier,Scale::Later,Scale::Out,Scale::Fit]{
                ruler.change(op,pos,frames);
                proptest::prop_assert!((ruler.local(ruler.at(local))-local).abs()<1e-8);
                proptest::prop_assert!(ruler.at(0.)<ruler.at(1.));
            }
            proptest::prop_assert_eq!(ruler.at(local),local);
        }
        #[test]
        fn entire_clip_remains_addressable(width in 1i32..8192, x in -8192i32..16384) {
            let mut view = View::default();
            view.hits.push((R(16, 10, width, 22), Seek));
            view.mouse = (16 + x, 20);
            let u = view.fraction(Seek);
            proptest::prop_assert!((u * width as f64 - x.clamp(0, width) as f64).abs() < 1e-9);
        }
    }
}
