//! Frozen player and load functions from v0.1.0 (10f7fc1) for paired timing only.
use lumaplayer::mpv::{Mpv, sys};
use std::path::Path;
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
/// A file-local override avoids carrying a MOV decoder setting into the next item.
pub fn load(m: &Mpv, path: &Path, id: u64) {
    let ext = path.extension().unwrap_or_default().to_string_lossy();
    let opt = if ext.eq_ignore_ascii_case("mov") || ext.eq_ignore_ascii_case("qt") {
        "hwdec=no"
    } else {
        "hwdec=auto-safe"
    };
    m.command(
        id,
        &["loadfile", &path.to_string_lossy(), "replace", "-1", opt],
    );
}
