//! Frozen v0.2.0 engine settings.
use pvplayer::mpv::{Mpv, sys};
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
