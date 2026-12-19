use super::*;
use windows_sys::Win32::System::{DataExchange::*, Memory::*};

pub fn double(last: Option<u32>, now: u32, system: u32) -> bool {
    last.is_some_and(|t| now.wrapping_sub(t) <= system.min(280))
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
        let radius = s.st.dur * 8. / r.2.max(1) as f64;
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
