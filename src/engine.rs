//! Policy shared by the native player and the renderer acceptance test.
use crate::mpv::{Mpv, Value, sys};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Backdrop {
    #[default]
    Tiles,
    Black,
    White,
    Green,
}
impl Backdrop {
    pub const ALL: [Self; 4] = [Self::Tiles, Self::Black, Self::White, Self::Green];
    pub fn label(self) -> &'static str {
        match self {
            Self::Tiles => "棋盘格",
            Self::Black => "黑色",
            Self::White => "白色",
            Self::Green => "绿色",
        }
    }
    pub fn apply(self, mpv: &Mpv) {
        let color = match self {
            Self::White => "#ffffff",
            Self::Green => "#00ff00",
            _ => "#000000",
        };
        mpv.set("background-color", &Value::Str(color.into()));
        mpv.set(
            "background",
            &Value::Str(
                if self == Self::Tiles {
                    "tiles"
                } else {
                    "color"
                }
                .into(),
            ),
        );
    }
}
pub fn player(host: isize, test: bool) -> Result<Mpv, String> {
    let api = sys::api().map_err(ToString::to_string)?;
    let id = host.to_string();
    let mut opts = vec![
        ("config", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("osc", "no"),
        ("input-default-bindings", "no"),
        ("input-vo-keyboard", "no"),
        ("input-cursor", "no"),
        ("drag-and-drop", "no"),
        ("vo", "gpu-next,gpu"),
        ("wid", id.as_str()),
        ("idle", "yes"),
        ("keep-open", "yes"),
        ("hwdec", "auto-safe"),
        ("hwdec-codecs", "h264,hevc,vp9,av1,vc1,vp8"),
        ("hwdec-extra-frames", "2"),
        ("vd-lavc-threads", "2"),
        ("demuxer-max-bytes", "160MiB"),
        ("demuxer-max-back-bytes", "80MiB"),
        ("demuxer-readahead-secs", "1.5"),
        ("demuxer-seekable-cache", "yes"),
        ("cache-pause-initial", "no"),
        ("hr-seek-framedrop", "yes"),
        ("target-colorspace-hint", "auto"),
        ("hdr-compute-peak", "auto"),
        ("tone-mapping", "auto"),
        ("gamut-mapping-mode", "perceptual"),
        ("dither-depth", "auto"),
        ("volume", "75"),
        ("volume-max", "100"),
        ("osd-level", "1"),
        ("background", "tiles"),
        ("background-tile-size", "16"),
        ("background-tile-color-0", "#555860"),
        ("background-tile-color-1", "#858894"),
        ("sub-auto", "exact"),
        ("audio-fallback-to-null", "yes"),
    ];
    if test {
        opts.extend([("ao", "null"), ("pause", "yes")]);
    }
    let core = Mpv::new(api, &opts)?;
    core.request_log_messages(if test { "warn" } else { "error" });
    Ok(core)
}
/// Gate hardware decoding by codec, not container. Preserve software alpha paths.
pub fn load(m: &Mpv, path: &Path, id: u64) {
    m.command(id, &["loadfile", &path.to_string_lossy(), "replace"]);
}
pub fn alpha_format(pix: &str) -> bool {
    let p = pix.to_ascii_lowercase();
    [
        "yuva", "gbrap", "rgba", "bgra", "argb", "abgr", "ya8", "ya16", "ayuv", "vuya",
    ]
    .iter()
    .any(|x| p.starts_with(x))
}
pub fn clock(t: f64) -> String {
    let s = t.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn common_pixel_formats() {
        for p in ["yuva444p12le", "argb", "rgba", "gbrap10le"] {
            assert!(alpha_format(p))
        }
        for p in ["yuv420p", "yuv444p12le", "rgb0", "bgr0", "nv12", ""] {
            assert!(!alpha_format(p))
        }
    }
    #[test]
    fn displayed_time() {
        assert_eq!(clock(-0.1), "00:00");
        assert_eq!(clock(3599.9), "59:59");
        assert_eq!(clock(3600.3), "1:00:00")
    }
}
