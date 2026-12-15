//! Hidden Win32 host. Samples libmpv's actual output, not the source file.
use pvplayer::{
    engine::{self, Backdrop},
    mpv::{Event, Mpv, Value, sys::*},
    win::wide,
};
use std::{
    path::Path,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn pump(m: &mut Mpv, mut done: impl FnMut(Event) -> bool) {
    let start = Instant::now();
    loop {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        while let Some(e) = m.next_event() {
            match &e {
                Event::Log { prefix, text, .. } => eprintln!("{prefix} {text}"),
                Event::CommandReply { error: Some(e), .. }
                | Event::EndFile { error: Some(e), .. } => panic!("{e}"),
                _ => {}
            }
            if done(e) {
                return;
            }
        }
        assert!(start.elapsed() < Duration::from_secs(12), "mpv timeout");
        std::thread::sleep(Duration::from_millis(4));
    }
}
fn prop(m: &mut Mpv, name: &str) -> String {
    m.get(71, name, MPV_FORMAT_STRING);
    let mut s = String::new();
    pump(m, |e| {
        if let Event::Property { id: 71, value } = e {
            s = value.string().unwrap_or_default().to_string();
            true
        } else {
            false
        }
    });
    s
}
fn grab(m: &mut Mpv, back: Backdrop) -> [i32; 4] {
    back.apply(m);
    // The property replies precede the next window redraw. Let the VO present.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(140) {
        m.get(72, "background", MPV_FORMAT_STRING);
        pump(m, |e| matches!(e, Event::Property { id: 72, .. }));
        std::thread::sleep(Duration::from_millis(10));
    }
    m.command(91, &["screenshot-raw", "window"]);
    let mut shot = Value::None;
    pump(m, |e| {
        if let Event::CommandReply { id: 91, result, .. } = e {
            shot = result;
            true
        } else {
            false
        }
    });
    let n = |p| shot.get(p).unwrap().int().unwrap() as usize;
    let (w, h, stride) = (n("w"), n("h"), n("stride"));
    let Value::Bytes(buf) = shot.get("data").unwrap() else {
        panic!("no pixels")
    };
    let rgb = |x| {
        let off: usize = stride * (h / 2) + 4 * x;
        buf[off..off + 3].iter().map(|b| i32::from(*b)).sum::<i32>() / 3
    };
    [rgb(w / 8), rgb(w / 8 + 16), rgb(w / 2), rgb(w * 7 / 8)]
}

#[test]
#[ignore = "requires libmpv, scripts/fixtures.ps1, Windows desktop and GPU"]
fn desktop_playback() {
    let host = unsafe {
        CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null_mut(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            384,
            216,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    assert!(!host.is_null());
    let mut m = engine::player(host as isize, true).unwrap();
    eprintln!(
        "mpv {} API {}",
        prop(&mut m, "mpv-version"),
        api_version(m.api())
    );
    for name in [
        "alpha-4444.mov",
        "alpha-xq.mov",
        "alpha-qtrle.mov",
        "alpha-png.mov",
        "h264.mov",
        "h264-aac.mp4",
        "hevc.mkv",
        "av1.mkv",
        "vp9.webm",
        "mpeg4.avi",
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("samples")
            .join(name);
        assert!(path.is_file(), "{name}");
        engine::load(&m, &path, 9);
        pump(&mut m, |e| matches!(e, Event::PlaybackRestart));
        let pix = prop(&mut m, "video-params/pixelformat");
        eprintln!(
            "{name} {} {pix} {} {}",
            prop(&mut m, "video-format"),
            prop(&mut m, "current-vo"),
            prop(&mut m, "hwdec-current")
        );
        assert!(!pix.is_empty());
        if name.starts_with("alpha") || name == "h264.mov" {
            let black = grab(&mut m, Backdrop::Black);
            let white = grab(&mut m, Backdrop::White);
            let tiles = grab(&mut m, Backdrop::Tiles);
            eprintln!("black={black:?} white={white:?} tiles={tiles:?}");
            assert!((white[3] - black[3]).abs() < 6);
            if name.starts_with("alpha") {
                assert!(engine::alpha_format(&pix));
                assert!(white[0] - black[0] > 220);
                assert!((12..235).contains(&(white[2] - black[2])));
                assert!((tiles[0] - tiles[1]).abs() > 20);
            } else {
                assert!((white[0] - black[0]).abs() < 6);
            }
        }
        if name.ends_with("mp4") {
            assert_eq!(prop(&mut m, "audio-codec-name"), "aac");
        }
        m.command(81, &["seek", "1.0", "absolute+exact"]);
        pump(&mut m, |e| matches!(e, Event::PlaybackRestart));
        let t = prop(&mut m, "time-pos").parse::<f64>().unwrap();
        assert!((t - 1.).abs() < 0.1, "seek {t}");
        m.command(82, &["frame-step"]);
        pump(&mut m, |e| {
            matches!(
                e,
                Event::PlaybackRestart | Event::CommandReply { id: 82, .. }
            )
        });
        m.set("pause", &Value::Flag(false));
        let deadline = Instant::now() + Duration::from_secs(4);
        while prop(&mut m, "time-pos").parse::<f64>().unwrap() < 1.22 {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(16))
        }
        m.set("pause", &Value::Flag(true));
    }
    drop(m);
    unsafe {
        DestroyWindow(host);
    }
}

fn test_host(w: i32, h: i32) -> *mut std::ffi::c_void {
    let host = unsafe {
        CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null_mut(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            w,
            h,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    assert!(!host.is_null());
    host
}
fn wait_frame(m: &mut Mpv) {
    pump(m, |e| matches!(e, Event::PlaybackRestart));
}
fn sustained(m: &mut Mpv, file: &str) {
    let drops = |m: &mut Mpv| {
        ["frame-drop-count", "decoder-frame-drop-count"]
            .map(|key| prop(m, key).parse::<i64>().expect("drop counter"))
    };
    let before = drops(m);
    let now = Instant::now();
    m.set("pause", &Value::Flag(false));
    let seconds = std::env::var("MPLAYER_SECONDS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(6)
        .clamp(1, 40);
    while now.elapsed() < Duration::from_secs(seconds) {
        let _ = prop(m, "time-pos");
        std::thread::sleep(Duration::from_millis(33));
    }
    m.set("pause", &Value::Flag(true));
    let play = prop(m, "time-pos");
    let wall = now.elapsed().as_secs_f64();
    let after = drops(m);
    assert!(
        (play.parse::<f64>().unwrap() - wall).abs() < 0.4,
        "media time drift: {play} vs {wall}"
    );
    eprintln!(
        "PLAY {file} wall={wall:.3}s media={play}s vo_drop={} decoder_drop={}",
        after[0] - before[0],
        after[1] - before[1]
    );
    assert!(
        after[0] - before[0] <= 6 && after[1] == before[1],
        "{file} exceeded frame loss budget"
    );
}

/// Match the entire source raster. The hidden surface doesn't test the panel or OS compositor.
#[test]
#[ignore = "requires a desktop GPU and the stress fixtures"]
fn full_size() {
    if std::env::var_os("MPLAYER_BENCH").is_none() {
        return;
    }
    for (file, w, h) in [
        ("4k60.mov", 3840, 2160),
        ("8k24.mp4", 7680, 4320),
        ("4k-alpha.mov", 3840, 2160),
    ] {
        let host = test_host(w, h);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("samples/stress")
            .join(file);
        let mut m = engine::player(host as isize, true).unwrap();
        engine::load(&m, &path, 50);
        wait_frame(&mut m);
        let values = [
            "width",
            "height",
            "osd-width",
            "osd-height",
            "hwdec-current",
            "current-vo",
        ]
        .map(|key| prop(&mut m, key));
        eprintln!("SURFACE {file} {values:?}");
        assert_eq!(values[0], w.to_string());
        assert_eq!(values[1], h.to_string());
        assert_eq!(&values[..2], &values[2..4]);
        sustained(&mut m, file);
        drop(m);
        unsafe {
            DestroyWindow(host);
        }
    }
}

#[test]
#[ignore = "set MPLAYER_BENCH=1 with stress fixtures available"]
fn stress() {
    if std::env::var_os("MPLAYER_BENCH").is_none() {
        return;
    }
    let host = test_host(1920, 1080);
    for file in ["4k60.mov", "8k24.mp4", "4k-alpha.mov"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("samples/stress")
            .join(file);
        assert!(path.exists());
        let mut times = vec![];
        let mut jumps = vec![];
        let mut quick = vec![];
        for run in 0..3 {
            let start = Instant::now();
            let mut m = engine::player(host as isize, true).unwrap();
            engine::load(&m, &path, 50);
            wait_frame(&mut m);
            times.push(start.elapsed().as_millis());
            if run < 2 {
                continue;
            }
            let props = [
                "width",
                "height",
                "container-fps",
                "hwdec-current",
                "video-params/pixelformat",
                "video-params/primaries",
                "video-params/gamma",
                "video-target-params/gamma",
                "video-out-params/gamma",
                "time-pos",
                "current-vo",
            ]
            .map(|key| prop(&mut m, key));
            eprintln!("META {file} {props:?}");
            sustained(&mut m, file);
            for mode in ["absolute+keyframes", "absolute+exact"] {
                for target in [17.24, 1.80, 29.50, 8.35, 35.72, 3.22, 13.82, 21.5, 32.37] {
                    let start = Instant::now();
                    m.command(60, &["seek", &target.to_string(), mode]);
                    wait_frame(&mut m);
                    let elapsed = start.elapsed().as_millis();
                    if mode == "absolute+exact" {
                        jumps.push(elapsed);
                        let real = prop(&mut m, "time-pos").parse::<f64>().unwrap();
                        assert!((real - target).abs() < 0.06, "{real} vs {target}");
                    } else {
                        quick.push(elapsed);
                    }
                }
            }
        }
        times.sort();
        jumps.sort();
        quick.sort();
        eprintln!("RESULT {file} first={times:?} key={quick:?} exact={jumps:?}");
    }
    unsafe {
        DestroyWindow(host);
    }
}
#[test]
#[ignore = "set MPLAYER_EXTRA=1 with scripts/extra-fixtures.ps1"]
fn formats() {
    if std::env::var_os("MPLAYER_EXTRA").is_none() {
        return;
    }
    let host = test_host(640, 360);
    let mut m = engine::player(host as isize, true).unwrap();
    for file in [
        "prores422.mov",
        "dnxhr.mxf",
        "cineform.mov",
        "ffv1.mkv",
        "h264.ts",
        "avc-aac.ts",
        "hevc-ac3.m2ts",
        "tv.ts",
        "programs.ts",
        "mpeg2.mpg",
        "mjpeg.avi",
        "wmv2.wmv",
        "hlg10.mkv",
        "hdr10.mp4",
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("samples/extra")
            .join(file);
        engine::load(&m, &path, 52);
        wait_frame(&mut m);
        if matches!(
            file,
            "avc-aac.ts" | "hevc-ac3.m2ts" | "tv.ts" | "programs.ts"
        ) {
            assert_eq!(prop(&mut m, "audio-params/samplerate"), "48000", "{file}");
            if file == "programs.ts" {
                assert_eq!(prop(&mut m, "edition-list/count"), "2");
                m.set("edition", &Value::Int(1));
                wait_frame(&mut m);
                assert_eq!(prop(&mut m, "edition"), "1");
                assert_eq!(prop(&mut m, "audio-params/samplerate"), "48000");
            }
        }
        let props = [
            "video-format",
            "video-params/pixelformat",
            "video-params/primaries",
            "video-params/gamma",
            "video-params/colormatrix",
            "video-params/colorlevels",
            "video-target-params/gamma",
            "video-params/max-luma",
            "video-params/max-cll",
            "metadata/by-key/timecode",
            "video-frame-info/timecode",
            "current-tracks/video/metadata/timecode",
            "video-params/hw-pixelformat",
        ]
        .map(|key| prop(&mut m, key));
        eprintln!("extra {file} {props:?}");
        assert!(!props[0].is_empty());
        if file == "prores422.mov" {
            assert_eq!(props[11], "01:00:00;00");
        }
        if file == "dnxhr.mxf" {
            assert_eq!(props[9], "02:15:10:00");
        }
        if file == "hlg10.mkv" {
            assert_eq!(props[3], "hlg");
        }
        if file == "hdr10.mp4" {
            assert_eq!(props[3], "pq");
            assert_eq!(props[2], "bt.2020");
            assert_eq!(props[8].parse::<f64>().unwrap(), 1000.);
            use pvplayer::color::Profile;
            for profile in [Profile::Studio, Profile::Icc, Profile::Hdr, Profile::Auto] {
                profile.apply(&m);
                std::thread::sleep(Duration::from_millis(90));
                let settings = [
                    "target-trc",
                    "target-prim",
                    "target-peak",
                    "icc-profile-auto",
                    "video-target-params/gamma",
                    "video-target-params/primaries",
                ]
                .map(|k| prop(&mut m, k));
                eprintln!("color {profile:?} {settings:?}");
                if profile == Profile::Studio {
                    assert_eq!(&settings[..4], ["bt.1886", "bt.709", "100", "no"])
                }
                if profile == Profile::Icc {
                    assert_eq!(settings[3], "yes")
                }
                if profile == Profile::Hdr {
                    assert_eq!(&settings[..4], ["pq", "bt.2020", "1000", "no"])
                }
                assert_eq!(
                    settings[0],
                    match profile {
                        Profile::Studio => "bt.1886",
                        Profile::Hdr => "pq",
                        _ => "auto",
                    }
                );
            }
        }
        m.command(90, &["seek", "0.8", "absolute+exact"]);
        wait_frame(&mut m);
        m.set("pause", &Value::Flag(false));
        std::thread::sleep(Duration::from_millis(260));
        assert!(prop(&mut m, "time-pos").parse::<f64>().unwrap() > 0.88);
        m.set("pause", &Value::Flag(true));
    }
    drop(m);
    unsafe {
        DestroyWindow(host);
    }
}
mod baseline;

/// Alternate order to reduce bias from filesystem and driver warmup.
/// A fresh core for each run. No other playback tests should run at the same time.
#[test]
#[ignore = "requires scripts/stress-fixtures.ps1"]
fn paired_timing() {
    if std::env::var_os("MPLAYER_BENCH").is_none() {
        return;
    }
    let host = test_host(1920, 1080);
    for name in ["4k60.mov", "8k24.mp4", "4k-alpha.mov"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("samples/stress")
            .join(name);
        let mut opens = [Vec::new(), Vec::new()];
        let mut jumps = [Vec::new(), Vec::new()];
        let mut quick = [Vec::new(), Vec::new()];
        for round in 0..6 {
            for pass in 0..2 {
                let which = (pass + round) % 2;
                let (create, load) = if which == 0 {
                    (
                        baseline::player as fn(isize, bool) -> Result<Mpv, String>,
                        baseline::load as fn(&Mpv, &Path, u64),
                    )
                } else {
                    (
                        engine::player as fn(isize, bool) -> Result<Mpv, String>,
                        engine::load as fn(&Mpv, &Path, u64),
                    )
                };
                let start = Instant::now();
                let mut m = create(host as isize, true).unwrap();
                load(&m, &path, 90);
                wait_frame(&mut m);
                opens[which].push(start.elapsed().as_millis());
                for (mode, t) in [
                    ("absolute+keyframes", 17.24),
                    ("absolute+exact", 1.80),
                    ("absolute+keyframes", 29.50),
                    ("absolute+exact", 8.35),
                    ("absolute+exact", 35.72),
                ] {
                    let start = Instant::now();
                    m.command(60, &["seek", &t.to_string(), mode]);
                    wait_frame(&mut m);
                    let ms = start.elapsed().as_millis();
                    if mode == "absolute+exact" {
                        jumps[which].push(ms);
                        let real = prop(&mut m, "time-pos").parse::<f64>().unwrap();
                        assert!((real - t).abs() < 0.06)
                    } else {
                        quick[which].push(ms)
                    }
                }
                drop(m);
            }
        }
        for i in 0..2 {
            opens[i].sort();
            quick[i].sort();
            jumps[i].sort();
            eprintln!(
                "PAIR {name} v{} opens={:?} key={:?} exact={:?}",
                if i == 0 {
                    "0.1.0"
                } else {
                    env!("CARGO_PKG_VERSION")
                },
                opens[i],
                quick[i],
                jumps[i]
            );
        }
    }
    unsafe {
        DestroyWindow(host);
    }
}

// Compare the pre-regression and regressed decoder options against the shipping policy.
#[path = "baseline/v02.rs"]
mod v02;
#[test]
#[ignore = "MP_MOTION_FILE should point at a local high-throughput reference clip"]
fn prores_regression() {
    let Some(path) = std::env::var_os("MP_MOTION_FILE") else {
        return;
    };
    let path = Path::new(&path);
    assert!(path.is_file());
    let host = test_host(3840, 2160);
    let mut baseline_drops = None;
    for mode in ["0.1.0", "0.2.0", "candidate"] {
        let start = Instant::now();
        let mut m = match mode {
            "0.1.0" => baseline::player(host as isize, true),
            "0.2.0" => v02::player(host as isize, true),
            _ => engine::player(host as isize, true),
        }
        .unwrap();
        match mode {
            "0.1.0" => baseline::load(&m, path, 41),
            "0.2.0" => m.command(41, &["loadfile", &path.to_string_lossy(), "replace"]),
            _ => engine::load(&m, path, 41),
        }
        wait_frame(&mut m);
        let first = start.elapsed().as_millis();
        let meta = [
            "video-format",
            "width",
            "height",
            "container-fps",
            "hwdec-current",
            "video-params/pixelformat",
            "vd-lavc-threads",
            "osd-width",
            "osd-height",
            "current-vo",
        ]
        .map(|k| prop(&mut m, k));
        let counter = |m: &mut Mpv| {
            ["frame-drop-count", "decoder-frame-drop-count"]
                .map(|k| prop(m, k).parse::<i64>().unwrap())
        };
        let before = counter(&mut m);
        let duration = prop(&mut m, "duration").parse::<f64>().unwrap();
        // Reject small, low-entropy or slow examples that missed the original regression.
        let bps = path.metadata().unwrap().len() as f64 * 8. / duration;
        assert!(bps >= 1e9 && duration >= 12.0, "expected >=1Gb/s, >=12s");
        assert_eq!(&meta[..3], ["prores", "3840", "2160"]);
        assert!((59.9..=60.1).contains(&meta[3].parse::<f64>().unwrap()));
        assert_eq!(&meta[4..6], ["no", "yuv422p10"]);
        assert_eq!(&meta[7..9], ["3840", "2160"]);
        assert_eq!(meta[6], if mode == "0.2.0" { "2" } else { "0" });
        let limit = (duration - 0.1).min(30.);
        eprintln!("PROFILE mode={mode} first={first}ms {meta:?}");
        m.observe(999, "time-pos", MPV_FORMAT_DOUBLE);
        let mut last = 0.;
        let mut gaps = vec![];
        let timer = Instant::now();
        let mut prev = timer;
        let mut startup_drops = None;
        m.set("pause", &Value::Flag(false));
        while timer.elapsed().as_secs_f64() < limit {
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            while let Some(event) = m.next_event() {
                match event {
                    Event::Property { id: 999, value } => {
                        if let Some(t) = value.double()
                            && t > last
                        {
                            if t >= 1. && startup_drops.is_none() {
                                startup_drops = Some(counter(&mut m)[0] - before[0]);
                            }
                            gaps.push(prev.elapsed().as_micros());
                            last = t;
                            prev = Instant::now();
                        }
                    }
                    Event::EndFile { error: Some(e), .. } => panic!("{e}"),
                    _ => (),
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        m.set("pause", &Value::Flag(true));
        let wall = timer.elapsed().as_secs_f64();
        let after = counter(&mut m);
        gaps.sort_unstable();
        let vo = after[0] - before[0];
        let dec = after[1] - before[1];
        let count = gaps.len();
        eprintln!(
            "STARTUP mode={mode} first_second_vo={} time={}",
            startup_drops.unwrap(),
            prop(&mut m, "time-pos")
        );
        assert!(count > 1);
        eprintln!(
            "CLIP mode={mode} elapsed={wall:.3} media={last:.4} samples={count} p95_us={} max_us={} gaps_50ms={} vo_drop={vo} decoder_drop={dec}",
            gaps[count * 95 / 100],
            gaps[count - 1],
            gaps.iter().filter(|&&n| n > 50000).count()
        );
        if mode == "0.1.0" {
            baseline_drops = Some(vo);
        }
        if mode == "candidate" {
            assert!(
                (last - wall).abs() < 0.20,
                "playback drifted from real time"
            );
            assert_eq!(dec, 0, "decoder dropped frames");
            assert!(
                vo <= 6 && vo <= baseline_drops.unwrap() + 3 && vo - startup_drops.unwrap() <= 2,
                "video output regressed: {vo} drops, baseline {baseline_drops:?}"
            );
            assert!(
                gaps[count * 95 / 100] < 25_000 && gaps[count - 1] < 100_000,
                "irregular position updates"
            );
        }
        drop(m);
    }
    unsafe {
        DestroyWindow(host);
    }
}

// Lossless 10-bit digital chart through the production gpu-next path.
// This is an output signal test. Neither the compositor nor the monitor is measured.
#[test]
#[ignore = "requires scripts/reference.ps1 and a Windows GPU"]
fn reference_scopes() {
    use pvplayer::{color::Profile, quality::*};
    use std::fmt::Write;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/charts");
    if !root.exists() {
        return;
    }
    let mut report = String::from("source,id,y10,cb10,cr10,out_r16,out_g16,out_b16,deltaE00\n");
    let win = test_host(640, 360);
    for (mode, name) in MODES.iter().enumerate() {
        let mut m = engine::player(win as isize, true).unwrap();
        Profile::Studio.apply(&m);
        engine::load(&m, &root.join(format!("{name}.mkv")), 3);
        wait_frame(&mut m);
        let info = [
            "video-params/pixelformat",
            "video-params/primaries",
            "video-params/gamma",
            "video-params/colorlevels",
            "video-target-params/gamma",
        ]
        .map(|n| prop(&mut m, n));
        eprintln!("CHART {name} {info:?}");
        assert_eq!(info[0], "yuv444p10");
        assert_eq!(info[1], if mode >= 2 { "bt.2020" } else { "bt.709" });
        assert_eq!(info[2], ["bt.1886", "bt.1886", "pq", "hlg"][mode]);
        assert_eq!(info[3], if mode == 1 { "full" } else { "limited" });
        assert_eq!(info[4], "bt.1886");
        std::thread::sleep(Duration::from_millis(140));
        m.command(641, &["screenshot-raw", "window", "rgba64"]);
        let mut shot = Value::None;
        pump(&mut m, |e| {
            if let Event::CommandReply {
                id: 641, result, ..
            } = e
            {
                shot = result;
                true
            } else {
                false
            }
        });
        assert_eq!(shot.get("format").unwrap().string(), Some("rgba64"));
        let n = |k| shot.get(k).unwrap().int().unwrap() as usize;
        let (w, h, stride) = (n("w"), n("h"), n("stride"));
        let Value::Bytes(buf) = shot.get("data").unwrap() else {
            panic!("No output");
        };
        let (mut peak, mut sum, mut err) = (0f64, 0., 0f64);
        let mut steps = Vec::new();
        for i in 0..COUNT {
            let [y, cb, cr] = patch(mode, i);
            let center = ((i / 8 * 2 + 1) * h / 16) * stride + (i % 8 * 2 + 1) * w / 16 * 8;
            let nonlin = [0, 2, 4].map(|ch| {
                let mut s = 0u32;
                for row in 0..5 {
                    for col in 0..5 {
                        let off = center + (row * stride + col * 8) + ch;
                        s += u16::from_le_bytes([buf[off], buf[off + 1]]) as u32;
                    }
                }
                s as f64 / (25. * 65535.)
            });
            let [r, g, b] = nonlin.map(|c| (c * 65535.).round() as u16);
            let mut metric = String::new();
            if mode < 2 {
                let expect = reference(mode, i);
                let de = delta(lab(xyz(expect)), lab(xyz(nonlin)));
                sum += de;
                peak = peak.max(de);
                if de > 1. {
                    eprintln!("issue {i}: {expect:.3?} got {nonlin:.3?}");
                }
                for j in 0..3 {
                    err = err.max((expect[j] - nonlin[j]).abs() * 1023.);
                }
                metric = format!("{de:.5}");
            } else {
                err = err
                    .max((nonlin[0] - nonlin[1]).abs())
                    .max((nonlin[0] - nonlin[2]).abs());
            }
            steps.push(nonlin[1]);
            writeln!(report, "{name},{i},{y},{cb},{cr},{r},{g},{b},{metric}").unwrap();
        }
        if mode < 2 {
            eprintln!(
                "SDR {name} mean_de00={:.5} peak_de00={peak:.5} max_codes10={err:.3} dark={:?} white={:?}",
                sum / 64.,
                &steps[56..60],
                &steps[60..]
            );
            assert!(peak <= 1.0 && sum / 64. <= 0.5 && err <= 3.);
            assert!(steps[..16].windows(2).all(|w| w[1] > w[0]));
        } else {
            let min_step = steps.windows(2).map(|w| w[1] - w[0]).fold(1.0, f64::min);
            let unique = steps
                .windows(2)
                .filter(|w| w[1] > w[0] + 1. / 1023.)
                .count();
            eprintln!(
                "HDR_SDR {name} min_step={min_step:.6} steps={unique} neutral_error={err:.6} first={:.4} last={:.4}",
                steps[0], steps[63]
            );
            assert!(
                min_step >= -0.003
                    && unique >= 24
                    && err < 0.01
                    && steps[0] < 0.02
                    && steps[63] > 0.82
            );
        }
    }
    unsafe {
        DestroyWindow(win);
    }
    if let Some(path) = std::env::var_os("PV_REPORT") {
        std::fs::write(path, report).unwrap();
    }
}
