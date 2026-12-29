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
        let tiles = self == Self::Tiles;
        let color = match self {
            Self::White => "#ffffff",
            Self::Green => "#00ff00",
            _ => "#000000",
        };
        for (key, v) in [
            (
                "background-tile-color-0",
                if tiles { "#555860" } else { "#000000" },
            ),
            (
                "background-tile-color-1",
                if tiles { "#858894" } else { "#000000" },
            ),
            (
                "border-background",
                if matches!(self, Self::White | Self::Green) {
                    "tiles"
                } else {
                    "color"
                },
            ),
            ("background-color", color),
            ("background", if tiles { "tiles" } else { "color" }),
        ] {
            mpv.set(key, &Value::Str(v.into()));
        }
    }
}
fn player_options(id: &str, test: bool) -> Vec<(&'static str, &str)> {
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
        ("wid", id),
        ("idle", "yes"),
        ("keep-open", "yes"),
        ("hwdec", "auto-safe"),
        ("hwdec-codecs", "h264,hevc,vp9,av1,vc1,vp8"),
        ("hwdec-extra-frames", "2"),
        // Keep CPU decoding adaptive, including when hardware decoding falls back.
        // A global two-thread cap misses the 16.7 ms budget on 4K60 ProRes HQ.
        ("vd-lavc-threads", "0"),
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
        ("border-background", "color"),
        ("background-color", "#000000"),
        ("background-tile-size", "16"),
        ("background-tile-color-0", "#555860"),
        ("background-tile-color-1", "#858894"),
        ("sub-auto", "exact"),
        ("audio-fallback-to-null", "yes"),
    ];
    if test {
        opts.extend([("ao", "null"), ("pause", "yes")]);
    }
    opts
}
pub fn player(host: isize, test: bool) -> Result<Mpv, String> {
    let api = sys::api().map_err(ToString::to_string)?;
    let id = host.to_string();
    let core = Mpv::new(api, &player_options(&id, test))?;
    core.request_log_messages(if test { "warn" } else { "error" });
    Ok(core)
}
/// Gate hardware decoding by codec, not container. Preserve software alpha paths.
pub fn transport(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        matches!(
            e.to_string_lossy().to_ascii_lowercase().as_str(),
            "ts" | "mts" | "m2ts" | "m2t" | "trp" | "tod"
        )
    })
}
pub fn load(m: &Mpv, path: &Path, id: u64) {
    load_video(m, path, id, false);
}

pub fn load_video(m: &Mpv, path: &Path, id: u64, software: bool) {
    load_with_readahead(m, path, id, software, None);
}

#[derive(Clone, Copy, Debug)]
pub struct MovieBuffer {
    pub packets_mib: u32,
    pub frames: u32,
    pub frames_mib: u32,
    pub slices: bool,
}

pub fn load_with_readahead(
    m: &Mpv,
    path: &Path,
    id: u64,
    software: bool,
    disk_ahead: Option<(&str, bool)>,
) {
    load_buffered(m, path, id, software, disk_ahead, None)
}

pub fn load_buffered(
    m: &Mpv,
    path: &Path,
    id: u64,
    software: bool,
    disk_ahead: Option<(&str, bool)>,
    buffered: Option<MovieBuffer>,
) {
    // Explicit software decoding must retain program discovery and the
    // longer probe window. Keep all overrides local to this one file.
    let mut opts = Vec::new();
    let ahead;
    if let Some((seconds, hdd)) = disk_ahead {
        // File-local: do not carry a slow drive's policy into a sequence,
        // another player, or the next file on a different volume.
        ahead = format!("demuxer-readahead-secs={seconds}");
        opts.push(ahead.as_str());
        if hdd && buffered.is_none() {
            opts.extend([
                "demuxer-hysteresis-secs=2",
                "demuxer-hysteresis-bytes=33554432",
            ]);
        }
    }
    let (max, frame_count, frame_bytes);
    if let Some(plan) = buffered {
        // Refill continuously. Watermarks tuned for inter-frame clips can
        // translate into less than one frame on a 4K alpha stream.
        max = format!("demuxer-max-bytes={}MiB", plan.packets_mib);
        opts.extend([
            max.as_str(),
            "stream-buffer-size=2MiB",
            "cache-pause-wait=0.06",
        ]);
        if plan.slices {
            // Decode ProRes slices in parallel without first reading a
            // whole thread pool's worth of compressed frames from disk.
            opts.push("vd-lavc-o=thread_type=slice");
        }
        if plan.frames > 0 {
            // Only CineForm. Keep the decoder queue bounded in both frames
            // and bytes. Direct rendering can pin every queued frame on GPU.
            frame_count = format!("vd-queue-max-samples={}", plan.frames);
            frame_bytes = format!("vd-queue-max-bytes={}MiB", plan.frames_mib);
            opts.extend([
                "vd-lavc-threads=4",
                "vd-lavc-dr=no",
                "vd-queue-enable=yes",
                frame_count.as_str(),
                frame_bytes.as_str(),
                "vd-queue-max-secs=0",
            ]);
        }
    }
    if software {
        opts.push("hwdec=no");
    }
    if transport(path) {
        opts.extend([
            "demuxer-lavf-probesize=16777216",
            "demuxer-lavf-analyzeduration=10",
            "demuxer-lavf-o=scan_all_pmts=yes",
        ]);
    }
    if opts.is_empty() {
        m.command(id, &["loadfile", &path.to_string_lossy(), "replace"]);
    } else {
        m.command(
            id,
            &[
                "loadfile",
                &path.to_string_lossy(),
                "replace",
                "-1",
                &opts.join(","),
            ],
        );
    }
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
    proptest::proptest! {
        #[test]
        fn adaptive_prores_for_all_windows(id in 1u64..u64::MAX,test in proptest::bool::ANY){
            let handle=id.to_string();
            let opts=player_options(&handle,test);
            proptest::prop_assert!(opts.contains(&("vd-lavc-threads","0")));
            let codecs=opts.iter().find(|v|v.0=="hwdec-codecs").unwrap().1;
            proptest::prop_assert!(!codecs.split(',').any(|s|s=="prores"||s=="all"));
        }
    }
    #[test]
    fn main_decoder_uses_automatic_threading() {
        for test in [false, true] {
            let options = player_options("42", test);
            let threads = options
                .iter()
                .filter(|(name, _)| *name == "vd-lavc-threads")
                .map(|(_, value)| *value)
                .collect::<Vec<_>>();
            assert_eq!(threads, ["0"]);
        }
    }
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
