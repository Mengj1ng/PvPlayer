//! pvcheck --generate <folder> builds the source charts and a probe template.
//! pvcheck <measurement.csv> accepts absolute XYZ, in cd/m², for all 64 patches.
use pvplayer::quality::*;
use std::{env, fs, io::Write, path::Path};
fn generate(root: &Path) -> Result<(), Box<dyn std::error::Error>> {
    fs::create_dir_all(root)?;
    for (mode, name) in MODES.iter().enumerate() {
        let mut file =
            std::io::BufWriter::new(fs::File::create_new(root.join(format!("{name}.yuv")))?);
        for ch in 0..3 {
            for j in 0..8 {
                let mut line = vec![];
                for i in 0..8 {
                    let v = patch(mode, 8 * j + i)[ch].to_le_bytes();
                    for _ in 0..80 {
                        line.extend(v);
                    }
                }
                for _ in 0..45 {
                    file.write_all(&line)?;
                }
            }
        }
        file.flush()?;
    }
    let mut out = fs::File::create_new(root.join("meter.csv"))?;
    writeln!(out, "id,X,Y,Z")?;
    for i in 0..COUNT {
        writeln!(out, "{i},,,")?;
    }
    Ok(())
}
fn measure(data: &str, mode: usize) -> Result<(), Box<dyn std::error::Error>> {
    let mut seen = [false; COUNT];
    let mut total = 0.;
    let mut peak = 0f64;
    let mut lines = data.trim_start_matches('\u{feff}').lines();
    if lines.next() != Some("id,X,Y,Z") {
        return Err("expected id,X,Y,Z header".into());
    }
    println!("id,deltaE00,reference_Y,measured_Y");
    for line in lines {
        let mut cells = line.split(',').map(str::trim);
        let id: usize = cells.next().ok_or("id")?.parse()?;
        if id >= COUNT || seen[id] {
            return Err("duplicate or invalid patch".into());
        }
        seen[id] = true;
        let mut value = [0f64; 3];
        for v in &mut value {
            *v = cells.next().ok_or("missing XYZ")?.parse()?;
            if !v.is_finite() || *v < 0. || *v > 20000. {
                return Err("invalid absolute XYZ".into());
            }
        }
        if cells.next().is_some() {
            return Err("extra column".into());
        }
        let target = xyz(reference(mode, id));
        let diff = delta(lab(target), lab(value));
        total += diff;
        peak = peak.max(diff);
        println!("{id},{diff:.4},{:.6},{:.6}", target[1], value[1]);
    }
    if seen.contains(&false) {
        return Err("incomplete probe measurement set".into());
    }
    eprintln!(
        "Rec.709 D65 100 cd/m²   mean dE00={:.4}   max={peak:.4}",
        total / COUNT as f64
    );
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = env::args_os().collect();
    match a.len() {
        3 if a[1] == "--generate" => generate(Path::new(&a[2])),
        2 => measure(&fs::read_to_string(&a[1])?, 0),
        3 if a[1] == "--full" => measure(&fs::read_to_string(&a[2])?, 1),
        _ => Err("PvCheck [--full] <meter.csv>   or   PvCheck --generate <new folder>".into()),
    }
}
