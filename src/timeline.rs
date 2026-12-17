use super::*;
use windows_sys::Win32::System::{DataExchange::*, Memory::*};

#[derive(Default, Clone, Copy)]
pub struct Range {
    generation: u64,
    start: f64,
    level: u8,
    wheel: i32,
}
impl Range {
    pub fn sync(&mut self, generation: u64) {
        if self.generation != generation {
            *self = Self {
                generation,
                ..Self::default()
            };
        }
    }
    fn scale(self) -> f64 {
        (1u32 << self.level) as f64
    }
    pub fn absolute(self, u: f64) -> f64 {
        (self.start + u / self.scale()).clamp(0., 1.)
    }
    pub fn relative(self, t: f64) -> f64 {
        (t - self.start) * self.scale()
    }
    fn zoom(&mut self, u: f64, delta: i32) {
        let anchor = self.absolute(u);
        self.wheel += delta;
        self.level = (self.level as i32 + self.wheel / 120).clamp(0, 8) as u8;
        self.wheel %= 120;
        self.start = (anchor - u / self.scale()).clamp(0., 1. - 1. / self.scale());
    }
    pub fn zoomed(&self) -> bool {
        self.level != 0
    }
}

pub fn double(last: Option<u32>, now: u32, system: u32) -> bool {
    last.is_some_and(|t| now.wrapping_sub(t) <= system.min(280))
}
impl App {
    pub fn zoom_time(&mut self, delta: i32) {
        if self.v.drag != Blank {
            return;
        }
        let u = self.v.pointer_fraction(Seek);
        if delta == 0 {
            self.v.timeline = Range::default();
            self.v.timeline.sync(self.session.generation);
        } else {
            self.v.timeline.zoom(u, delta);
        }
        self.session.notice = Some(format!(
            "{}  ×{}    Ctrl+Shift+0",
            locale::tr("时间线"),
            self.v.timeline.scale()
        ));
        self.hide_preview();
        self.refresh();
    }
    pub fn magnet(&self, t: f64) -> f64 {
        let s = &self.session;
        let Some(tc) = s.st.timeline() else {
            return t;
        };
        let Some((r, _)) = self.v.hits.iter().find(|(_, op)| *op == Seek) else {
            return t;
        };
        let radius = s.st.dur * 8. / (r.2.max(1) as f64 * self.v.timeline.scale());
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
    proptest::proptest! {
    #[test] fn cursor_anchor(x in 0.0..1.,events in proptest::collection::vec(-360i32..360,1..80)){
    let mut r=Range::default();
    for d in events {
    let a=r.absolute(x);
    r.zoom(x,d);
    if d>=0 {proptest::prop_assert!((r.absolute(x)-a).abs()<1e-9);}
    proptest::prop_assert!((r.relative(r.absolute(x))-x).abs()<1e-9);
    }
    r.sync(2);proptest::prop_assert_eq!(r.absolute(x),x);
    }
    }
}
