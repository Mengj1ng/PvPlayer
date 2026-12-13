// Generate the player palette from the pinned Argus design tokens. No runtime JSON parser.
use std::{env, fmt::Write, fs, path::PathBuf};
fn main() {
    let path = "src/argus/theme.json";
    println!("cargo:rerun-if-changed={path}");
    let json = fs::read_to_string(path).unwrap();
    let (common, dark) = json.split_once("\"dark\": {").unwrap();
    let mut out = String::new();
    for (name, key) in [
        ("BAR", "window-bg"),
        ("ACCENT", "accent"),
        ("ON", "on-accent"),
        ("INK", "ink"),
        ("DIM", "ink-2"),
        ("FAINT", "ink-3"),
        ("FLOOR", "monitor-floor"),
        ("DANGER", "danger"),
    ] {
        let text = dark.split_once(&format!("\"{key}\": \"#")).unwrap().1;
        let rgb = u32::from_str_radix(&text[..6], 16).unwrap();
        writeln!(out, "pub const {name}:u32 = 0x{rgb:06x};").unwrap();
    }
    for (name, key) in [("MED", "t-med"), ("SLOW", "t-slow")] {
        let value = common
            .split_once(&format!("\"{key}\": \""))
            .unwrap()
            .1
            .split_once("ms")
            .unwrap()
            .0
            .parse::<u32>()
            .unwrap();
        writeln!(out, "pub const {name}:f32 = {value}.0;").unwrap();
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("palette.rs"),
        out,
    )
    .unwrap();
}
