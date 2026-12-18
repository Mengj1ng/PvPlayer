//! Select the input colour space once, from the header already parsed for the
//! first frame. Do not guess primaries from RGB values, the filename or codec.
//! https://github.com/AcademySoftwareFoundation/ColorInterop/tree/main/Recommendations/04_OpenEXRFiles
use exr::meta::{
    attribute::{AttributeValue, Chromaticities},
    header::Header,
};

pub const NAMES: [&str; 6] = [
    "Rec.709",
    "ACEScg",
    "ACES2065-1",
    "P3-D65",
    "Rec.2020",
    "Adobe RGB",
];
// Preserve the numeric codes of the three existing manual choices in settings.
pub const AUTO: usize = 3;
pub const OPTIONS: &[&str] = &[
    NAMES[0], NAMES[1], NAMES[2], "自动", NAMES[3], NAMES[4], NAMES[5],
];
const D65: [f32; 2] = [0.3127, 0.3290];
const D60: [f32; 2] = [0.32168, 0.33767];
const XY: [[[f32; 2]; 4]; 6] = [
    [[0.640, 0.330], [0.300, 0.600], [0.150, 0.060], D65],
    [[0.713, 0.293], [0.165, 0.830], [0.128, 0.044], D60],
    [[0.7347, 0.2653], [0.0, 1.0], [0.0001, -0.077], D60],
    [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060], D65],
    [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046], D65],
    [[0.640, 0.330], [0.210, 0.710], [0.150, 0.060], D65],
];

fn primaries(c: Chromaticities) -> Option<usize> {
    let xy = [c.red, c.green, c.blue, c.white].map(|v| [v.x(), v.y()]);
    XY.iter().position(|reference| {
        xy.iter()
            .flatten()
            .zip(reference.iter().flatten())
            .all(|(a, b)| (a - b).abs() <= 0.0005)
    })
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    #[default]
    Assumed,
    Id,
    Chroma,
    Manual,
    Unknown,
    Conflicting,
}
impl Origin {
    pub fn label(self) -> &'static str {
        match self {
            Self::Id => "ID",
            Self::Chroma => "xy",
            Self::Manual => "手动",
            Self::Assumed => "推定",
            Self::Unknown => "未识别",
            Self::Conflicting => "标记冲突",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Source {
    pub prim: usize,
    pub srgb: bool,
    pub origin: Origin,
}
impl Source {
    pub fn header(h: &Header) -> Self {
        let id = h
            .shared_attributes
            .other
            .iter()
            .chain(h.own_attributes.other.iter())
            .find_map(|(name, attr)| match attr {
                AttributeValue::Text(v) if name == "colorInteropID" => Some(v.to_string()),
                _ => None,
            });
        Self::resolve(id.as_deref(), h.shared_attributes.chromaticities)
    }
    fn resolve(id: Option<&str>, c: Option<Chromaticities>) -> Self {
        let xy = c.and_then(primaries);
        let id = id.map(str::trim).filter(|v| !matches!(*v, "" | "unknown"));
        let named = match id {
            Some("lin_rec709_scene") => Some((0, false)),
            Some("lin_ap1_scene") => Some((1, false)),
            Some("lin_ap0_scene") => Some((2, false)),
            Some("lin_p3d65_scene") => Some((3, false)),
            Some("lin_rec2020_scene") => Some((4, false)),
            Some("lin_adobergb_scene") => Some((5, false)),
            Some("srgb_rec709_scene") => Some((0, true)),
            Some("srgb_ap1_scene") => Some((1, true)),
            Some("srgb_p3d65_scene") => Some((3, true)),
            _ => None,
        };
        if let Some((prim, srgb)) = named {
            let conflict = c.is_some() && xy != Some(prim);
            return Self {
                prim,
                srgb,
                origin: if conflict {
                    Origin::Conflicting
                } else {
                    Origin::Id
                },
            };
        }
        Self {
            prim: xy.unwrap_or_default(),
            srgb: false,
            origin: if id.is_some() || c.is_some() && xy.is_none() {
                Origin::Unknown
            } else if xy.is_some() {
                Origin::Chroma
            } else {
                Origin::Assumed
            },
        }
    }
    pub fn apply(self, choice: usize) -> Self {
        if choice == AUTO {
            return self;
        }
        let prim = if choice > AUTO { choice - 1 } else { choice };
        Self {
            prim,
            srgb: self.srgb,
            origin: Origin::Manual,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use exr::prelude::Vec2;
    fn coordinates(i: usize) -> Chromaticities {
        let [red, green, blue, white] = XY[i].map(|[x, y]| Vec2(x, y));
        Chromaticities {
            red,
            green,
            blue,
            white,
        }
    }
    #[test]
    fn order_id_then_xy_then_assumption_with_manual_override() {
        for (i, name) in NAMES.iter().enumerate() {
            let c = coordinates(i);
            let tag = Source::resolve(None, Some(c));
            assert_eq!(tag.prim, i);
            assert_eq!(tag.origin, Origin::Chroma);
            assert_eq!(tag.apply(AUTO), tag);
            let entry = OPTIONS.iter().position(|n| n == name).unwrap();
            assert_eq!(Source::default().apply(entry).prim, i);
        }
        let a = Source::resolve(Some("lin_ap1_scene"), Some(coordinates(0)));
        assert_eq!(a.prim, 1);
        assert_eq!(a.origin, Origin::Conflicting);
        assert_eq!(a.apply(0).prim, 0);
        assert_eq!(a.apply(0).origin, Origin::Manual);
        assert_eq!(Source::resolve(None, None), Source::default());
        assert_eq!(
            Source::resolve(Some("log_custom"), None).origin,
            Origin::Unknown
        );
        let mut c = coordinates(3);
        c.white = Vec2(f32::NAN, 0.3);
        assert_eq!(Source::resolve(None, Some(c)).origin, Origin::Unknown);
        assert!(Source::resolve(Some("srgb_rec709_scene"), None).srgb);
    }
}
