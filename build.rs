#[path = "assets/win_resource.rs"]
mod win_resource;
use std::{env, fmt::Write, fs, path::PathBuf};
fn main() {
    let dest = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        win_resource::embed(&dest);
    }
    // Read pinned upstream typography stacks and timing directly.
    let path = "src/argus/theme.json";
    println!("cargo:rerun-if-changed={path}");
    let json = fs::read_to_string(path).unwrap();
    let mut out = String::new();
    for (name, key) in [("MED", "t-med"), ("SLOW", "t-slow")] {
        let value = json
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
    for role in ["sans", "mono", "display"] {
        let fonts = json
            .split_once(&format!("\"{role}\": ["))
            .unwrap()
            .1
            .split_once(']')
            .unwrap()
            .0;
        writeln!(out, "pub const {}:&[&str]=&[{fonts}];", role.to_uppercase()).unwrap();
    }
    // The logo is a deliberately restricted SVG: closed absolute cubic paths.
    println!("cargo:rerun-if-changed=assets/PvPlayer.svg");
    let svg = fs::read_to_string("assets/PvPlayer.svg").unwrap();
    for (i, shape) in svg.split(" d=\"").skip(1).enumerate() {
        let path = shape.split('"').next().unwrap();
        for (j, part) in path.split('Z').filter(|p| !p.trim().is_empty()).enumerate() {
            let n = part
                .split_whitespace()
                .filter(|p| *p != "M" && *p != "C")
                .map(|x| x.parse::<i16>().expect("SVG path coordinate"))
                .collect::<Vec<_>>();
            assert_eq!(n.len() % 6, 2);
            writeln!(out, "pub const MARK_{i}_{j}: &[i16]=&{n:?};").unwrap();
        }
    }
    fs::write(dest.join("palette.rs"), out).unwrap();
}
