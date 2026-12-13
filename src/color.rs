use crate::mpv::{Mpv, Value};
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Profile {
    #[default]
    Auto,
    Studio,
    Icc,
    Hdr,
}
impl Profile {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Studio, Self::Icc, Self::Hdr];
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自动匹配",
            Self::Studio => "Rec.709 · SDR",
            Self::Icc => "系统 ICC · SDR",
            Self::Hdr => "HDR10 · PQ",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::Auto => "自动匹配显示设备（推荐）",
            Self::Studio => "SDR 审片    Rec.709 / BT.1886 / 100 nit",
            Self::Icc => "SDR 校色    使用系统显示器 ICC",
            Self::Hdr => "HDR10 输出    BT.2020 / PQ / 1000 nit（仅 HDR 屏）",
        }
    }
    pub fn apply(self, m: &Mpv) {
        let (prim, trc, peak, hint) = match self {
            Self::Auto => ("auto", "auto", "auto", "auto"),
            Self::Studio => ("bt.709", "bt.1886", "100", "no"),
            Self::Icc => ("auto", "auto", "auto", "no"),
            Self::Hdr => ("bt.2020", "pq", "1000", "yes"),
        };
        // Reset all overrides when returning to Auto. ICC takes precedence over manual targets.
        for (key, value) in [
            (
                "icc-profile-auto",
                if self == Self::Icc { "yes" } else { "no" },
            ),
            ("target-prim", prim),
            ("target-trc", trc),
            ("target-peak", peak),
            ("target-colorspace-hint", hint),
        ] {
            m.set(key, &Value::Str(value.to_owned()))
        }
    }
}
