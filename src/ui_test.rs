use super::*;

#[test]
#[ignore = "PV_MV paths to 4K alpha MOV fixtures, needs Windows and libmpv"]
fn high_rate_alpha_playback() {
    let sources = std::env::var_os("PV_MV").expect("Set PV_MV to the MOV paths");
    for path in std::env::split_paths(&sources) {
        hidden_control_probe(|app| {
            let mut cfg = prefs::Prefs::default();
            cfg[prefs::grouping] = 0;
            cfg[prefs::strip] = usize::from(std::env::var_os("PV_MV_STRIP").is_some());
            app.apply_prefs(cfg, false);
            app.session.m.set("mute", &Value::Flag(true));
            let start = Instant::now();
            app.session.open(vec![path.clone()]);
            wait_until(app, 20, |a| {
                a.session.ready
                    && a.session.settled()
                    && a.session.st.fps > 0.
                    && a.session.st.dur > 1.
                    && a.session.st.has_alpha()
            });
            let s = &app.session;
            let t = &s.st;
            assert_eq!((t.w, t.h), (3840, 2160));
            eprintln!(
                "MOV {:?} hdd={} {} {} {:.0}MB/s fps={:.2} start_ms={}",
                path.file_name(),
                s.hdd,
                t.codec,
                t.pix,
                t.bytes as f64 / t.dur / 1e6,
                t.fps,
                start.elapsed().as_millis()
            );
            if let Some(m) = &s.mov {
                eprintln!("PLAN {:?} waiting={}", m.plan, m.waiting);
            }
            let mut stamp = 0;
            wait_until(app, 70, |a| {
                let st = &a.session.st;
                if start.elapsed().as_secs() >= stamp {
                    eprintln!(
                        "WARM {}s {:?} end={:.2} buffer={:?}",
                        stamp,
                        a.session.preloading(),
                        st.cache_end,
                        st.buffer
                    );
                    stamp += 2;
                }
                !st.pause && a.session.preloading().is_none()
            });
            eprintln!("RUN start={}ms", start.elapsed().as_millis());
            let mut before = Instant::now();
            let mut last = app.session.st.pos;
            let mut gaps = 0;
            let mut stalls = 0;
            let mut lowest = app.session.st.rate;
            let mut previous_rate = lowest;
            let mut worst = Duration::ZERO;
            let mut max_buf = 0.0f64;
            let mut samples = vec![];
            let mut at = 0.;
            wait_until(app, 120, |a| {
                let t = &a.session.st;
                if t.pos > last {
                    let dt = before.elapsed();
                    worst = worst.max(dt);
                    if dt.as_millis() > 90 {
                        gaps += 1;
                    }
                    let period = 1. / (t.fps * previous_rate.min(t.rate).max(0.04));
                    if dt.as_secs_f64() > period + 0.09 {
                        stalls += 1;
                    }
                    previous_rate = t.rate;
                    lowest = lowest.min(t.rate);
                    before = Instant::now();
                    last = t.pos;
                }
                max_buf = max_buf.max(t.buffer.unwrap_or_default());
                if t.pos >= at {
                    eprintln!(
                        "CLOCK wall={:.3} pos={:.3} rate={:.2} read={:.3} buf={:.2} drops={}/{}",
                        start.elapsed().as_secs_f64(),
                        t.pos,
                        t.rate,
                        t.cache_end,
                        t.buffer.unwrap_or_default(),
                        t.drops,
                        t.decoder_drops
                    );
                    samples.push((
                        at as i32,
                        (t.buffer.unwrap_or_default() * 1000.) as i32,
                        t.drops,
                        t.decoder_drops,
                    ));
                    at += 1.;
                }
                t.eof || t.pos >= t.dur - 1.1 / t.fps
            });
            let t = &app.session.st;
            eprintln!(
                "PACE min={lowest:.2} final={:.2} target={:.2} late_frames={stalls}",
                t.rate, app.session.requested_rate
            );
            eprintln!(
                "PLAY elapsed_ms={} dur={:.3} max_buf={max_buf:.2} drops={}/{} gaps={gaps} worst_ms={} err={} {samples:?}",
                start.elapsed().as_millis(),
                t.dur,
                t.drops,
                t.decoder_drops,
                worst.as_millis(),
                app.session.m.setting_errors()
            );
            assert!(t.has_alpha());
            assert_eq!(app.session.m.setting_errors(), 0);
            assert!(t.eof || (t.dur - t.pos) * t.fps <= 1.1);
            if std::env::var_os("PV_MV_STRICT").is_some() {
                assert_eq!((t.drops, t.decoder_drops, stalls), (0, 0, 0));
                assert!((t.rate - app.session.requested_rate).abs() < 0.001);
            }
        });
    }
}

#[test]
#[ignore = "Windows, libmpv and a local 4K CineForm Alpha MOV"]
fn mov_preload_controls() {
    let source = PathBuf::from(std::env::var_os("PV_MV_CONTROL").expect("Set PV_MV_CONTROL"));
    hidden_control_probe(|app| {
        let mut cfg = prefs::Prefs::default();
        cfg[prefs::grouping] = 0;
        cfg[prefs::strip] = 0;
        cfg[prefs::mov_buffer] = 1;
        app.apply_prefs(cfg, false);
        app.session.m.set("mute", &Value::Flag(true));
        let ready = |a: &App| a.session.ready && a.session.settled() && a.session.st.has_alpha();
        app.session.open(vec![source.clone()]);
        wait_until(app, 12, |a| ready(a) && a.session.preloading().is_some());
        render(app, "mov-preload");
        app.session.toggle();
        wait_for(app, |a| !a.session.st.pause && a.session.st.pos > 0.15);
        assert_eq!(app.session.preloading(), None);
        app.session.open(vec![
            PathBuf::from("samples/h264-aac.mp4")
                .canonicalize()
                .unwrap(),
        ]);
        wait_for(app, |a| {
            a.session.ready && a.session.settled() && a.session.st.pos > 0.1
        });
        assert!(app.session.mov.is_none());
        assert!(!app.session.st.has_alpha());
        assert_eq!(app.session.st.rate, 1.);
        app.session.pause_on_start = true;
        app.session.open(vec![source.clone()]);
        wait_until(app, 12, ready);
        assert!(app.session.st.pause);
        assert_eq!(app.session.preloading(), None);
        app.session.pause_on_start = false;
        app.session.open(vec![source.clone()]);
        wait_until(app, 12, |a| ready(a) && a.session.preloading().is_some());
        app.session.begin_drag();
        assert_eq!(app.session.preloading(), None);
        app.session.stop();
        assert!(app.session.mov.is_none());
        cfg[prefs::mov_buffer] = 0;
        app.apply_prefs(cfg, false);
        app.session.open(vec![source.clone()]);
        wait_until(app, 12, |a| ready(a) && a.session.st.pos > 0.1);
        assert_eq!(app.session.preloading(), None);
        assert!(app.session.st.rate < 1.);
        assert_eq!(app.session.requested_rate, 1.);
        app.session.toggle();
        wait_for(app, |a| a.session.st.pause);
        app.session.seek(1.);
        wait_for(app, |a| {
            a.session.settled() && (a.session.st.pos - 1.).abs() < 0.08
        });
        assert!(app.session.st.pause);
        app.session.toggle();
        wait_for(app, |a| a.session.st.pos > 1.1 && !a.session.st.pause);
        app.session.stop();
        cfg[prefs::mov_buffer] = 2;
        app.apply_prefs(cfg, false);
        app.session.open(vec![source]);
        wait_until(app, 12, |a| ready(a) && a.session.st.pos > 0.1);
        assert!(app.session.mov.is_none());
        assert_eq!(app.session.st.rate, 1.);
        assert_eq!(app.session.m.setting_errors(), 0);
    });
}

#[test]
#[ignore = "Windows, libmpv and PV_HDD pointing to a long local clip"]
fn storage_playback_and_drag() {
    let Some(source) = std::env::var_os("PV_HDD") else {
        return;
    };
    // Alternate the order. No filesystem cache flush, no foreground input.
    for mode in [2, 0, 0, 2] {
        hidden_control_probe(|app| {
            let mut cfg = prefs::Prefs::default();
            cfg[prefs::disk_mode] = mode;
            app.apply_prefs(cfg, false);
            let s = &mut app.session;
            s.m.set("mute", &Value::Flag(true));
            let start = Instant::now();
            s.open(vec![source.clone().into()]);
            wait_until(app, 12, |a| {
                a.session.ready
                    && a.session.settled()
                    && a.session.st.w > 0
                    && a.session.st.dur > 90.
            });
            assert_eq!(app.session.hdd, mode == 0);
            let open = start.elapsed().as_millis();
            let time = Instant::now();
            wait_for(app, |a| {
                a.session.st.pos > 2.0 || time.elapsed().as_secs() > 4
            });
            let s = &mut app.session;
            let buffer = s.st.buffer.unwrap_or_default();
            eprintln!(
                "DISK mode={mode} open_ms={open} buffer={buffer:.2} pos={:.3} drops={}/{}",
                s.st.pos, s.st.drops, s.st.decoder_drops
            );
            assert!(s.st.pos > 1.);
            if mode == 0 {
                assert!(buffer > 3.);
            }
            s.m.set("pause", &Value::Flag(true));
            wait_for(app, |a| a.session.st.pause);
            render(app, "storage");
            let track = app.v.hits.iter().find(|e| e.1 == Seek).unwrap().0;
            let scale = app.v.scale;
            let pos = |x: i32| {
                (((track.mid().1 as f32 * scale).round() as isize) << 16)
                    | ((track.0 + track.2 * x / 1000) as f32 * scale).round() as isize
            };
            let before = app.session.completed_seeks;
            let drag = Instant::now();
            app.event(WM_LBUTTONDOWN, 1, pos(300));
            let mut updates = 0;
            let mut shown = None;
            let mut first = None;
            for i in 1..=120 {
                app.event(WM_MOUSEMOVE, 1, pos(300 + i * 3));
                while drag.elapsed().as_millis() < i as u128 * 16 {
                    app.tick();
                    let t = app
                        .session
                        .quick
                        .frame()
                        .map(|(t, _)| t)
                        .unwrap_or(app.session.st.pos);
                    if shown != Some(t) && t > 10. {
                        first.get_or_insert(drag.elapsed().as_millis());
                        updates += 1;
                        shown = Some(t);
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            let count = app.session.completed_seeks - before;
            let end = Instant::now();
            app.event(WM_LBUTTONUP, 0, pos(660));
            wait_until(app, 10, |a| {
                a.session.settled()
                    && !a.session.st.seeking
                    && (a.session.st.pos - a.v.seek).abs() * a.session.st.fps < 0.6
            });
            eprintln!(
                "DISK mode={mode} first_ms={first:?} updates={updates} seeks={count} release_ms={} error_frames={:.3}",
                end.elapsed().as_millis(),
                (app.session.st.pos - app.v.seek).abs() * app.session.st.fps
            );
            assert!(updates > 0);
            let resume = Instant::now();
            let landed = app.session.st.pos;
            app.session.m.set("pause", &Value::Flag(false));
            wait_until(app, 8, |a| {
                a.session.st.pos > landed + 0.25
                    && !a.session.st.pause
                    && (a
                        .session
                        .st
                        .buffer
                        .is_some_and(|v| v > if mode == 0 { 3. } else { 0.5 })
                        || resume.elapsed().as_secs() >= 5)
            });
            eprintln!(
                "DISK mode={mode} resumed buffer={:?}",
                app.session.st.buffer
            );
            if mode == 0 {
                assert!(app.session.st.buffer.is_some_and(|v| v > 3.));
            }
            assert_eq!(app.session.m.setting_errors(), 0);
            if let Some(ssd) = std::env::var_os("PV_SSD") {
                app.session.open(vec![ssd.into()]);
                wait_until(app, 8, |a| {
                    a.session.ready && a.session.settled() && a.session.st.dur < 90.
                });
                assert!(!app.session.hdd);
            }
        });
    }
}

#[test]
#[ignore = "Windows, libmpv and PV_HDD pointing to indexed long-GOP MP4"]
fn storage_index_time() {
    let Some(file) = std::env::var_os("PV_HDD") else {
        return;
    };
    for mode in [0, 2, 2, 0] {
        hidden_control_probe(|app| {
            let mut cfg = prefs::Prefs::default();
            cfg[prefs::disk_mode] = mode;
            app.apply_prefs(cfg, false);
            app.session.pause_on_start = true;
            app.session.m.set("mute", &Value::Flag(true));
            let start = Instant::now();
            app.session.open(vec![file.clone().into()]);
            wait_until(app, 45, |a| a.session.quick.has_sync());
            eprintln!(
                "DISK index mode={mode} ready_ms={}",
                start.elapsed().as_millis()
            );
            assert_eq!(app.session.hdd, mode == 0);
        });
    }
}

#[test]
#[ignore = "Win32, libmpv, 3840x1620 MP4 via PV_WIDE_TEST"]
fn wide_window_layout() {
    let Some(source) = std::env::var_os("PV_WIDE_TEST") else {
        return;
    };
    hidden_control_probe(|app| unsafe {
        app.apply_prefs(prefs::Prefs::default(), false);
        app.session.pause_on_start = true;
        app.session.open(vec![source.into()]);
        wait_for(app, |a| {
            a.session.ready && a.session.settled() && a.session.st.pause && a.session.st.aspect > 0.
        });
        assert_eq!((app.session.st.w, app.session.st.h), (3840, 1620));
        let mut cases = 0;
        for (w, h) in [(1100, 710), (971, 723), (1385, 603)] {
            SetWindowPos(
                app.win,
                null_mut(),
                22,
                23,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            for panel in [Panel::None, Panel::Queue, Panel::Notes] {
                app.v.panel = panel;
                for (full, frameless, deck) in [
                    (false, false, 0),
                    (false, false, 90),
                    (false, true, 0),
                    (true, false, 0),
                ] {
                    app.v.full = full;
                    app.v.frameless = frameless;
                    app.v.deck = deck;
                    app.layout();
                    let R(_, y, width, height) = app.v.picture();
                    let px = |n: i32| (n as f32 * app.v.scale).round() as i32;
                    let mut client = RECT::default();
                    GetClientRect(app.win, &mut client);
                    let (R(x0, y0, sw, sh), visible) = app.host.unwrap();
                    assert!(visible);
                    assert!((x0 * 2 + sw - px(width).min(client.right)).abs() <= 1);
                    assert!((y0 * 2 + sh - px(y) - px(y + height).min(client.bottom)).abs() <= 1);
                    assert!((sh * 3840 - sw * 1620).abs() <= 3840);
                    cases += 1;
                }
            }
        }
        app.v.full = false;
        app.v.frameless = false;
        app.v.deck = 0;
        app.v.panel = Panel::None;
        app.layout();
        let work = monitor(app.win).rcWork;
        let (x, y) = (work.left + 10, work.top + 12);
        let hwnd = app.win;
        let rect = || {
            let mut r = RECT::default();
            GetWindowRect(hwnd, &mut r);
            (r.left, r.top, r.right - r.left, r.bottom - r.top)
        };
        SetWindowPos(
            app.win,
            null_mut(),
            x,
            y,
            820,
            540,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let normal = rect();
        app.expand_panel(true);
        let saved = app.layout_text().unwrap();
        app.expand_panel(false);
        app.fullscreen();
        let full = app.layout_text().unwrap();
        app.fullscreen();
        for state in [saved, full] {
            SetWindowPos(
                app.win,
                null_mut(),
                x,
                y,
                721,
                428,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            app.apply_saved_layout(&state);
            assert_eq!(rect(), normal, "{state}");
        }
        app.apply_saved_layout("1 500000 600000 820 540\n");
        let (left, top, w, h) = rect();
        let area = monitor(app.win).rcWork;
        assert!(
            left >= area.left
                && top >= area.top
                && left + w <= area.right
                && top + h <= area.bottom
        );
        app.resize_video(200);
        let (_, _, w, h) = rect();
        assert!(w < area.right - area.left && h < area.bottom - area.top);
        eprintln!("3840x1620 {cases} layouts, restored {normal:?}, preset {w}x{h}");
    });
}

#[test]
#[ignore = "4K PIZ depth, libmpv and D3D11"]
fn piz_depth_display() {
    use exr::prelude::{
        Compression, Encoding, Image, Layer, LayerAttributes, SpecificChannels, WritableImage,
    };
    let Some(root) = std::env::var_os("PV_PIZ_TEST") else {
        return;
    };
    let root = PathBuf::from(root);
    let w = 3840;
    let sample = |x: usize, y: usize| -> f32 {
        match (x / 480, y % 160) {
            (1, 24..=31) => f32::INFINITY,
            (2, 24..=31) => 1e30,
            (3, 24..=31) => f32::NAN,
            (4, 24..=31) => 0.,
            (5, _) => 0.5,
            (6, _) => 65536.,
            (7, _) => f32::MAX,
            _ => 0.18 + (y % 32) as f32 / 2048.,
        }
    };
    hidden_control_probe(|app| {
        app.apply_prefs(prefs::Prefs::default(), false);
        let mut failures = vec![];
        for (name, channel, tiled, h) in [
            ("scan", "Y", false, 1620),
            ("tile", "Y", true, 1620),
            ("pass", "Depth.Z", false, 1620),
            ("ztile", "Z", true, 1620),
            ("uhd-scan", "Y", false, 2160),
            ("uhd-tile", "Y", true, 2160),
            ("uhd-pass", "Depth.Z", false, 2160),
            ("uhd-ztile", "Z", true, 2160),
        ] {
            let file = root.join(format!("depth_{name}.exr"));
            let mut encoding = if tiled {
                Encoding::SMALL_FAST_LOSSLESS
            } else {
                Encoding::SMALL_LOSSLESS
            };
            encoding.compression = Compression::PIZ;
            let plane = SpecificChannels::build()
                .with_channel(channel)
                .with_pixel_fn(|p| (sample(p.0, p.1),));
            Image::from_layer(Layer::new(
                (w, h),
                LayerAttributes::default(),
                encoding,
                plane,
            ))
            .write()
            .to_file(&file)
            .unwrap();
            let raw = layers::FloatFrame::read(&file, None).unwrap();
            for y in 0..h {
                for x in (0..w).step_by(23) {
                    assert_eq!(
                        raw.rgba(x, y)[0].to_bits(),
                        sample(x, y).to_bits(),
                        "{name} x={x} y={y}"
                    );
                }
            }
            drop(raw);
            app.session.pause_on_start = true;
            app.session.open(vec![file]);
            wait_until(app, 12, |a| {
                a.session.ready
                    && a.session.st.pause
                    && a.session.settled()
                    && a.session.st.w == w as i64
                    && a.session.st.h == h as i64
            });
            let start = Instant::now();
            wait_for(app, |_| start.elapsed().as_millis() > 300);
            let s = &mut app.session;
            s.m.command(91, &["screenshot-raw", "window", "rgba"]);
            let shot = inspect::Pixels::read(preview::wait(&mut s.m, true).unwrap()).unwrap();
            let height = (shot.w * h / w).min(shot.h);
            let top = (shot.h - height) / 2;
            let dark: [usize; 8] = std::array::from_fn(|i| {
                (top + 3..top + height - 3)
                    .filter(|&y| shot.at((i * 2 + 1) * shot.w / 16, y)[0] < 48)
                    .count()
            });
            eprintln!(
                "PIZ {name} {} {}x{} dark rows {dark:?}",
                s.st.pix, shot.w, shot.h
            );
            if dark
                .iter()
                .enumerate()
                .any(|(i, &n)| if i == 4 { n == 0 } else { n > 0 })
            {
                failures.push(name);
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    });
}

#[test]
fn opening_animates_once_per_file_and_honors_reduced_motion() {
    let mut view = View {
        motion: true,
        ..Default::default()
    };
    view.launch();
    assert!(view.animate() && view.launch_at.is_some());
    view.launch_at = Some(Instant::now() - Duration::from_secs(1));
    assert!(view.animate() && view.launch_at.is_none());
    view.opening(1, true, false);
    assert!(view.loading_since.is_some());
    view.opening(1, false, true);
    let entered = view.entered.unwrap();
    assert!(view.loading_since.is_none());
    view.opening(1, false, true);
    assert_eq!(Some(entered), view.entered);
    view.opening(2, true, false);
    assert!(view.entered.is_none());
    view.motion = false;
    view.launch();
    assert!(view.launch_at.is_none());
    view.opening(2, false, true);
    assert!(view.loading_since.is_none() && view.entered.is_none());
}

#[track_caller]
fn wait_for(app: &mut App, done: impl Fn(&App) -> bool) {
    wait_until(app, 6, done)
}
fn wait_until(app: &mut App, seconds: u64, mut done: impl FnMut(&App) -> bool) {
    let start = Instant::now();
    let interval = if std::env::var_os("PV_MOTION_BENCH").is_some() {
        1
    } else {
        10
    };
    loop {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        app.tick();
        if done(app) {
            break;
        }
        assert!(
            start.elapsed().as_secs() < seconds,
            "timeout: {} {} ready {} pause {} time {} eof {} alpha {} hz {} edition {} seeking {} settled {}",
            app.session.title,
            app.session.error,
            app.session.ready,
            app.session.st.pause,
            app.session.st.pos,
            app.session.st.eof,
            app.session.st.pix,
            app.session.st.hz,
            app.session.st.edition,
            app.session.st.seeking,
            app.session.settled()
        );
        std::thread::sleep(Duration::from_millis(interval));
    }
}

fn frame_probe(app: &mut App) -> [[u8; 4]; 3] {
    // Read the actual gpu-next window after the queued filter/property change.
    app.session.monitor.probing = false;
    app.session.monitor.probe = None;
    let settle = Instant::now();
    wait_for(app, |a| {
        a.session.st.pause && a.session.settled() && settle.elapsed() > Duration::from_millis(180)
    });
    app.v.mouse = app.v.viewport().mid();
    app.action(Pixel);
    wait_for(app, |a| {
        a.session
            .monitor
            .probe
            .as_ref()
            .is_some_and(|p| p.output.is_some())
            && a.v.sample.as_ref().is_some_and(|s| s.contains("RGBA"))
    });
    assert!(app.v.sample.as_deref().unwrap().contains("X 192   Y 108"));
    let shot = app
        .session
        .monitor
        .probe
        .as_ref()
        .unwrap()
        .output
        .as_ref()
        .unwrap();
    let rgb = [shot.w / 8, shot.w / 2, shot.w * 7 / 8]
        .map(|x| shot.at(x, shot.h / if app.session.seq.is_some() { 4 } else { 2 }));
    eprintln!(
        "rendered {rgb:?} {:?} size = {}x{} osd = {:?}",
        app.v.sample, shot.w, shot.h, app.session.st.osd
    );
    app.event(WM_KEYUP, 88, 0);
    rgb
}

fn review_tools(app: &mut App, dir: &std::path::Path) {
    use inspect::{Channel::*, Interpretation::*};
    app.session.pause_on_start = true;
    app.session.open(vec![dir.join("alpha-4444.mov")]);
    wait_for(app, |a| {
        a.session.ready && a.session.st.pause && a.session.st.has_alpha() && a.session.settled()
    });
    app.session.seek(0.5);
    wait_for(app, |a| {
        a.session.settled() && (a.session.st.pos - 0.5).abs() < 0.03
    });
    app.action(SetBackground(2));
    app.action(ChannelView(AlphaOnly));
    let mask = frame_probe(app);
    for (px, l) in mask.iter().zip([0, 128, 255]) {
        assert!(px[..3].iter().all(|n| n.abs_diff(l) < 18), "{mask:?}");
    }
    app.action(ChannelView(Rgb));
    let rgb = frame_probe(app);
    app.action(SetBackground(1));
    let black = frame_probe(app);
    assert_eq!(rgb, black);
    app.action(Interpret(Straight));
    let a = frame_probe(app);
    app.action(Interpret(Premul));
    let b = frame_probe(app);
    eprintln!("Manual interpretation {a:?} {b:?}");
    assert!(b[1][2].saturating_sub(a[1][2]) > 70);
    app.action(Interpret(Auto));
    let cube = std::env::temp_dir().join(format!("pvplayer-色彩-{}.cube", std::process::id()));
    std::fs::write(&cube, format!("LUT_3D_SIZE 2\n{}", "1 0 0\n".repeat(8))).unwrap();
    app.session.load_lut(cube.clone()).unwrap();
    let lut = frame_probe(app);
    assert!(
        lut[2][0] > 220 && lut[2][1] < 40 && lut[2][2] < 40,
        "lut {lut:?}"
    );
    app.action(LutSwitch);
    let bypass = frame_probe(app);
    assert_ne!(lut[2], bypass[2]);
    app.action(LutRemove);
    std::fs::remove_file(cube).unwrap();
    app.action(AddNote);
    let input = app.input.as_ref().expect("native note editor");
    unsafe {
        SetWindowTextW(input.hwnd, wide("透明边缘复核").as_ptr());
    }
    app.end_input(true);
    assert_eq!(app.session.notes.items[0].text, "透明边缘复核");
    // Drive actual Win32 screen/client coordinates without moving the user's cursor.
    render(app, "pan-before");
    let R(x, y, w, h) = app.v.viewport();
    let px = |n: i32| (n as f32 * app.v.scale).round() as i32;
    let mut cursor = POINT {
        x: px(x + w * 3 / 4),
        y: px(y + h / 2),
    };
    let pack = |x: i32, y: i32| ((y as u16 as isize) << 16) | (x as u16 as isize);
    let start = pack(cursor.x, cursor.y);
    let moved = pack(cursor.x - px(28), cursor.y + px(7));
    unsafe {
        ClientToScreen(app.win, &mut cursor);
    }
    let wheel = pack(cursor.x, cursor.y);
    app.v.mouse = (0, 0);
    for _ in 0..2 {
        app.event(WM_MOUSEWHEEL, (60 << 16) | 8, wheel);
    }
    assert_eq!(app.prefs[prefs::video_zoom], 1);
    let anchor = app.pan.xy;
    assert!(anchor[0] < 0. && anchor[1].abs() < 0.005, "{anchor:?}");
    app.event(WM_LBUTTONDOWN, 1, start);
    app.event(WM_MOUSEMOVE, 1, moved);
    app.event(WM_LBUTTONUP, 0, moved);
    assert!(app.pan.xy[0] < anchor[0] && app.pan.xy[1] > anchor[1]);
    assert!(app.session.st.pause);
    app.shortcut(48, false, true, true, false);
    assert_eq!(app.prefs[prefs::video_zoom], 1);
    app.shortcut(48, false, true, false, false);
    assert_eq!(app.pan.xy, [0.; 2]);
    assert_eq!(app.prefs[prefs::video_zoom], 0);
    app.event(WM_LBUTTONDOWN, 9, start);
    app.event(WM_MOUSEMOVE, 9, moved);
    assert!(app.annotations().is_some());
    app.event(WM_LBUTTONUP, 8, moved);
    let input = app.input.as_ref().expect("rectangle comment");
    unsafe {
        SetWindowTextW(input.hwnd, wide("框选边缘").as_ptr());
    }
    app.end_input(true);
    assert!(app.session.notes.items[0].region().is_some());
    app.action(Tab(Panel::Notes));
    assert!(app.annotations().is_some());
    assert!(app.v.panel == Panel::Notes);
    render(app, "tools-13");
    let R(x, y, w, h) = app.v.viewport();
    let scale = app.v.scale;
    let at = |i: i32, j: i32| {
        pack(
            ((x + w * i / 100) as f32 * scale).round() as i32,
            ((y + h * j / 100) as f32 * scale).round() as i32,
        )
    };
    for tool in [
        ink::Tool::Arrow,
        ink::Tool::Box,
        ink::Tool::Oval,
        ink::Tool::Pen,
        ink::Tool::Text,
    ] {
        assert!(app.v.hits.iter().any(|(_, a)| *a == Pen(tool)));
        app.action(Pen(tool));
        app.action(PenColor(tool as usize % 5));
        app.event(WM_LBUTTONDOWN, 1, at(30, 30));
        if tool == ink::Tool::Text {
            let ctrl = app.input.as_ref().expect("on-image typing").hwnd;
            unsafe {
                SetWindowTextW(ctrl, wide("检查高光").as_ptr());
            }
            app.end_input(true);
        } else {
            app.event(WM_MOUSEMOVE, 1, at(42, 46));
            app.event(WM_LBUTTONUP, 0, at(63, 58));
        }
    }
    let before_right = app.session.notes.items.clone();
    app.event(WM_RBUTTONUP, 0, at(55, 55));
    assert!(app.popup.is_none() && app.tool() == ink::Tool::Cursor);
    app.action(Pen(ink::Tool::Arrow));
    app.event(WM_LBUTTONDOWN, 1, at(33, 35));
    app.event(WM_MOUSEMOVE, 1, at(44, 44));
    app.event(WM_RBUTTONUP, 1, at(44, 44));
    app.event(WM_LBUTTONUP, 0, at(48, 49));
    assert!(app.popup.is_none() && app.tool() == ink::Tool::Cursor);
    assert_eq!(before_right, app.session.notes.items);
    assert_eq!(app.annotations().unwrap().1.len(), 6);
    app.shortcut(90, false, true, false, false);
    assert_eq!(app.annotations().unwrap().1.len(), 5);
    app.shortcut(90, false, true, true, false);
    assert_eq!(app.annotations().unwrap().1.len(), 6);
    app.display_tick(true, false);
    assert!(app.displays.has_ink(), "layered composition unavailable");
    app.action(ShowInk);
    assert!(app.annotations().is_none());
    app.action(ShowInk);
    assert_eq!(app.annotations().unwrap().1.len(), 6);
    app.shortcut(83, false, true, false, false);
    assert_eq!(app.session.notice.as_deref(), Some("批注已保存"));
    let report = crate::report::Report::new(&app.session).unwrap();
    let output = std::env::temp_dir().join(format!("pv-ui-review-{}.html", std::process::id()));
    app.v.report = Some(report.start(output.clone()).unwrap());
    wait_for(app, |a| a.v.report.is_none());
    let html = std::fs::read_to_string(&output).unwrap();
    assert!(
        !html.contains("PvPlayer")
            && html.contains("data:image/jpeg;base64,")
            && html.contains("检查高光")
            && html.contains("<polyline")
    );
    std::fs::remove_file(output).unwrap();
    app.action(NoteRange);
    app.session.seek(1.);
    wait_for(app, |a| {
        a.session.settled() && (a.session.st.pos - 1.).abs() < 0.03
    });
    app.action(NoteRange);
    unsafe {
        SetWindowTextW(
            app.input.as_ref().unwrap().hwnd,
            wide("修正边缘溢色").as_ptr(),
        );
    }
    app.end_input(true);
    let n = app.session.notes.items[0].clone();
    assert!(n.end > n.frame && n.text == "修正边缘溢色");
    render(app, "review-notes");
    assert!(app.v.hits.iter().any(|(_, a)| *a == LoopNote(n.frame)));
    app.action(LoopNote(n.frame));
    wait_for(app, |a| {
        a.session.st.a.is_some() && a.session.st.b.is_some() && !a.session.st.pause
    });
    app.action(LoopNote(n.frame));
    wait_for(app, |a| {
        a.session.st.a.is_none() && a.session.st.b.is_none()
    });
    app.action(Tab(Panel::Notes));
    assert!(app.v.panel == Panel::Notes);
    let row = app
        .v
        .hits
        .iter()
        .find(|p| p.1 == NoteRow(n.frame))
        .unwrap()
        .0;
    let (x, y) = row.mid();
    let l = pack(
        (x as f32 * app.v.scale) as i32,
        (y as f32 * app.v.scale) as i32,
    );
    app.event(WM_LBUTTONDOWN, 1, l);
    app.event(WM_LBUTTONUP, 0, l);
    app.event(WM_LBUTTONDBLCLK, 1, l);
    assert_eq!(app.v.edit_note, Some(n.frame));
    assert!(app.v.input.is_none());
    let editor = app.input.as_ref().unwrap().hwnd;
    let mut original = [0u16; 256];
    let used = unsafe { GetWindowTextW(editor, original.as_mut_ptr(), 256) };
    assert_eq!(String::from_utf16_lossy(&original[..used as usize]), n.text);
    let mut selection = [0u32; 2];
    unsafe {
        SendMessageW(
            editor,
            windows_sys::Win32::UI::Controls::EM_GETSEL,
            selection.as_mut_ptr() as usize,
            selection.as_mut_ptr().add(1) as isize,
        );
    }
    assert_eq!(
        selection, [used as u32; 2],
        "reopening must not select and overwrite existing text"
    );
    let field = app.v.editor_box(&app.session).unwrap();
    assert!(field.0 >= row.0 && field.1 >= row.1 && field.1 + field.3 <= row.1 + row.3);
    unsafe {
        SendMessageW(editor, WM_CHAR, '！' as usize, 0);
    }
    let len = unsafe { GetWindowTextW(editor, original.as_mut_ptr(), 256) };
    assert_eq!(
        String::from_utf16_lossy(&original[..len as usize]),
        format!("{}！", n.text)
    );
    app.end_input(false);
    assert_eq!(app.session.notes.items[0], n);
    app.action(EditNote(n.frame));
    assert_eq!(
        unsafe { GetWindowTextLengthW(app.input.as_ref().unwrap().hwnd) },
        used
    );
    unsafe {
        SetWindowTextW(app.input.as_ref().unwrap().hwnd, wide("复核边缘").as_ptr());
    }
    app.end_input(true);
    render(app, "review-inline");
    assert_eq!(app.session.notes.items[0].text, "复核边缘");
    assert!(app.v.hits.iter().any(|(_, a)| *a == DeleteNote(n.frame)));
    app.action(DeleteNote(n.frame));
    assert!(
        app.session
            .notes
            .items
            .iter()
            .all(|item| item.frame != n.frame)
    );
    app.action(History(false));
    assert_eq!(app.session.notes.items[0].text, "复核边缘");
    app.action(NotesPanel);
    app.action(NoteAt(n.frame));
    wait_for(app, |a| {
        a.session.settled() && (a.session.st.pos - 0.5).abs() < 0.03
    });
    app.session
        .notes
        .range(n.frame, n.frame, "透明边缘复核")
        .unwrap();

    app.action(ColorStrip);
    app.last_move = Instant::now() - Duration::from_secs(1);
    wait_for(app, |a| {
        a.session.strip.colors.iter().flatten().count() >= 6
    });
    app.action(Info);
    let old = app.v.tc_mode;
    app.v.tc_mode = 2;
    app.v.toast = None;
    app.session.notice = None;
    if std::env::var_os("MPLAYER_TEST_FRAMES").is_some() {
        app.session.monitor.probing = true;
        app.session.monitor.probe = None;
        app.tick();
        wait_for(app, |a| {
            a.session
                .monitor
                .probe
                .as_ref()
                .is_some_and(|p| p.output.is_some())
        });
        app.v.sample = None;
        app.v.toast = None;
        render(app, "review");
        app.session.monitor.probing = false;
        app.session.monitor.probe = None;
    }
    app.v.tc_mode = old;
    app.action(Hide);
    app.action(ClearCache);
    let video = app.host;
    let original = app.v.viewport();
    app.key(120, false);
    assert_eq!(
        app.host, video,
        "opening the scope must not resize the video HWND"
    );
    assert_eq!(app.v.viewport(), original);
    assert!(app.displays.scopes.open);
    wait_for(app, |a| a.session.scopes.has_chart());
    if app.session.scopes.native() {
        // Exercise the original ImGui layout buttons via actual Win32 messages.
        let R(_, y, right, _) = app.hdr_area();
        for (offset, target) in [(124, 2), (147, 1), (101, 4)] {
            let ty = if app.session.scopes.layout_for_test() == 1 {
                20
            } else {
                13
            };
            let px = |i: i32| (i as f32 * app.displays.scopes.view.scale).round() as isize;
            let pt = px(right - offset) | (px(y + ty) << 16);
            for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
                app.tool_event(Tool::Scopes, msg, 0, pt);
            }
            wait_for(app, |a| a.session.scopes.layout_for_test() == target);
        }
        eprintln!("NATIVE_LAYOUTS 4 -> 2 -> 1 -> 4");
        if std::env::var_os("MPLAYER_TEST_FRAMES").is_some() {
            let px = |i: i32| (i as f32 * app.displays.scopes.view.scale).round() as isize;
            let pt = px(right - 69) | (px(y + 13) << 16);
            for i in 0..2 {
                for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
                    app.tool_event(Tool::Scopes, msg, 0, pt);
                }
                let prev = app.session.scopes.revision;
                wait_for(app, |a| a.session.scopes.revision > prev + 4);
                if i == 0 {
                    render(app, "controls");
                }
            }
        }
        app.displays.scopes.view.mouse = (-1, -1);
        let prev = app.session.scopes.revision;
        wait_for(app, |a| a.session.scopes.revision > prev + 2);
    }
    app.action(ScopeHold);
    assert!(app.session.scopes.frozen);
    if std::env::var_os("MPLAYER_TEST_FRAMES").is_some() {
        app.v.mouse = app.v.viewport().mid();
        app.action(Pixel);
        wait_for(app, |a| {
            a.session
                .monitor
                .probe
                .as_ref()
                .is_some_and(|p| p.output.is_some())
        });
        app.v.sample = None;
        app.v.toast = None;
        render(app, "scopes");
        app.action(ScopeDetails);
        render(app, "signal-details");
        app.action(ScopeDetails);
        if app.session.scopes.native() {
            app.action(ScopeHold);
            app.session.monitor.probing = false;
            app.action(ScopeEngine);
            wait_for(app, |a| !a.session.scopes.native());
            app.action(ScopeHold);
            app.session.scopes.legacy = false;
        }
        app.action(ScopeSelect(3));
        render(app, "vector");
        app.action(ScopeSelect(4));
        render(app, "histogram");
        app.action(ScopeSelect(5));
        render(app, "exposure");
        app.action(ScopeSelect(0));
        render(app, "basic");
        app.action(ScopeSelect(1));
        render(app, "wave-hd");
        render(app, "detached");
        app.action(ScopeSelect(0));
        app.event(WM_KEYUP, 88, 0);
    }
    app.action(ScopeHold);
    app.key(120, false);
    app.tick();
    assert!(!app.session.scopes.has_chart());
    app.compare_file(dir.join("alpha-qtrle.mov"));
    wait_for(app, |a| {
        a.compare.as_ref().is_some_and(|c| c.overlap && c.synced)
    });
    app.session.begin_drag();
    app.v.drag = Seek;
    for frame in [13., 14., 15., 12.] {
        app.v.seek = frame / app.session.st.fps;
        wait_for(app, |a| {
            a.compare.as_ref().is_some_and(|c| {
                (c.b.st.time() - a.v.seek).abs() * c.b.st.fps < 0.5
                    && (a.session.st.time() - a.v.seek).abs() * a.session.st.fps < 0.5
            })
        });
    }
    app.session.finish_drag(Some(app.v.seek));
    app.v.drag = Blank;
    wait_for(app, |a| a.compare.as_ref().is_some_and(|c| c.synced));
    eprintln!("PAIRED scrub 13 14 15 12 <0.5 frames");
    app.action(CompareMode(compare::Mode::Diff));
    wait_for(app, |a| !a.displays.difference().is_empty());
    eprintln!("DIFFERENCE bytes={}", app.displays.difference().len());
    app.action(CompareMode(compare::Mode::Wipe));
    app.tick();
    assert!(app.v.wipe.is_some());
    app.shortcut(192, false, false, false, false);
    assert_eq!(app.compare.as_ref().unwrap().mode, compare::Mode::B);
    app.end_peek();
    assert_eq!(app.compare.as_ref().unwrap().mode, compare::Mode::Wipe);
    app.action(CompareFlip);
    assert_eq!(app.compare.as_ref().unwrap().mode, compare::Mode::B);
    app.compare.as_mut().unwrap().offset = 3;
    wait_for(app, |a| {
        a.compare.as_ref().is_some_and(|c| {
            c.synced && ((c.b.st.time() - a.session.st.time()) * c.b.st.fps - 3.).abs() < 0.5
        })
    });
    app.action(ForwardFrame);
    wait_for(app, |a| {
        a.session.st.pos > 0.52 && a.compare.as_ref().is_some_and(|c| c.synced)
    });
    app.compare.as_mut().unwrap().offset = -200;
    app.tick();
    assert!(!app.compare.as_ref().unwrap().overlap);
    app.action(CompareEnd);
    assert!(app.compare.is_none());
    app.session.pause_on_start = false;
    app.session.stop();
}

// Generate the monitor panes paired with the two existing README stills.
// The supplied clip stays outside the repository and the distribution.
fn capture_documentation(app: &mut App, path: PathBuf) {
    let mut prefs = app.prefs;
    prefs[prefs::appearance] = 2;
    prefs[prefs::pause] = 1;
    prefs[prefs::strip] = 1;
    prefs[prefs::waveform] = 1;
    prefs[prefs::time_ruler] = 1;
    prefs[prefs::remember] = 0;
    app.apply_prefs(prefs, false);
    app.session.open(vec![path]);
    wait_for(app, |a| {
        a.session.ready && a.session.st.pause && a.session.settled() && a.session.st.w > 0
    });
    assert!((app.session.st.fps - 60.).abs() < 0.01);
    for (frame, name) in [(4986, "monitor"), (2826, "false-color")] {
        app.session.seek(frame as f64 / 60.);
        wait_for(app, |a| {
            a.session.settled()
                && !a.session.st.seeking
                && (a.session.st.time() * 60.).round() as usize == frame
        });
        app.action(Scopes);
        if app.session.scopes.legacy != (frame == 2826) {
            app.action(ScopeEngine);
        }
        app.action(ScopeSelect(if frame == 2826 { 5 } else { 0 }));
        app.displays.scopes.view.mouse = (-1, -1);
        let revision = app.session.scopes.revision;
        wait_for(app, |a| {
            a.session.scopes.revision > revision && a.session.scopes.native() == (frame == 4986)
        });
        let since = Instant::now();
        wait_for(app, |_| since.elapsed() > Duration::from_millis(1300));
        eprintln!(
            "README {} {}",
            name,
            app.session.st.tc_label(app.session.st.time())
        );
        render(app, name);
        app.action(Scopes);
    }
    app.session.notes.remember = false;
    app.session.notes.items.clear();
    for (a, b, text) in [
        (2620, 2705, "核对入场节奏，动作起点对齐鼓点"),
        (2780, 2870, "检查高光层次，保留发丝细节"),
        (2900, 2990, "转场提前两帧，对比动效衔接"),
    ] {
        app.session.notes.range(a, b, text).unwrap();
    }
    app.action(Tab(Panel::Notes));
    for _ in 0..3 {
        app.action(TimeScale(timeline::Scale::In));
    }
    let since = Instant::now();
    wait_for(app, |_| since.elapsed() > Duration::from_millis(550));
    app.v.mouse = (-1, -1);
    render(app, "designer");
    app.session.notes.reset();
}
fn render(app: &mut App, name: &str) {
    unsafe {
        let dc = GetDC(app.win);
        let size = (app.v.w, app.v.h);
        let c = Canvas::new(dc, size, 1.);
        if name.starts_with("live-") {
            app.session.scopes.paint_test(&c, app.v.viewport());
        }
        let photo = matches!(
            name,
            "single-photo" | "next-photo" | "monitor" | "false-color" | "designer"
        );
        let frame;
        let shot = if photo {
            let s = &mut app.session;
            s.m.command(91, &["screenshot-raw", "window", "rgba"]);
            frame = inspect::Pixels::read(preview::wait(&mut s.m, true).unwrap()).unwrap();
            Some(&frame)
        } else if matches!(
            name,
            "review" | "scopes" | "vector" | "histogram" | "basic" | "wave-hd"
        ) {
            Some(
                app.session
                    .monitor
                    .probe
                    .as_ref()
                    .unwrap()
                    .output
                    .as_ref()
                    .unwrap(),
            )
        } else {
            None
        };
        if let Some(shot) = shot {
            let mut bgra = Vec::with_capacity(shot.w * shot.h * 4);
            for y in 0..shot.h {
                for x in 0..shot.w {
                    let [r, g, b, a] = shot.at(x, y);
                    bgra.extend([b, g, r, a]);
                }
            }
            if photo {
                assert!(bgra.as_chunks::<4>().0.iter().any(|p| p[1] > 80));
            }
            c.bitmap(app.v.viewport(), shot.w as i32, shot.h as i32, &bgra);
        }
        app.v.paint(&c, &app.session, &app.displays, &mut app.qc);
        if name == "pan-before" {
            // The review fixture can have a banner or notes open. Exercise
            // the plain transport in isolation without modifying that state.
            let mut view = View {
                w: 1024,
                h: 706,
                scale: 1.5,
                drag: Seek,
                ..Default::default()
            };
            let plain = Canvas::new(dc, (1536, 1059), view.scale);
            view.paint(&plain, &app.session, &app.displays, &mut app.qc);
            let whole = view.hits.clone();
            for _ in 0..12 {
                let (top, n) = view.transport_update().expect("normal seek");
                assert_eq!(top, 933);
                view.hits.truncate(n);
                view.paint_transport(&plain, &app.session);
                assert_eq!(whole, view.hits);
            }
            view.panel = Panel::Notes;
            assert_eq!(view.transport_update(), None);
            view.panel = Panel::None;
            view.deck = 90;
            assert_eq!(view.transport_update(), None);
        }
        if let Some(out) = std::env::var_os("MPLAYER_TEST_FRAMES") {
            let out = PathBuf::from(out);
            c.save_frame(out.join(format!("{name}-{}x{}.bgr", size.0, size.1)));
            for kind in [Tool::Scopes, Tool::Audio] {
                let tool = match kind {
                    Tool::Scopes => &app.displays.scopes,
                    Tool::Audio => &app.displays.audio,
                };
                if !tool.open {
                    continue;
                }
                let v = &tool.view;
                let scale = v.scale;
                let size = (
                    (v.w as f32 * scale).round() as i32,
                    (v.h as f32 * scale).round() as i32,
                );
                let canvas = Canvas::new(dc, size, scale);
                app.paint_tool(kind, &canvas, size, scale);
                canvas.save_frame(out.join(format!("{name}-{kind:?}-{}x{}.bgr", size.0, size.1)));
            }
        }
        drop(c);
        ReleaseDC(app.win, dc);
    }
}

// Normal start (unpaused), with the same session, events and control drawing as the app.
// Keep the window hidden and never write reference frames or paths to the test output.
fn realtime(app: &mut App, path: PathBuf) {
    app.apply_prefs(Default::default(), false);
    let start = Instant::now();
    app.session.open(vec![path.clone()]);
    let mut first = None;
    let mut early = None;
    let mut paints = 0;
    let mut next_paint = Instant::now();
    loop {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let before_tick = Instant::now();
        app.tick();
        let tick_ms = before_tick.elapsed().as_millis();
        if Instant::now() >= next_paint {
            next_paint += Duration::from_micros(16683);
            app.refresh();
            app.paint();
            paints += 1;
        }
        let t = &app.session.st;
        assert!(app.session.error.is_empty(), "opening reference failed");
        if first.is_none() && before_tick.elapsed().as_millis() > 20 {
            eprintln!(
                "OPEN at {:?} tick {tick_ms}ms loop {}ms, ready={} w={} pos={}",
                start.elapsed(),
                before_tick.elapsed().as_millis(),
                app.session.ready,
                t.w,
                t.pos
            );
        }
        if app.session.ready && t.w > 0 && t.pos > 0. {
            if first.is_none() {
                eprintln!(
                    "START observed position {:.3}s at {:?}, tick {tick_ms}ms, total {}ms",
                    t.pos,
                    start.elapsed(),
                    before_tick.elapsed().as_millis()
                )
            }
            first.get_or_insert(start.elapsed());
            if t.pos >= 1. {
                early.get_or_insert(t.drops);
            }
            if t.eof || t.pos >= 30. {
                let start_ms = first.unwrap().as_millis();
                let elapsed = (start.elapsed() - first.unwrap()).as_secs_f64();
                eprintln!(
                    "APP first_update_ms={start_ms} wall={elapsed:.3} media={:.3} duration={:.3} first_second_vo={early:?} vo_drop={} decoder_drop={} ui_paints={paints}",
                    t.pos, t.dur, t.drops, t.decoder_drops
                );
                assert!(t.pos >= 10. && (t.pos - elapsed).abs() < 0.3);
                assert!(t.drops <= 6 && t.drops - early.unwrap() <= 2 && t.decoder_drops == 0);
                break;
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(36),
            "reference stalled"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    // Exercise the same hover decoder with the primary player running at 1x.
    // Keep tests for other reference clips independent of this camera's TC.
    let Some(tc) = app.session.st.timeline() else {
        return;
    };
    if !tc.sourced
        || tc.format(0.) != "03:55:42:26"
        || (app.session.st.fps - 60000. / 1001.).abs() > 0.001
    {
        return;
    }
    app.session.m.set("pause", &Value::Flag(true));
    wait_for(app, |a| a.session.st.pause);
    app.session.begin_drag();
    for i in 0..36 {
        app.session.scrub((i * 13 % 26) as f64, false);
        app.tick();
        std::thread::sleep(Duration::from_millis(12));
    }
    let drag = Instant::now();
    app.session.finish_drag(Some(tc.seconds(171)));
    wait_for(app, |a| {
        a.session.settled() && tc.frame(a.session.st.time()) == 171
    });
    let st = &app.session.st;
    eprintln!(
        "CAMERA #171 source={} relative={} seek_ms={} error_frames={:.4}",
        st.label(1, st.time()),
        st.label(2, st.time()),
        drag.elapsed().as_millis(),
        (st.time() - tc.seconds(171)).abs() * st.fps
    );
    assert_eq!(st.label(1, st.time()), "03:55:45:17");
    assert_eq!(st.label(2, st.time()), "00:00:02:51");
    let mut probe = preview::Preview::default();
    probe.reset(app.session.generation);
    app.session.m.set("pause", &Value::Flag(false));
    wait_for(app, |a| !a.session.st.pause && a.session.st.pos > 3.2);
    let start = Instant::now();
    let before = (app.session.st.drops, app.session.st.decoder_drops);
    let mut seen = false;
    while start.elapsed() < Duration::from_secs(6) {
        app.tick();
        let n = start.elapsed().as_millis() / 100;
        let t = ((n.min(48) * 37) % 265) as f64 / 10.;
        probe.set_limited(app.session.limit_preview());
        probe.request(&path, t, app.session.st.dur);
        seen |= probe.image().is_some();
        app.refresh();
        app.paint();
        std::thread::sleep(Duration::from_millis(15));
    }
    let st = &app.session.st;
    eprintln!(
        "HOVER moving=4.8s hold=1.2s preview={seen} vo_delta={} decoder_delta={}",
        st.drops - before.0,
        st.decoder_drops - before.1
    );
    assert!(seen && st.decoder_drops == before.1);
    drop(probe);
    let before = app.host;
    app.key(120, false);
    assert_eq!(
        app.host, before,
        "the live monitor must preserve the decoded viewport"
    );
    let start = Instant::now();
    let (d0, d1) = (app.session.st.drops, app.session.st.decoder_drops);
    let mut revision = app.session.scopes.revision;
    let mut distinct = 0;
    let mut extrema = None;
    let mut paints = Instant::now();
    while start.elapsed() < Duration::from_secs(8) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        app.tick();
        if paints.elapsed().as_millis() >= 16 {
            app.refresh();
            app.paint();
            // The hidden harness has no desktop paint loop. Include the full
            // cost of painting the separate window in the live playback gate.
            unsafe {
                let win = app.displays.scopes.hwnd;
                let dc = GetDC(win);
                let mut rect = RECT::default();
                GetClientRect(win, &mut rect);
                let size = (rect.right, rect.bottom);
                let scale = app.displays.scopes.view.scale;
                let c = Canvas::new(dc, size, scale);
                app.paint_tool(Tool::Scopes, &c, size, scale);
                c.present(dc);
                drop(c);
                ReleaseDC(win, dc);
            }
            paints = Instant::now();
        }
        let dock = &app.session.scopes;
        if dock.revision != revision {
            let next = dock.trace_hash();
            if next != extrema {
                distinct += 1;
            }
            extrema = next;
            revision = dock.revision;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let st = &app.session.st;
    eprintln!(
        "LIVE_SCOPES seconds=8 changes={distinct} hz={:.2} vo_delta={} decoder_delta={} time={:.3}",
        distinct as f64 / 8.,
        st.drops - d0,
        st.decoder_drops - d1,
        st.time()
    );
    if std::env::var_os("PV_REQUIRE_HDR").is_some() {
        assert!(app.session.scopes.native());
    }
    assert!(distinct > 40 && st.decoder_drops == d1 && st.drops - d0 <= 5);
    app.action(ScopeHold);
    let frame = app.session.scopes.trace_hash();
    let pos = app.session.st.pos;
    wait_for(app, |a| a.session.st.pos > pos + 0.4);
    assert_eq!(frame, app.session.scopes.trace_hash());
    app.action(ScopeHold);
    wait_for(app, |a| a.session.scopes.trace_hash() != frame);
    app.key(120, false);
    assert_eq!(
        app.host, before,
        "closing a live monitor must preserve the decoded viewport"
    );
    let before = (app.session.st.drops, app.session.st.decoder_drops);
    app.action(ColorStrip);
    let start = Instant::now();
    let t = app.session.st.pos;
    wait_for(app, |a| a.session.st.pos > t + 3.);
    let count = app.session.strip.colors.iter().flatten().count();
    let st = &app.session.st;
    eprintln!(
        "CAMERA_STRIP samples={count}/{} elapsed={:.3} vo_delta={} decoder_delta={}",
        app.session.strip.colors.len(),
        start.elapsed().as_secs_f64(),
        st.drops - before.0,
        st.decoder_drops - before.1
    );
    assert!(count >= 12 && st.decoder_drops == before.1 && st.drops - before.0 <= 5);
    app.action(ColorStrip);
}

#[test]
#[ignore = "requires a local high-throughput 4K60 ProRes reference"]
fn app_reference() {
    if let Some(file) = std::env::var_os("MP_MOTION_FILE") {
        run_hidden(Some(PathBuf::from(file)));
    }
}

#[test]
#[ignore = "requires libmpv and synthetic fixtures"]
fn hidden_window() {
    run_hidden(None);
}

// Opt-in visible test on an SDR desktop. mpv's screenshot path can bypass
// the output transform, so also verify the actual composited window.
fn exr_desktop(app: &App) -> [[u8; 3]; 12] {
    unsafe {
        let mut r = RECT::default();
        assert_ne!(GetWindowRect(app.video, &mut r), 0);
        let w = (r.right - r.left).min((r.bottom - r.top) * 16 / 9);
        let y = (r.top + r.bottom) / 2;
        let xs: [i32; 12] = std::array::from_fn(|i| {
            r.left + (r.right - r.left - w) / 2 + (2 * i as i32 + 1) * w / 24
        });
        assert!(
            xs.iter()
                .all(|&x| GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) == app.win),
            "EXR chart obscured by another window"
        );
        let dc = GetDC(null_mut());
        assert!(!dc.is_null());
        let levels = xs.map(|x| GetPixel(dc, x, y));
        ReleaseDC(null_mut(), dc);
        assert!(!levels.contains(&u32::MAX));
        levels.map(|v| [v as u8, (v >> 8) as u8, (v >> 16) as u8])
    }
}

// Values for [0.33, 0.19, 0.08] were generated independently with
// OpenColorIO 2.6, cg-config-v4.0.0_aces-v2.0_ocio-v2.5, to sRGB Rec.709.
// Use the actual EXR header, decoder, GPU output and optional desktop readback.
fn check_exr_gamuts(app: &mut App, desktop: bool) {
    use exr::meta::attribute::{AttributeValue, Chromaticities};
    use exr::prelude::{Image, SpecificChannels, Vec2, WritableImage};
    let temp = std::env::temp_dir().join(format!(
        "pv-gamut-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&temp).unwrap();
    let old = app.session.audio_cfg;
    let mut cfg = prefs::Prefs::default();
    // Each tagged chart is a separate image, even when its filename is numbered.
    cfg[prefs::img_detect] = 0;
    app.session.pause_on_start = true;
    let mut max_delta = 0;
    for (i, (id, prim, expected)) in [
        ("lin_rec709_scene", 0, [155, 121, 80]),
        ("lin_ap1_scene", 1, [177, 115, 69]),
        ("lin_ap0_scene", 2, [201, 112, 69]),
        ("lin_p3d65_scene", 3, [162, 119, 73]),
        ("lin_rec2020_scene", 4, [175, 116, 72]),
        ("lin_adobergb_scene", 5, [167, 121, 78]),
        ("xy", 1, [177, 115, 69]),
        ("srgb_rec709_scene", 0, [84, 48, 20]),
        ("srgb_ap1_scene", 1, [102, 41, 8]),
        ("srgb_p3d65_scene", 3, [90, 46, 12]),
        ("straight", 1, [177, 115, 69]),
        ("manual", 0, [155, 121, 80]),
        ("stops", 1, [177, 115, 69]),
    ]
    .into_iter()
    .enumerate()
    {
        let f = temp.join(format!("{id}-color-{i}-fixture.exr"));
        let gain = if id == "stops" { 4.0f32 } else { 1. };
        let mut image = Image::from_channels(
            (384, 216),
            SpecificChannels::rgba(|p: Vec2<usize>| {
                if p.x() >= 256 {
                    return (0.18 * gain, 0.18 * gain, 0.18 * gain, 1.0f32);
                }
                let a = if p.x() < 128 || id.starts_with("srgb") {
                    1.0f32
                } else {
                    0.5
                };
                (0.33 * gain, 0.19 * gain, 0.08 * gain, a)
            }),
        );
        if id == "xy" {
            image.attributes.chromaticities = Some(Chromaticities {
                red: Vec2(0.713, 0.293),
                green: Vec2(0.165, 0.830),
                blue: Vec2(0.128, 0.044),
                white: Vec2(0.32168, 0.33767),
            });
        } else {
            let tag = if matches!(id, "manual" | "stops" | "straight") {
                "lin_ap1_scene"
            } else {
                id
            };
            image
                .attributes
                .other
                .insert("colorInteropID".into(), AttributeValue::Text(tag.into()));
        }
        image.write().to_file(&f).unwrap();
        cfg[prefs::img_prim] = if id == "manual" {
            0
        } else {
            crate::exr_color::AUTO
        };
        cfg[prefs::img_ev] = if id == "stops" { 6 } else { 9 };
        cfg[prefs::img_alpha] = usize::from(id == "straight");
        app.session.audio_cfg = cfg;
        app.session.open(vec![f]);
        wait_for(app, |a| {
            a.session.ready && a.session.st.pause && a.session.settled() && a.session.st.w == 384
        });
        let seq = app.session.seq.as_ref().unwrap();
        assert_eq!(seq.files.len(), 1);
        assert_eq!(seq.primaries(), prim, "{id} {:?}", seq.exr_input());
        app.session.backdrop(Backdrop::Black);
        let t = Instant::now();
        wait_for(app, |_| t.elapsed() >= Duration::from_millis(200));
        let s = &mut app.session;
        s.m.command(91, &["screenshot-raw", "window", "rgba"]);
        let shot = inspect::Pixels::read(preview::wait(&mut s.m, true).unwrap()).unwrap();
        let w = shot.w.min(shot.h * 16 / 9);
        let bands = [1, 3, 5].map(|i| {
            let [r, g, b, _] = shot.at((shot.w - w) / 2 + w * i / 6, shot.h / 2);
            [r, g, b]
        });
        let gray = if id.starts_with("srgb") { 46 } else { 118 };
        let soft = if id == "straight" {
            [129, 83, 48]
        } else {
            expected
        };
        let reference = [expected, soft, [gray; 3]];
        report::verify_exr_black(&app.session, reference);
        eprintln!("EXR RGB {id} output={bands:?} reference={reference:?}");
        let mut verify = |values: [[u8; 3]; 3]| {
            let diff = values
                .into_iter()
                .flatten()
                .zip(reference.into_iter().flatten())
                .map(|(x, y)| x.abs_diff(y))
                .max()
                .unwrap();
            assert!(diff <= 2, "{id} {values:?} expected {reference:?}");
            max_delta = max_delta.max(diff);
        };
        verify(bands);
        if desktop {
            let rgb = exr_desktop(app);
            verify([rgb[1], rgb[5], rgb[9]]);
        }
        if id == "lin_ap1_scene" {
            let generation = app.session.generation;
            let prev = app.prefs;
            let mut adjusted = prev;
            adjusted[prefs::img_ev] = 7;
            app.apply_prefs(adjusted, false);
            assert_eq!(generation, app.session.generation);
            assert!(app.session.ready && app.session.scan.is_none());
            let t = Instant::now();
            wait_for(app, |_| t.elapsed() >= Duration::from_millis(250));
            let s = &mut app.session;
            s.m.command(91, &["screenshot-raw", "window", "rgba"]);
            let shot = inspect::Pixels::read(preview::wait(&mut s.m, true).unwrap()).unwrap();
            let neutral = shot.at((shot.w - w) / 2 + 5 * w / 6, shot.h / 2);
            assert!(
                neutral[..3].iter().all(|x| x.abs_diff(85) <= 2),
                "{neutral:?}"
            );
            app.apply_prefs(prev, false);
            assert_eq!(generation, app.session.generation);
        }
    }
    eprintln!("EXR color checks max_delta={max_delta} desktop={desktop}");
    app.session.stop();
    app.session.audio_cfg = old;
    std::fs::remove_dir_all(temp).unwrap();
}
#[test]
#[ignore = "requires the Windows renderer"]
fn exr_ocio_output() {
    hidden_control_probe(|app| check_exr_gamuts(app, false));
}

fn check_exr_reference(app: &mut App, dir: PathBuf) {
    app.session.audio_cfg = prefs::Prefs::default();
    app.session.pause_on_start = true;
    for name in ["half", "mono", "range", "float", "color"] {
        app.session.open(vec![dir.join(format!("{name}.1001.exr"))]);
        wait_for(app, |a| {
            let s = &a.session;
            s.ready && s.st.pause && s.settled() && s.st.w == 3840 && s.st.h == 2160
        });
        app.session.backdrop(Backdrop::Black);
        unsafe {
            SetWindowPos(
                app.win,
                HWND_TOPMOST,
                64,
                64,
                1100,
                710,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            );
        }
        let start = Instant::now();
        wait_for(app, |_| start.elapsed() > Duration::from_millis(450));
        let s = &mut app.session;
        assert_eq!(s.st.out_gamma, "srgb");
        assert_eq!(s.st.fps, 60.);
        s.m.command(91, &["screenshot-raw", "window", "rgba"]);
        let shot = inspect::Pixels::read(preview::wait(&mut s.m, true).unwrap()).unwrap();
        let width = (shot.h * 16 / 9).min(shot.w);
        let sample =
            |i: usize, y: usize| shot.at((shot.w - width) / 2 + (i * 2 + 1) * width / 24, y);
        let desktop = exr_desktop(app);
        eprintln!("EXR4K {name} desktop {desktop:?}");
        for (i, display) in desktop.iter().enumerate() {
            let expected = match name {
                "range" if i >= 8 => {
                    let dark = (8..shot.h - 8)
                        .filter(|&y| sample(i, y)[..3].iter().any(|&v| v < 60))
                        .count();
                    eprintln!("EXR4K {name} stripe {i} dark {dark}/{}", shot.h - 16);
                    assert_eq!(dark, 0);
                    assert!(display.iter().all(|v| v.abs_diff(118) <= 8));
                    continue;
                }
                "range" => [if i == 0 { 118 } else { 255 }; 3],
                "color" => std::array::from_fn(|c| [118, 188, 225][(i + c) % 3]),
                "mono" if i == 11 => [118; 3],
                _ => [[0, 10, 36, 118, 188, 225, 255, 255, 255, 255, 85, 0][i]; 3],
            };
            for rgb in [&sample(i, shot.h / 2)[..3], display] {
                assert!(
                    rgb.iter().zip(expected).all(|(&v, e)| v.abs_diff(e) <= 2),
                    "{name} band {i} {rgb:?} expected {expected:?}"
                );
            }
        }
        let frames = app.session.seq.as_ref().unwrap().files.len();
        if frames >= 90 {
            app.session.m.set("pause", &Value::Flag(false));
            wait_for(app, |a| !a.session.st.pause && a.session.st.pos > 0.65);
            let mid = exr_desktop(app);
            assert!(
                mid[3].iter().all(|v| v.abs_diff(118) <= 2),
                "{name} playing {mid:?}"
            );
            wait_for(app, |a| a.session.st.pos > 1.15);
            // GetPixel can force a GPU readback. Only count steady playback
            // after all readbacks, using a longer sequence if available.
            let before = (app.session.st.drops, app.session.st.decoder_drops);
            let end = ((frames - 8) as f64 / 60.).min(6.);
            wait_for(app, |a| a.session.st.pos >= end);
            let st = &app.session.st;
            eprintln!(
                "EXR4K {name} playing {} s display drops {} decoder drops {} (after 1.15s: {} / {})",
                st.pos,
                st.drops,
                st.decoder_drops,
                st.drops - before.0,
                st.decoder_drops - before.1
            );
            assert_eq!(st.decoder_drops, before.1);
            app.session.m.set("pause", &Value::Flag(true));
            wait_for(app, |a| a.session.st.pause);
        }
    }
    app.session.stop();
    check_exr_gamuts(app, true);
}

fn check_sequences(app: &mut App) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples/sequence");
    if !dir.is_dir() {
        return;
    }
    app.session.pause_on_start = true;
    for ext in ["png16", "half", "float", "png8"] {
        let suffix = if ext.starts_with("png") { "png" } else { "exr" };
        let file = dir.join(format!("渲染, shot.{ext}.1001.{suffix}"));
        let at = Instant::now();
        app.session.open(vec![file]);
        wait_for(app, |a| {
            !a.session.loading
                && (!a.session.error.is_empty()
                    || a.session.ready
                        && a.session.settled()
                        && a.session.st.pause
                        && a.session.st.w > 0)
        });
        let t = &app.session.st;
        eprintln!(
            "SEQ {ext} {} {} {} {} fps={} dur={} first={}ms error={:?}",
            t.pix,
            t.alpha,
            t.gamma,
            t.codec,
            t.fps,
            t.dur,
            at.elapsed().as_millis(),
            app.session.error
        );
        assert!(app.session.ready);
        assert_eq!(app.session.seq.as_ref().unwrap().files.len(), 24);
        app.session.backdrop(Backdrop::Black);
        let rgb = frame_probe(app);
        eprintln!(
            "SEQ samples {ext} {rgb:?} target={} / {} {} premul={}",
            app.session.st.out_gamma,
            app.session.st.out_prim,
            app.session.st.gamma,
            app.session.st.alpha
        );
        assert_eq!(app.session.st.fps, 60.);
        assert!((app.session.st.dur - 0.4).abs() < 0.001);
        for (p, expected) in rgb
            .into_iter()
            .zip([0, if suffix == "png" { 59 } else { 85 }, 118])
        {
            assert!(
                p[..3].iter().all(|v| v.abs_diff(expected) <= 2),
                "{ext} {p:?}"
            );
        }
        if ext == "png16" {
            // Exercise the real paused decoder. A stray Ctrl+wheel must neither
            // advance a frame nor fall through to the volume handler.
            let mut p = unsafe {
                let dc = GetDC(app.win);
                let c = Canvas::new(dc, (app.v.w, app.v.h), 1.);
                app.v.paint(&c, &app.session, &app.displays, &mut app.qc);
                ReleaseDC(app.win, dc);
                let (x, y) = app.v.hits.iter().find(|(_, a)| *a == Seek).unwrap().0.mid();
                let px = |n: i32| (n as f32 * app.v.scale).round() as i32;
                POINT { x: px(x), y: px(y) }
            };
            assert_ne!(unsafe { ClientToScreen(app.win, &mut p) }, 0);
            let at = ((p.y as u16 as isize) << 16) | p.x as u16 as isize;
            let before = (app.session.st.time(), app.session.st.vol);
            app.event(WM_MOUSEWHEEL, (120 << 16) | 8, at);
            let start = Instant::now();
            wait_for(app, |_| start.elapsed() >= Duration::from_millis(120));
            assert_eq!((app.session.st.time(), app.session.st.vol), before);
            app.event(WM_MOUSEWHEEL, 120 << 16, at);
            wait_for(app, |a| {
                a.session.st.pause && ((a.session.st.time() - before.0) * 60. - 1.).abs() < 0.01
            });
        }
        let target = 12. / app.session.st.fps;
        app.session.seek(target);
        wait_for(app, |a| {
            a.session.settled() && (a.session.st.time() - target).abs() < 0.008
        });
        let file = app.session.seq.as_ref().unwrap().source(target).to_owned();
        for n in [1, 3, 10, sequence::DEFAULT_RATE] {
            let fps = sequence::RATES[n];
            app.action(SetSequenceRate(n));
            wait_for(app, |a| {
                let s = &a.session;
                s.ready
                    && s.settled()
                    && s.st.pause
                    && (s.st.fps - fps).abs() < 0.001
                    && (s.st.time() * fps - 12.).abs() < 0.1
                    && (s.st.dur * fps - 24.).abs() < 0.1
            });
            let s = &app.session;
            assert_eq!(s.seq.as_ref().unwrap().source(s.st.time()), file);
            eprintln!(
                "RETIME {ext} fps={} dur={} frame={}",
                s.st.fps,
                s.st.dur,
                s.st.time() * fps
            );
        }
        app.action(ChannelView(inspect::Channel::AlphaOnly));
        let alpha = frame_probe(app);
        eprintln!("SEQ alpha {ext} {alpha:?}");
        for (p, expected) in alpha.into_iter().zip([0, 128, 255]) {
            assert!(p[..3].iter().all(|v| v.abs_diff(expected) <= 1));
        }
        app.action(ChannelView(inspect::Channel::Rgb));
        let rgb = frame_probe(app);
        eprintln!("SEQ raw {ext} {rgb:?}");
        app.action(ChannelView(inspect::Channel::Composite));
    }
    app.session.stop();
    app.session.pause_on_start = false;
    app.session.open(vec![dir.with_file_name("h264-aac.mp4")]);
    wait_for(app, |a| {
        a.session.ready && a.session.st.audio == "aac" && a.session.st.pos > 0.05
    });
    assert!(app.session.seq.is_none());
    app.session.stop();
    let dir = dir.with_file_name("seqbench");
    if !dir.is_dir() {
        return;
    }
    for file in ["half.1001.exr", "float.1001.exr", "png16.1001.png"] {
        if !dir.join(file).exists() {
            continue;
        }
        let open = Instant::now();
        app.session.open(vec![dir.join(file)]);
        wait_for(app, |a| {
            a.session.ready && a.session.st.w > 0 && a.session.st.pos > 0.01
        });
        let first = open.elapsed().as_millis();
        let fps = app.session.st.fps;
        assert_eq!(fps, 60.);
        wait_for(app, |a| a.session.st.pos * fps >= 67. || a.session.st.eof);
        let elapsed = open.elapsed().as_millis();
        let st = &app.session.st;
        assert!(st.pos * fps >= 67.);
        let (drops, decode, w) = (st.drops, st.decoder_drops, st.w);
        app.session.m.set("pause", &Value::Flag(true));
        wait_for(app, |a| a.session.st.pause);
        let mut seeks = Vec::new();
        for frame in [12., 42., 6., 48., 24.] {
            let target = frame / fps;
            let now = Instant::now();
            app.session.seek(target);
            wait_for(app, |a| {
                a.session.settled() && (a.session.st.time() - target).abs() < 0.5 / fps
            });
            seeks.push(now.elapsed().as_millis());
        }
        eprintln!(
            "SEQPERF {file} w={w} fps={fps} first={first}ms end={elapsed}ms drop={drops} dec={decode} seek={seeks:?}"
        );
        app.session.stop();
    }
}

// Benchmark a real captured timeline. The hidden window cannot measure scan-out.
// A hit requires either the settled source PTS or a matching painted proxy.
fn drag_bench(app: &mut App, file: &str) {
    app.session.pause_on_start = true;
    if std::env::var_os("PV_DRAG_STRIP").is_some() {
        app.session.strip_enabled = true;
    }
    app.session.open(vec![
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("samples")
            .join(file),
    ]);
    wait_for(app, |a| {
        a.session.ready
            && a.session.settled()
            && a.session.st.pause
            && a.session.st.fps > 0.
            && a.session.st.dur > 0.
            && a.session.st.w > 0
    });
    let dual = std::env::var_os("PV_PAIR_TEST").is_some();
    if dual {
        let r = app.v.viewport();
        app.receive(
            vec![app.session.queue.current().unwrap().to_owned()],
            true,
            POINT {
                x: (r.2 as f32 * 0.75 * app.v.scale) as i32,
                y: (r.mid().1 as f32 * app.v.scale) as i32,
            },
        );
        wait_for(app, |a| a.compare.as_ref().is_some_and(|b| b.synced));
    }
    render(app, "drag");
    if dual {
        assert!(app.v.hits.iter().any(|(_, a)| *a == CompareEnd));
    }
    let old_title=std::mem::replace(&mut app.session.title,
        "《星海》角色预告片「晨光与星轨」_P1_角色动画与合成审片_第二版_场景003_复核_长文件名测试_1080p60.mp4".into());
    if let Some(out) = std::env::var_os("MPLAYER_TEST_FRAMES") {
        let dc = unsafe { GetDC(app.win) };
        for (theme, scale) in [(1, 1.), (2, 1.5), (2, 2.)] {
            skin::select(theme);
            let size = ((app.v.w as f32 * scale) as i32, (46. * scale) as i32);
            let c = Canvas::new(dc, size, scale);
            app.v.paint(&c, &app.session, &app.displays, &mut app.qc);
            c.save_frame(PathBuf::from(&out).join(format!("title-{}x{}.bgr", size.0, size.1)));
        }
        skin::select(app.prefs[prefs::appearance]);
        unsafe {
            ReleaseDC(app.win, dc);
        }
    }
    app.session.title = old_title;
    let track = app.v.hits.iter().find(|e| e.1 == Seek).unwrap().0;
    let scale = app.v.scale;
    let point = |n: i32| {
        let xy = |v: i32| (v as f32 * scale).round() as isize;
        xy(track.mid().1) << 16 | xy(track.0 + track.2 * n / 1000)
    };
    let source = |a: &App| {
        a.session.settled()
            && !a.session.st.seeking
            && (a.session.st.time() - a.v.seek).abs() * a.session.st.fps < 0.45
    };
    let dc = unsafe { GetDC(app.win) };
    let R(_, _, w, h) = app.v.viewport();
    let canvas = Canvas::new(dc, (w, h), 1.);
    let follow = |a: &mut App| {
        if a.displays.has_preview() {
            a.draw_plane(&canvas, R(0, 0, w, h));
            unsafe {
                GdiFlush();
            }
            a.displays.painted(a.v.seek)
        } else {
            source(a)
        }
    };
    let warm: u64 = std::env::var("PV_DELAY_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5000);
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(warm) {
        app.tick();
        std::thread::sleep(Duration::from_millis(4));
    }
    let mut samples = vec![];
    let mut moving = Vec::new();
    for pass in 0..3 {
        let mut hits = 0;
        let mut proxies = 0;
        let before = app.session.restarts;
        let t = Instant::now();
        let mut last = 0;
        for i in 0..120 {
            last = 50 + 14 * if i < 60 { i } else { 119 - i } + i / 60 + 35 * pass;
            let now = Instant::now();
            app.event(
                if i == 0 { WM_LBUTTONDOWN } else { WM_MOUSEMOVE },
                1,
                point(last),
            );
            let deadline = Duration::from_secs_f64((i + 1) as f64 / 60.);
            let mut hit = false;
            loop {
                app.tick();
                if !hit && follow(app) {
                    hit = true;
                    proxies += usize::from(app.displays.has_preview());
                    let elapsed = now.elapsed();
                    moving.push(elapsed.as_micros());
                    if elapsed <= Duration::from_secs_f64(1. / 60.) {
                        hits += 1;
                    }
                }
                if t.elapsed() >= deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let release = Instant::now();
        let restarts = app.session.restarts - before;
        app.event(WM_LBUTTONUP, 0, point(last));
        wait_for(app, source);
        if dual {
            wait_for(app, |a| a.compare.as_ref().unwrap().synced);
            let b = app.compare.as_ref().unwrap();
            assert!((b.b.st.time() - app.v.seek).abs() * b.b.st.fps < 0.55);
        }
        eprintln!(
            "MOTION {file} pass={pass} warm={warm} hits={hits}/120 proxies={proxies} restarts={restarts} release_us={} error_frames={:.4}",
            release.elapsed().as_micros(),
            (app.session.st.time() - app.v.seek).abs() * app.session.st.fps
        );
        for x in [637, 182, 823, 427, 110, 711, 264, 539] {
            let start = Instant::now();
            app.event(WM_LBUTTONDOWN, 1, point(x));
            loop {
                app.tick();
                if follow(app) {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(6));
                std::thread::sleep(Duration::from_millis(1));
            }
            samples.push(start.elapsed().as_micros());
            app.event(WM_LBUTTONUP, 0, point(x));
            wait_for(app, source);
        }
    }
    moving.sort_unstable();
    if !moving.is_empty() {
        eprintln!(
            "MOVING count={} p50_us={} p95_us={}",
            moving.len(),
            moving[(moving.len() - 1) / 2],
            moving[(moving.len() * 95).div_ceil(100) - 1]
        );
    }
    samples.sort_unstable();
    eprintln!(
        "RANDOM {file} p50_us={} p95_us={} data={samples:?}",
        samples[11], samples[22]
    );
    if dual {
        assert!(app.session.quick.active() && app.compare.as_ref().unwrap().b.quick.active());
        app.action(CompareEnd);
        assert!(app.compare.is_none());
        app.session.stop();
    } else if app.session.quick.active() {
        // Holding still must restore the original. Releasing elsewhere cannot
        // promote a preview, and Shift must bypass the automatic proxy.
        app.event(WM_LBUTTONDOWN, 1, point(210));
        let active = app.session.quick.visible();
        if active {
            app.tick();
            assert!(follow(app));
            if let Some(dir) = std::env::var_os("MPLAYER_TEST_FRAMES") {
                eprintln!(
                    "PROXY target_frame={} width={w} height={h}",
                    (app.v.seek * app.session.st.fps).round()
                );
                canvas.save_frame(PathBuf::from(dir).join(format!("preview-{w}x{h}.bgr")));
            }
        }
        if active {
            wait_for(app, |a| a.session.drag_target().is_some() && source(a));
            assert!(
                app.session.quick.visible(),
                "overlay retired before source composition"
            );
        }
        wait_for(app, |a| source(a) && !a.session.quick.visible());
        app.event(WM_MOUSEMOVE, 1, point(315));
        app.event(WM_LBUTTONUP, 0, point(736));
        wait_for(app, source);
        wait_for(app, |a| !a.session.quick.visible());
        app.event(WM_LBUTTONDOWN, 5, point(280));
        app.event(WM_MOUSEMOVE, 5, point(282));
        assert!(!app.session.quick.visible());
        app.event(WM_LBUTTONUP, 0, point(282));
        wait_for(app, source);
        let hot_targets = [637, 182, 823, 427, 110, 711, 264, 539];
        let all_hot = hot_targets.iter().all(|&x| {
            app.session
                .quick
                .at(app
                    .session
                    .st
                    .snap(f64::from(x) * app.session.st.dur / 1000.))
                .is_some()
        });
        app.action(Play);
        wait_for(app, |a| !a.session.st.pause);
        app.event(WM_LBUTTONDOWN, 1, point(302));
        app.event(WM_LBUTTONUP, 0, point(302));
        wait_for(app, |a| {
            a.session.settled()
                && !a.session.st.pause
                && !a.session.quick.visible()
                && (a.session.st.pos - a.v.seek).abs() < 0.2
        });
        app.action(Play);
        wait_for(app, |a| a.session.st.pause);
        // Same build, pointer captured throughout. Wait for every target
        // before sending the next one so a slow source cannot hide misses.
        if active {
            for enabled in [true, false] {
                app.prefs[prefs::quick_mp4] = enabled as usize;
                app.tick();
                app.event(WM_LBUTTONDOWN, 1, point(300));
                wait_for(app, |a| source(a) && !a.session.quick.visible());
                let mut elapsed = Vec::new();
                let mut cached = 0;
                for x in hot_targets.into_iter().cycle().take(24) {
                    let start = Instant::now();
                    app.event(WM_MOUSEMOVE, 1, point(x));
                    loop {
                        app.tick();
                        if follow(app) {
                            break;
                        }
                        assert!(start.elapsed() < Duration::from_secs(6));
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    elapsed.push(start.elapsed().as_micros());
                    cached += usize::from(app.displays.has_preview());
                }
                app.event(WM_LBUTTONUP, 0, point(539));
                wait_for(app, source);
                elapsed.sort_unstable();
                eprintln!(
                    "HELD fast={enabled} cached={cached}/24 p50_us={} p95_us={} data={elapsed:?}",
                    elapsed[11], elapsed[22]
                );
                if enabled
                    && all_hot
                    && matches!(file, "stress/scrub60.mp4" | "stress/scrub60.mov")
                    && !studio::pressure(Instant::now()).0
                {
                    assert!(
                        cached >= 22,
                        "warm drag lost its short-clip previews after playback"
                    );
                }
            }
            app.prefs[prefs::quick_mp4] = 1;
        }
        app.session.stop();
        assert!(!app.session.quick.active());
        eprintln!("REST cached={active} different_release=ok fine=ok resume=ok stop=ok");
    }
    drop(canvas);
    unsafe {
        ReleaseDC(app.win, dc);
    }
}

// Exercise the same UI event path with a real multi-program TS, then a
// 23.976 fps clip whose grey level encodes its frame number modulo 16.
fn check_rescan(app: &mut App) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples/extra");
    let file = dir.join("programs.ts");
    if !file.is_file() {
        return;
    }
    let software = app.session.software;
    let pause = app.session.pause_on_start;
    app.session.software = true;
    app.session.pause_on_start = true;
    app.session.open(vec![file]);
    wait_for(app, |a| {
        a.session.ready
            && a.session.settled()
            && a.session.st.editions.len() == 2
            && a.session.st.pause
    });
    eprintln!(
        "TS start hz={} codec={}",
        app.session.st.hz, app.session.st.audio
    );
    app.action(Program(1));
    wait_for(app, |a| a.session.st.edition == 1 && !a.session.st.seeking);
    app.session.seek(1.2);
    wait_for(app, |a| {
        a.session.settled() && (a.session.st.time() - 1.2).abs() < 0.05
    });
    let t = app.session.st.time();
    eprintln!(
        "TS switched hz={} codec={}",
        app.session.st.hz, app.session.st.audio
    );
    app.action(TsRetry);
    assert!(!app.session.ready);
    wait_for(app, |a| {
        a.session.ready
            && a.session.settled()
            && !a.session.st.seeking
            && a.session.st.hz == 48000
            && (a.session.st.time() - t).abs() < 0.05
            && a.session.st.w > 0
    });
    let st = &app.session.st;
    eprintln!(
        "TS rescan t={t:.4} after={:.4} edition={} pause={} audio={}",
        st.time(),
        st.edition,
        st.pause,
        st.hz
    );
    assert!(st.pause && st.edition == 1 && (st.time() - t).abs() < 0.05);
    app.session.stop();
    app.session.software = software;
    app.session.pause_on_start = pause;
}

fn check_local_cache(app: &mut App, file: PathBuf) {
    use zune_jpeg::{JpegDecoder, zune_core::bytestream::ZCursor};
    app.session.pause_on_start = false;
    app.session.open(vec![file]);
    wait_for(app, |a| {
        a.session.settled() && a.session.st.time() > 0.25 && a.session.st.dur > 300.
    });
    assert!(!app.session.quick.active());
    app.action(Play);
    wait_for(app, |a| a.session.st.pause);
    let fps = app.session.st.fps;
    eprintln!("CACHE codec={}", app.session.st.codec);
    let mut checked = 0;
    for n in [0usize, 5000, 303, 7000, 2500, 5011, 7666] {
        let t = n as f64 / fps;
        app.session.seek(t);
        wait_for(app, |a| {
            a.session.settled()
                && (a.session.st.time() - t).abs() * fps < 0.5
                && a.session.quick.at(t).is_some()
        });
        let next = (n + 5) as f64 / fps;
        wait_for(app, |a| a.session.quick.at(next).is_some());
        for j in n..=n + 5 {
            let jpeg = app.session.quick.at(j as f64 / fps).unwrap();
            let image = JpegDecoder::new(ZCursor::new(jpeg)).decode().unwrap();
            let expected = ((j % 16) * 14 * 255 / 219) as i32;
            assert!(
                (i32::from(image[0]) - expected).abs() <= 4,
                "frame {j}, got {}, expected {expected}",
                image[0]
            );
            checked += 1;
        }
        app.session.begin_drag();
        app.session.scrub(next, false);
        assert!(app.session.quick.visible());
        eprintln!(
            "LONG n={n} pts={} fps={fps} next={next}",
            app.session.st.time()
        );
        app.session.finish_drag(Some(next));
        wait_for(app, |a| {
            a.session.settled()
                && (a.session.st.time() - next).abs() * fps < 0.5
                && !a.session.quick.visible()
        });
    }
    assert!(app.session.quick.at(0.).is_none());
    app.session.stop();
    assert!(!app.session.quick.active());
    eprintln!(
        "LONG verified {checked} individual input frame IDs, eviction and seven exact releases"
    );
}

fn motion_bench(app: &mut App) {
    if let Some(file) = std::env::var_os("PV_LONG_SCRUB") {
        check_rescan(app);
        return check_local_cache(app, PathBuf::from(file));
    }
    if let Ok(file) = std::env::var("PV_DRAG_TEST") {
        return drag_bench(app, &file);
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples");
    app.session.pause_on_start = true;
    if let Ok(file) = std::env::var("PV_OPEN_FILE") {
        let home = Instant::now();
        while home.elapsed() < Duration::from_millis(900) {
            app.tick();
            unsafe {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        let start = Instant::now();
        app.session.open(vec![root.join(&file)]);
        wait_for(app, |a| {
            a.session.ready
                && a.session.settled()
                && a.session.st.pause
                && a.session.st.dur > 0.
                && a.session.st.w > 0
        });
        let st = &app.session.st;
        eprintln!(
            "LAUNCH {file} us={} fps={} hw={} alpha={} audio={} prim={} tracks={} errors={}",
            start.elapsed().as_micros(),
            st.fps,
            st.hw,
            st.has_alpha(),
            st.audio,
            st.prim,
            st.tracks.len(),
            app.session.m.setting_errors()
        );
        return;
    }
    for file in [
        "h264-aac.mp4",
        "h264.mov",
        "stress/4k60.mov",
        "stress/8k24.mp4",
        "stress/4k-alpha.mov",
    ] {
        for pass in 0..2 {
            let start = Instant::now();
            app.session.open(vec![root.join(file)]);
            wait_for(app, |a| {
                let s = &a.session;
                s.ready && s.settled() && s.st.pause && s.st.dur > 0. && s.st.w > 0 && s.st.fps > 0.
            });
            eprintln!(
                "OPEN {file} {pass} us={} fps={}",
                start.elapsed().as_micros(),
                app.session.st.fps
            );
            for frac in [0.61, 0.16, 0.82, 0.42, 0.12, 0.71, 0.26, 0.53] {
                let target = app.session.st.snap(frac * app.session.st.dur);
                let before = app.session.restarts;
                let arrived = |a: &App| {
                    a.session.restarts > before
                        && a.session.settled()
                        && (a.session.st.time() - target).abs() * a.session.st.fps < 0.45
                };
                let drag = Instant::now();
                app.session.begin_drag();
                app.v.drag = Seek;
                app.v.seek = target;
                app.session.scrub(target, false);
                wait_for(app, arrived);
                let follow = drag.elapsed();
                // Let already queued completion events drain, as when the mouse rests.
                for _ in 0..3 {
                    std::thread::sleep(Duration::from_millis(5));
                    app.tick();
                }
                let release = Instant::now();
                app.v.drag = Blank;
                app.session.finish_drag(Some(target));
                wait_for(app, arrived);
                eprintln!(
                    "SEEK {file} {pass} follow={} release={}",
                    follow.as_micros(),
                    release.elapsed().as_micros()
                );
            }
        }
    }
}
fn run_hidden(reference: Option<PathBuf>) {
    unsafe {
        if std::env::var_os("PV_EDGE_TEST").is_some()
            || std::env::var_os("PV_EXR_REFERENCE").is_some()
        {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        let mut token = 0;
        GdiplusStartup(
            &mut token,
            &GdiplusStartupInput {
                GdiplusVersion: 1,
                ..Default::default()
            },
            null_mut(),
        );
        let class = wide(if reference.is_some() {
            "PvPlayer.Reference"
        } else {
            "PvPlayer.Test"
        });
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(window),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            STYLE,
            0,
            0,
            1100,
            710,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        );
        assert!(!hwnd.is_null());
        let target = drop_zone::register(hwnd).expect("register STA drop target");
        drop(target);
        let create = Instant::now();
        let mut app = App::create(
            hwnd,
            std::env::var_os("PV_OPEN_FILE").is_some() && std::env::var_os("PV_NOWARM").is_none(),
        )
        .unwrap();
        eprintln!("create_us={}", create.elapsed().as_micros());
        if let Some(path) = std::env::var_os("PV_REAL_CLIP") {
            let dir = PathBuf::from(std::env::var_os("PV_REAL_DIR").unwrap());
            app.session.pause_on_start = true;
            app.session.open(vec![PathBuf::from(path)]);
            wait_for(&mut app, |a| {
                a.session.ready
                    && a.session.st.pause
                    && a.session.settled()
                    && a.session.st.fps > 1.
            });
            app.session.notes.remember = false;
            app.session.notes.items =
                std::fs::read_to_string(std::env::var_os("PV_REAL_ROWS").unwrap())
                    .unwrap()
                    .lines()
                    .map(|l| notes::Note::parse(l).unwrap())
                    .collect();
            let now = Instant::now();
            app.v.review.job = Some(
                movie::start(&app.session, dir.join("feedback.mp4"), [0; 4], [false; 5]).unwrap(),
            );
            app.v.report = Some(
                report::Report::new(&app.session)
                    .unwrap()
                    .start(dir.join("feedback.html"))
                    .unwrap(),
            );
            wait_until(&mut app, 180, |a| {
                a.v.review.job.is_none() && a.v.report.is_none()
            });
            eprintln!("{:?} result={:?}", now.elapsed(), app.v.review.last_export);
            assert_eq!(app.v.review.last_export, Some(Ok(dir.join("feedback.mp4"))));
            let html = std::fs::read_to_string(dir.join("feedback.html")).unwrap();
            assert_eq!(
                html.matches("<figure>").count(),
                app.session.notes.items.len()
            );
            app.session.notes.reset();
            app.shutdown();
            drop(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        if let Some(dir) = std::env::var_os("PV_REVIEW_TEST") {
            let dir = PathBuf::from(dir);
            app.session.pause_on_start = true;
            app.session.open(vec![
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples/stress/scrub60.mp4"),
            ]);
            wait_for(&mut app, |a| {
                a.session.ready
                    && a.session.st.pause
                    && a.session.settled()
                    && a.session.st.fps > 1.
            });
            app.session.notes.remember = false;
            app.session.notes.items.clear();
            let text = "这里需要把描边加粗，右侧标题往左移动一点，避免转场时遮住后面的文字。检查边缘的透明度和文字对齐。";
            app.session
                .notes
                .mark(120, notes::Region([2000, 2000, 5000, 6000]), text)
                .unwrap();
            app.session.notes.range(180, 360, "检查节奏及文字").unwrap();
            app.session
                .notes
                .range(240, 400, "MotionDesignLongNameWithoutSpacesWith0123456789")
                .unwrap();
            app.action(Tab(Panel::Notes));
            app.layout();
            for (panel_width, scale, light) in [
                (288, 1.0, false),
                (320, 1.25, true),
                (384, 1.5, false),
                (384, 2.0, true),
            ] {
                let mut v = View {
                    w: 1024,
                    h: 720,
                    scale,
                    panel_width,
                    panel: Panel::Notes,
                    tips: true,
                    pen: ink::Tool::Arrow,
                    ink: 2,
                    ..Default::default()
                };
                v.review.height = 34;
                let dc = GetDC(hwnd);
                let size = ((v.w as f32 * scale) as i32, (v.h as f32 * scale) as i32);
                let mut c = Canvas::new(dc, size, scale);
                c.p = if light { skin::LIGHT } else { skin::DARK };
                v.paint(&c, &app.session, &app.displays, &mut app.qc);
                let seek = v.hits.iter().find(|e| e.1 == Seek).unwrap().0;
                let lane = v.hits.iter().find(|e| e.1 == Lane).unwrap().0;
                let play = v.hits.iter().find(|e| e.1 == Play).unwrap().0;
                assert!(seek.1 + seek.3 <= lane.1 && lane.1 + lane.3 <= play.1);
                for (tool, name) in ink::Tool::ALL {
                    let hit = v.hits.iter().find(|p| p.1 == Pen(tool)).unwrap().0;
                    v.mouse = hit.mid();
                    v.hover = Some(Instant::now() - Duration::from_millis(400));
                    assert_eq!(v.hit(), Pen(tool));
                    assert_eq!(v.hint().map(|v| v.1), Some(name));
                }
                for j in 0..5 {
                    let b = v.hits.iter().find(|p| p.1 == PenColor(j)).unwrap().0;
                    v.mouse = b.mid();
                    assert!(b.2 >= 30 && b.3 >= 30);
                    assert_eq!(v.hit(), PenColor(j));
                }
                c.save_frame(dir.join(format!("tools-{}x{}.bgr", size.0, size.1)));
                drop(c);
                ReleaseDC(hwnd, dc);
            }
            render(&mut app, "feedback");
            let row = app.v.hits.iter().find(|e| e.1 == NoteRow(120)).unwrap().0;
            assert!(row.3 > 64);
            let point = app.v.hits.iter().find(|e| e.1 == Marker(120)).unwrap().0;
            app.v.mouse = point.mid();
            assert!(app.start_marker(Marker(120), true));
            app.v.mouse.0 += 100;
            app.move_marker(false);
            assert!(app.v.review.drag_hint().is_some());
            let drag = app.v.review.drag.take().unwrap();
            app.end_marker(drag);
            assert!(app.session.notes.items[0].end > 120);
            app.session.notes.history(0, false).unwrap();
            assert_eq!(app.session.notes.items[0].end, 120);
            app.action(EditNote(120));
            assert!(app.v.editor_box(&app.session).unwrap().3 > 24);
            app.end_input(true);
            assert_eq!(app.session.notes.items[0].text, text);
            let html = dir.join("review.html");
            app.v.report = Some(
                report::Report::new(&app.session)
                    .unwrap()
                    .start(html.clone())
                    .unwrap(),
            );
            wait_for(&mut app, |a| a.v.report.is_none());
            let html = std::fs::read_to_string(html).unwrap();
            assert!(
                !html.contains("PvPlayer")
                    && html.contains(text)
                    && html.contains("data:image/jpeg;base64,")
            );
            for (ae, name) in [(true, "timeline.jsx"), (false, "timeline.xml")] {
                movie::exchange(&app.session, &dir.join(name), ae).unwrap();
            }
            let now = Instant::now();
            app.v.review.job = Some(
                movie::start(&app.session, dir.join("1080p.mp4"), [0; 4], [false; 5]).unwrap(),
            );
            wait_for(&mut app, |a| a.v.review.job.is_none());
            eprintln!("1080p export {:?} {:?}", now.elapsed(), app.session.notice);
            assert!(dir.join("1080p.mp4").is_file());
            assert_eq!(app.v.review.last_export, Some(Ok(dir.join("1080p.mp4"))));
            assert_eq!(app.v.review.export_label(), "已导出 ▾");
            app.v.review.job = Some(
                movie::start(&app.session, dir.join("1080p.mp4"), [0; 4], [false; 5]).unwrap(),
            );
            wait_for(&mut app, |a| a.v.review.job.is_none());
            assert_eq!(app.v.review.export_label(), "失败 ▾");
            assert!(dir.join("1080p.mp4").is_file());
            app.session.notes.reset();
            app.shutdown();
            drop(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        if let Some(file) = std::env::var_os("PV_DOC_CLIP") {
            SetWindowPos(
                hwnd,
                null_mut(),
                0,
                0,
                1152,
                808,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOZORDER,
            );
            app.layout();
            capture_documentation(&mut app, file.into());
            drop(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        if std::env::var_os("PV_IDLE_PROBE").is_some() {
            resident_cycles(&mut app);
            app.shutdown();
            drop(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        if std::env::var_os("PV_EDGE_TEST").is_some() {
            measure_edge(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        if let Some(dir) = std::env::var_os("PV_LAYOUT_FIXTURES") {
            stress_layout(&mut app, PathBuf::from(dir));
            drop(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        if std::env::var_os("PV_MOTION_BENCH").is_some() {
            motion_bench(&mut app);
            drop(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        if let Some(path) = reference {
            realtime(&mut app, path);
            drop(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        if let Some(dir) = std::env::var_os("PV_EXR_REFERENCE") {
            check_exr_reference(&mut app, dir.into());
            drop(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        if let Some(file) = std::env::var_os("PV_EXR_TEST") {
            app.session.m.request_log_messages("warn");
            let start = Instant::now();
            app.session.pause_on_start = true;
            app.session.open(vec![file.into()]);
            wait_for(&mut app, |a| {
                !a.session.error.is_empty()
                    || a.session.ready
                        && a.session.settled()
                        && a.session.st.w > 0
                        && a.session.st.dur > 0.
            });
            let s = &app.session;
            let q = s.seq.as_ref().unwrap();
            let l = q.layers.as_ref().unwrap();
            eprintln!(
                "EXR {:?} passes={} active={} pix={} alpha={} fps={} sec={} frames={} err={}",
                start.elapsed(),
                l.list.len(),
                l.list[l.selected].name,
                s.st.pix,
                s.st.alpha,
                s.st.fps,
                s.st.dur,
                q.files.len(),
                s.error
            );
            assert!(s.ready && s.st.has_alpha());
            assert!((s.st.dur - q.files.len() as f64 / q.fps).abs() < 0.001);
            let pass = l.list.iter().position(|p| p.name == "Alpha.V").unwrap();
            if std::env::var_os("PV_EXR_FULL").is_some() {
                let frame_count = q.files.len();
                let dur = s.st.dur;
                for index in 0..2 {
                    let begin = Instant::now();
                    app.session.toggle();
                    wait_for(&mut app, |a| {
                        !a.session.st.eof && a.session.st.time() < 0.25 && !a.session.st.pause
                    });
                    let mut high = 0.;
                    let mut seen = 0;
                    loop {
                        app.tick();
                        let now = app.session.st.time();
                        if now > high {
                            seen += 1;
                            high = now;
                        }
                        if high > dur - 0.09 && app.session.st.eof {
                            break;
                        }
                        assert!(
                            app.session.error.is_empty() && begin.elapsed().as_secs() < 240,
                            "EXR {} pos={high} elapsed={:?}",
                            app.session.error,
                            begin.elapsed()
                        );
                        std::thread::sleep(Duration::from_millis(3));
                    }
                    eprintln!(
                        "PASS {index} frames={frame_count} changes={seen} end={high} wall={:.3}s",
                        begin.elapsed().as_secs_f64()
                    );
                    assert!(high > dur - 0.09 && seen > 10);
                }
                app.session.stop();
                drop(app);
                DestroyWindow(hwnd);
                GdiplusShutdown(token);
                return;
            }
            let t = 12. / q.fps;
            app.session.seek(t);
            wait_for(&mut app, |a| {
                a.session.settled() && (a.session.st.time() - t).abs() < 0.021
            });
            app.action(SelectPass(pass));
            wait_for(&mut app, |a| {
                a.session.ready && a.session.settled() && !a.session.st.has_alpha()
            });
            eprintln!(
                "switched layer pix={} time={}",
                app.session.st.pix,
                app.session.st.time()
            );
            assert!((app.session.st.time() - t).abs() < 0.021);
            app.session.toggle();
            wait_for(&mut app, |a| a.session.st.time() > t + 0.09);
            app.session.stop();
            drop(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        if std::env::var_os("PV_SEQ_ONLY").is_some() {
            app.session.m.request_log_messages("warn");
            check_sequences(&mut app);
            drop(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        if std::env::var_os("PV_DEMO").is_some() {
            let mut cfg = app.prefs;
            cfg[prefs::appearance] = 2;
            app.apply_prefs(cfg, false);
            app.session.open(vec![
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples/Prism.mp4"),
            ]);
            app.action(Scopes);
            wait_for(&mut app, |a| a.session.scopes.revision > 0);
            assert_eq!(app.session.scopes.layout_for_test(), 4);
            let start = Instant::now();
            let mut frames = 0;
            while start.elapsed().as_millis() < 4800 {
                app.tick();
                let target = (start.elapsed().as_millis() * 30 / 1000) as usize;
                if frames <= target {
                    render(&mut app, &format!("live-{frames:03}"));
                    frames += 1;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            eprintln!(
                "DEMO frames {frames} scopes {}",
                app.session.scopes.revision
            );
            drop(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        let orig = (app.v.w, app.v.h);
        let check_frame = |window| {
            use proptest::prelude::*;
            let size = || {
                let mut r = RECT::default();
                assert_ne!(GetClientRect(window, &mut r), 0);
                (r.right, r.bottom)
            };
            let initial = size();
            proptest::test_runner::TestRunner::new(
                proptest::test_runner::Config::with_source_file(file!()),
            )
            .run(&prop::collection::vec(any::<bool>(), 1..10), |active| {
                for flag in active {
                    SendMessageW(window, WM_NCACTIVATE, flag as usize, 0);
                    prop_assert_eq!(SendMessageW(window, WM_NCPAINT, 1, 0), 0);
                    prop_assert_eq!(size(), initial);
                }
                Ok(())
            })
            .unwrap();
            initial
        };
        assert_eq!(check_frame(hwnd), (1100, 710));
        let dc = GetDC(hwnd);
        for (n, name) in [(1, "light"), (2, "dark")] {
            let mut config = app.prefs;
            config[prefs::appearance] = n;
            app.apply_prefs(config, false);
            app.event(WM_THEMECHANGED, 0, 0);
            assert_eq!(skin::current().dark, n == 2);
            let folder = std::env::var_os("MPLAYER_TEST_FRAMES").map(|dir| {
                let path = PathBuf::from(dir).join(name);
                std::fs::create_dir_all(&path).unwrap();
                path.into_os_string()
            });
            prefs::validate_layout(dc, folder.as_deref());
            menu::test_tree(&app, dc, folder.as_deref());
            render(&mut app, name);
            if n == 2 && folder.is_some() {
                app.v.motion = true;
                for i in 0..=24 {
                    app.v.launch_at = Some(Instant::now() - Duration::from_millis(i * 20));
                    render(&mut app, &format!("launch-{i:02}"));
                }
                app.v.launch_at = None;
            }
        }
        ReleaseDC(hwnd, dc);
        app.apply_prefs(Default::default(), false);
        render(&mut app, "empty");
        for fkey in [116, 118] {
            app.key(fkey, false);
            assert_eq!(IsWindowEnabled(hwnd), 0);
            let cls = wide("PvPlayer.Options");
            let dialog = FindWindowExW(null_mut(), null_mut(), cls.as_ptr(), null());
            assert!(!dialog.is_null());
            assert_eq!(GetWindow(dialog, GW_OWNER), hwnd);
            check_frame(dialog);
            let original_theme = skin::current().dark;
            if fkey == 116 {
                SendMessageW(dialog, WM_KEYDOWN, 9, 0);
                // Force the opposite of the system theme without applying.
                for _ in 0..if original_theme { 1 } else { 2 } {
                    SendMessageW(dialog, WM_KEYDOWN, 39, 0);
                }
                assert_ne!(skin::current().dark, original_theme);
            }
            SendMessageW(dialog, WM_KEYDOWN, 40, 0);
            SendMessageW(dialog, WM_KEYDOWN, 9, 0);
            SendMessageW(dialog, WM_KEYDOWN, 32, 0);
            SendMessageW(dialog, WM_KEYDOWN, 27, 0);
            wait_for(&mut app, |_| IsWindowEnabled(hwnd) != 0);
            assert_eq!(app.prefs, prefs::Prefs::default());
            assert_eq!(skin::current().dark, original_theme);
        }
        let before_panel = app.host;
        app.shortcut(119, false, false, true, false);
        assert!(app.v.panel == Panel::Quality);
        app.action(Hide);
        assert!(app.v.panel == Panel::None);
        assert_eq!(app.host, before_panel);
        let before_width = app.v.w;
        app.key(117, false);
        assert!(app.v.panel == Panel::Queue);
        assert_eq!(app.host, before_panel);
        assert!(app.v.w >= before_width);
        app.key(117, false);
        assert!(app.v.panel == Panel::None);
        assert_eq!(app.v.w, before_width);
        assert_eq!(app.host, before_panel);
        let do_click = |app: &mut App, a: Action| {
            let r = app.v.hits.iter().find(|item| item.1 == a).unwrap().0;
            let (x, y) = r.mid();
            let scale = app.v.scale;
            let l = ((y as f32 * scale) as isize) << 16 | (x as f32 * scale) as isize;
            app.event(WM_LBUTTONDOWN, 0, l);
            app.event(WM_LBUTTONUP, 0, l);
        };
        let initial = app.prefs;
        for k in 1..=6 {
            app.apply_prefs(initial.exercise(k), false);
            wait_for(&mut app, |a| a.session.m.sets_waiting() == 0);
        }
        app.apply_prefs(initial, false);
        wait_for(&mut app, |a| a.session.m.sets_waiting() == 0);
        assert_eq!(app.session.m.setting_errors(), 0);
        assert!(
            !app.v
                .hits
                .iter()
                .any(|(r, act)| r.1 > app.v.h - 84
                    && matches!(act, Open | Options(_) | Info | Alpha))
        );
        app.shortcut(66, false, true, false, false);
        assert!(app.v.frameless);
        app.action(Frameless);
        assert!(!app.v.frameless);
        app.shortcut(87, false, false, true, false);
        assert!(app.prefs.flag(prefs::waveform));
        app.shortcut(87, false, false, true, false);
        let before = app.v.viewport();
        app.shortcut(77, false, false, true, false);
        assert_eq!(app.v.viewport(), before, "meters must not take video space");
        assert!(app.displays.audio.open);
        let audio = app.displays.audio.hwnd;
        assert!(!audio.is_null() && GetWindow(audio, GW_OWNER) == hwnd);
        app.key(120, false);
        let scope = app.displays.scopes.hwnd;
        assert!(!scope.is_null() && scope != audio && GetWindow(scope, GW_OWNER) == hwnd);
        assert!(app.displays.audio.open && app.displays.scopes.open);
        assert_eq!(app.v.viewport(), before);
        let mut upper = RECT::default();
        let mut lower = RECT::default();
        GetWindowRect(scope, &mut upper);
        GetWindowRect(audio, &mut lower);
        assert!(upper.bottom <= lower.top && upper.left == lower.left);
        assert_eq!(GetWindowLongW(audio, GWL_STYLE) as u32 & WS_CHILD, 0);
        app.action(FloatScope);
        assert!(app.displays.scopes.floating());
        app.action(FloatScope);
        assert!(!app.displays.scopes.floating());
        APP.with(|cell| assert!(cell.replace(Some(app)).is_none()));
        SendMessageW(scope, WM_CLOSE, 0, 0);
        let mut app = APP.with(|cell| cell.take().unwrap());
        assert!(!app.displays.scopes.open && app.displays.audio.open);
        assert_eq!(app.v.viewport(), before);
        app.shortcut(77, false, false, true, false);
        assert!(!app.displays.audio.open);
        // Exercise both toolbar hit targets with a real owned window and
        // route Escape back through its Win32 procedure.
        render(&mut app, "external-before");
        do_click(&mut app, Scopes);
        do_click(&mut app, AudioDock);
        assert_eq!(app.v.viewport(), before);
        assert!(app.displays.audio.open && app.displays.scopes.open);
        APP.with(|cell| assert!(cell.replace(Some(app)).is_none()));
        SendMessageW(audio, WM_KEYDOWN, 27, 0);
        SendMessageW(scope, WM_KEYDOWN, 27, 0);
        let mut app = APP.with(|cell| cell.take().unwrap());
        assert!(!app.displays.scopes.open && !app.displays.audio.open);
        assert_eq!(app.v.viewport(), before);
        app.key(9, false);
        assert!(app.v.panel == Panel::Media);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples");
        app.session.open(vec![dir.join("missing-file.mov")]);
        wait_for(&mut app, |a| !a.session.error.is_empty());
        // Send the same UTF-16 DROPFILES payload as a Windows Explorer multi-drop.
        use windows_sys::Win32::System::Memory::*;
        let mut paths = wide(dir.join("alpha-xq.mov"));
        paths.extend(wide(dir.join("alpha-4444.mov")));
        paths.push(0);
        let n = size_of::<DROPFILES>();
        let handle = GlobalAlloc(GMEM_MOVEABLE, n + paths.len() * 2);
        let header = GlobalLock(handle).cast::<DROPFILES>();
        assert!(!header.is_null());
        header.write(DROPFILES {
            pFiles: n as u32,
            fWide: 1,
            ..Default::default()
        });
        header
            .add(1)
            .cast::<u16>()
            .copy_from_nonoverlapping(paths.as_ptr(), paths.len());
        GlobalUnlock(handle);
        app.event(WM_DROPFILES, handle as usize, 0);
        wait_for(&mut app, |a| {
            a.session.ready && a.session.st.pos > 0.15 && a.session.st.has_alpha()
        });
        assert!(app.session.error.is_empty());
        assert_eq!(app.session.title, "alpha-4444.mov");
        render(&mut app, "alpha");
        do_click(&mut app, Play);
        wait_for(&mut app, |a| a.session.st.pause);
        do_click(&mut app, Seek);
        wait_for(&mut app, |a| (a.session.st.pos - 1.5).abs() < 0.07);
        app.shortcut(70, false, false, false, false);
        wait_for(&mut app, |a| a.session.st.pos > 1.53 && a.session.st.pause);
        app.shortcut(68, false, false, false, false);
        wait_for(&mut app, |a| a.session.st.pos < 1.52 && a.session.st.pause);
        app.shortcut(71, false, false, true, false);
        assert_eq!(app.session.back, Backdrop::Black);
        app.key(117, false);
        let original = std::mem::replace(
            &mut app.session.queue,
            pvplayer::app::play_queue::PlayQueue::from_paths(Vec::new()),
        );
        let title=std::mem::replace(&mut app.session.title,"《星海》角色预告 · 光线与色彩研究  第一幕  场景 03  制作组审片  角色表演及合成_修订版_v012_Final_3840x2160.mov".into());
        app.session.queue =
            pvplayer::app::play_queue::PlayQueue::single(PathBuf::from(&app.session.title));
        app.v.tc_mode = 2;
        app.v.mouse = (281, app.v.h - 30);
        app.v.animate();
        render(&mut app, "queue-long");
        let rect = |a| app.v.hits.iter().find(|item| item.1 == a).unwrap().0;
        let tools = rect(Scopes);
        assert_eq!(rect(Pin).0 - (tools.0 + tools.2), view::kit::XL);
        for a in [Pin, Min, Max, Close] {
            assert_eq!(rect(a).mid().1, tools.mid().1);
            assert_eq!(rect(a).2, view::kit::XXL);
        }
        let timer = app.v.hits.iter().find(|p| p.1 == Time).unwrap().0;
        assert!(timer.2 < 400 && timer.3 == 28);
        assert!(
            app.v
                .hits
                .iter()
                .any(|(r, a)| *a == Pick(0) && (30..=38).contains(&r.3))
        );
        let row = rect(Pick(0));
        let old_motion = app.v.motion;
        app.v.motion = true;
        app.v.mouse = row.mid();
        app.v.hover_changed(Blank);
        render(&mut app, "queue-hover");
        assert!(app.v.marquee.is_some());
        app.v.motion = old_motion;
        app.session.queue = original;
        app.session.title = title;
        app.v.tc_mode = 0;
        app.v.mouse = (-1, -1);
        render(&mut app, "queue");
        app.v.mouse = app.v.hits.iter().find(|p| p.1 == Pick(0)).unwrap().0.mid();
        app.v.hover_changed(Blank);
        render(&mut app, "queue-short");
        assert!(app.v.marquee.is_none());
        do_click(&mut app, FilterQueue);
        assert!(app.v.search_active && app.v.input.is_none());
        let search = app.input.as_ref().unwrap().hwnd;
        let mut bounds = RECT::default();
        GetWindowRect(search, &mut bounds);
        let mut origin = POINT {
            x: bounds.left,
            y: bounds.top,
        };
        ScreenToClient(app.win, &mut origin);
        let box_rect = app.v.search_box();
        assert!(box_rect.hit((
            (origin.x as f32 / app.v.scale) as i32,
            (origin.y as f32 / app.v.scale) as i32
        )));
        SetWindowTextW(search, wide("alpha").as_ptr());
        wait_for(&mut app, |a| {
            a.v.query == "alpha" && a.v.matches.contains(&0)
        });
        app.end_input(false);
        assert!(app.v.query.is_empty() && !app.v.search_active);
        app.shortcut(70, false, true, false, false);
        assert!(app.v.search_active);
        app.end_input(true);
        app.v.mouse = (-1, -1);
        render(&mut app, "queue");
        let mut files = wide(dir.join("h264-aac.mp4"));
        files.push(0);
        let handle = GlobalAlloc(GMEM_MOVEABLE, n + files.len() * 2);
        let header = GlobalLock(handle).cast::<DROPFILES>();
        assert!(!header.is_null());
        header.write(DROPFILES {
            pFiles: n as u32,
            pt: POINT {
                x: ((app.v.w - 10) as f32 * app.v.scale) as i32,
                y: (160. * app.v.scale) as i32,
            },
            fWide: 1,
            ..Default::default()
        });
        header
            .add(1)
            .cast::<u16>()
            .copy_from_nonoverlapping(files.as_ptr(), files.len());
        GlobalUnlock(handle);
        app.event(WM_DROPFILES, handle as usize, 0);
        assert!(app.compare.is_none());
        assert_eq!(app.session.queue.len(), 3);
        assert_eq!(app.session.title, "alpha-4444.mov");
        assert_eq!(app.session.queue.cursor(), 0);
        eprintln!("PLAYLIST drop at right edge appended without switching");
        do_click(&mut app, Pick(1));
        wait_for(&mut app, |a| {
            a.session.ready && a.session.queue.cursor() == 1 && a.session.st.pos > 0.05
        });
        app.action(Prev);
        wait_for(&mut app, |a| {
            a.session.ready && a.session.queue.cursor() == 0 && a.session.st.pos > 0.05
        });
        app.session.seek(2.8);
        wait_for(&mut app, |a| {
            a.session.ready && a.session.queue.cursor() == 1
        });
        app.action(Hide);
        app.action(Full);
        assert!(app.v.full);
        wait_for(&mut app, |a| a.session.st.w > 0);
        assert!(app.v.hidden && !app.v.topbar);
        let stable = app.host;
        app.event(WM_MOUSEMOVE, 0, 200 | (148 << 16));
        app.tick();
        assert!(app.v.hidden && !app.v.topbar);
        app.event(WM_MOUSEMOVE, 0, 200 | (2 << 16));
        assert!(app.v.hidden && app.v.topbar);
        assert_eq!(stable, app.host);
        let edge = ((app.v.h as f32 * app.v.scale) as isize - 3) << 16;
        app.event(WM_MOUSEMOVE, 0, 200 | edge);
        wait_for(&mut app, |a| !a.v.hidden && a.v.slide == 0.);
        assert!(!app.v.topbar);
        assert_eq!(stable, app.host);
        app.event(WM_MOUSEMOVE, 0, 200 | (150 << 16));
        wait_for(&mut app, |a| a.v.hidden);
        assert_eq!(stable, app.host);
        app.key(27, false);
        assert!(!app.v.full);
        assert_eq!((app.v.w, app.v.h), orig);
        app.session.m.set("mute", &Value::Flag(true));
        app.session.open(vec![dir.join("h264-aac.mp4")]);
        wait_for(&mut app, |a| {
            a.session.ready && a.session.st.audio == "aac" && a.session.st.pos > 0.12
        });
        assert!(!app.session.st.has_alpha());
        let original_hw = app.session.st.hw.clone();
        app.action(ColorStrip);
        let clock = Instant::now();
        wait_for(&mut app, |a| {
            a.session.strip.colors.iter().flatten().count() >= 10
        });
        assert!(!app.session.st.pause && !app.session.st.eof);
        eprintln!(
            "STRIP playing 10/{} in {:?} rates {} {} {}",
            app.session.strip.colors.len(),
            clock.elapsed(),
            app.session.st.bitrate(0),
            app.session.st.bitrate(1),
            app.session.st.bitrate(2)
        );
        assert_ne!(app.session.st.bitrate(2), "—");
        app.action(ColorStrip);
        app.session.backdrop(Backdrop::Green);
        app.session.m.get(
            881,
            "background-color",
            pvplayer::mpv::sys::MPV_FORMAT_STRING,
        );
        let deadline = Instant::now();
        loop {
            if let Some(pvplayer::mpv::Event::Property { id: 881, value }) =
                app.session.m.next_event()
            {
                let color = value.string().unwrap();
                eprintln!("OPAQUE background={color}");
                assert!(matches!(color, "#000000" | "#FF000000"));
                break;
            }
            assert!(deadline.elapsed() < Duration::from_secs(1));
            std::thread::sleep(Duration::from_millis(2));
        }
        // Read both sides of the actual letterbox, including the VO background.
        let [_, _, left, top, ..] = app.session.st.osd;
        if let Some(surface) = app.v.matte {
            let area = app.v.viewport();
            let dc = GetDC(app.win);
            let c = Canvas::new(dc, (app.v.w, app.v.h), 1.);
            app.v.paint(&c, &app.session, &app.displays, &mut app.qc);
            let mut bytes = vec![0u8; (app.v.w * app.v.h * 4) as usize];
            assert!(c.read_bgra(&mut bytes));
            let (x, y) = area.mid();
            let points = if surface.0 > 4 {
                [(2, y), (area.2 - 3, y)]
            } else {
                assert!(surface.1 > (area.1 as f32 * app.v.scale) as i32 + 4);
                [(x, area.1 + 2), (x, area.1 + area.3 - 3)]
            };
            for (x, y) in points {
                let i = ((y * app.v.w + x) * 4) as usize;
                assert_eq!(&bytes[i..i + 3], &[0, 0, 0]);
            }
            ReleaseDC(app.win, dc);
        } else {
            assert!(left > 4 || top > 4);
            let presented = Instant::now();
            wait_for(&mut app, |_| {
                presented.elapsed() > Duration::from_millis(110)
            });
            app.session
                .m
                .command(882, &["screenshot-raw", "window", "rgba"]);
            let deadline = Instant::now();
            loop {
                if let Some(pvplayer::mpv::Event::CommandReply {
                    id: 882, result, ..
                }) = app.session.m.next_event()
                {
                    let out = inspect::Pixels::read(result).unwrap();
                    let margins = if left > 4 {
                        [out.at(2, out.h / 2), out.at(out.w - 3, out.h / 2)]
                    } else {
                        [out.at(out.w / 2, 2), out.at(out.w / 2, out.h - 3)]
                    };
                    eprintln!("OPAQUE margins={margins:?}");
                    for p in margins {
                        assert!(p[..3].iter().all(|v| *v <= 2));
                    }
                    break;
                }
                assert!(deadline.elapsed() < Duration::from_secs(2));
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        app.session.backdrop(Backdrop::Black);
        // Simulate a captured slider moving rapidly across the track. Only the last target matters.
        render(&mut app, "playing");
        let track = app.v.hits.iter().find(|e| e.1 == Seek).unwrap().0;
        let factor = app.v.scale;
        let point = |pct: i32| {
            let x = (track.0 + track.2 * pct / 100) as f32 * factor;
            let y = track.mid().1 as f32 * factor;
            (y.round() as isize) << 16 | x.round() as isize
        };
        app.event(WM_LBUTTONDOWN, 0, point(10));
        for pct in [25, 95, 18, 83, 7, 46, 35, 60] {
            app.event(WM_MOUSEMOVE, 1, point(pct));
            app.tick();
            std::thread::sleep(Duration::from_millis(18));
        }
        assert!(app.session.scrubbing);
        app.event(WM_LBUTTONUP, 0, point(60));
        eprintln!(
            "DRAG target={}s initial={}s pause={} settled={}",
            app.v.seek,
            app.session.st.pos,
            app.session.st.pause,
            app.session.settled()
        );
        assert!((app.v.seek - 1.8).abs() * app.session.st.fps < 0.6);
        wait_for(&mut app, |a| {
            !a.session.st.pause && a.session.st.pos > 1.76 && a.session.st.pos < 2.1
        });
        assert!(!app.session.scrubbing);
        app.action(Play);
        wait_for(&mut app, |a| a.session.st.pause);
        // A Shift drag remains precise if Shift is released just before mouse-up.
        app.event(WM_LBUTTONDOWN, 5, point(40));
        let from = app.v.seek;
        let start_x = app.v.mouse.0;
        app.event(WM_MOUSEMOVE, 5, point(40) + (factor * 4.).round() as isize);
        let fine = app.v.seek;
        assert!(
            ((fine - from) * app.session.st.fps - f64::from(app.v.mouse.0 - start_x)).abs() < 0.01
        );
        app.event(WM_LBUTTONUP, 0, point(40) + (factor * 4.).round() as isize);
        assert_eq!(app.v.seek, fine);
        wait_for(&mut app, |a| {
            a.session.settled()
                && a.session.st.pause
                && (a.session.st.time() - fine).abs() * a.session.st.fps < 0.45
        });
        for message in [WM_CANCELMODE, WM_CAPTURECHANGED] {
            app.event(WM_LBUTTONDOWN, 5, point(40));
            assert!(app.session.scrubbing);
            app.event(message, 0, 0);
            assert!(!app.session.scrubbing && app.v.drag == Blank && app.fine.is_none());
            assert_eq!(app.v.mouse, (-1, -1));
            if GetCapture() == app.win {
                ReleaseCapture();
            }
            wait_for(&mut app, |a| a.session.settled() && a.session.st.pause);
        }
        // Drive the real mouse path with both unacknowledged clicks and reversals.
        {
            use proptest::prelude::*;
            let cell = RefCell::new(&mut app);
            proptest::test_runner::TestRunner::new(
                ProptestConfig::with_cases(32).clone_with_source_file(file!()),
            )
            .run(&prop::collection::vec(4i32..95, 1..9), |path| {
                let mut a = cell.borrow_mut();
                a.event(WM_LBUTTONDOWN, 0, point(path[0]));
                for &pct in &path[1..] {
                    a.event(WM_MOUSEMOVE, 1, point(pct));
                }
                let target = a.v.seek;
                let expected = *path.last().unwrap() as f64 / 100. * a.session.st.dur;
                prop_assert!((target - expected).abs() * a.session.st.fps < 0.8);
                a.event(WM_LBUTTONUP, 0, point(*path.last().unwrap()));
                wait_for(&mut a, |a| {
                    a.session.settled()
                        && a.session.st.pause
                        && (a.session.st.time() - target).abs() * a.session.st.fps < 0.45
                });
                prop_assert!(!a.session.scrubbing && a.v.drag == Blank);
                Ok(())
            })
            .unwrap();
        }
        app.begin_address();
        for key in b"00000106" {
            app.key(*key as usize, false)
        }
        app.key(13, false);
        wait_for(&mut app, |a| {
            a.session.st.tc_label(a.session.st.time()) == "00:00:01:06"
        });
        assert!(app.session.st.pause);
        if studio::ffmpeg().is_some() {
            let original = app.prefs;
            let mut opt = original;
            for k in [
                prefs::audio_meter,
                prefs::waveform,
                prefs::scenes,
                prefs::proxy,
                prefs::storage,
            ] {
                opt[k] = 1;
            }
            let wave_height = app.v.viewport().3;
            opt[prefs::guides] = 3;
            app.apply_prefs(opt, false);
            wait_for(&mut app, |a| {
                a.session.use_proxy && !a.session.studio.busy()
            });
            assert_eq!(app.v.deck, 30);
            assert_eq!(app.v.viewport().3, wave_height);
            assert!(app.session.studio.peak_near(0.3).is_some());
            app.shortcut(51, false, false, false, true);
            assert_eq!(app.session.back, Backdrop::White);
            app.shortcut(49, false, false, false, true);
            assert_eq!(app.session.back, Backdrop::Tiles);
            assert!(app.displays.audio.open);
            render(&mut app, "waveform");
            let video_hwnd = app.video;
            let video_rect = || {
                let mut r = RECT::default();
                GetClientRect(video_hwnd, &mut r);
                (r.right, r.bottom)
            };
            let before = video_rect();
            app.key(120, false);
            wait_for(&mut app, |a| {
                a.session.scopes.revision > 0
                    && (a.session.scopes.native() || std::env::var_os("PV_REQUIRE_HDR").is_none())
            });
            assert_eq!(video_rect(), before);
            if std::env::var_os("MPLAYER_TEST_FRAMES").is_some() {
                skin::select(2);
                render(&mut app, "paired-tools");
                skin::select(opt[prefs::appearance]);
            }
            app.key(120, false);
            app.tick();
            assert_eq!(video_rect(), before);
            eprintln!("OWNED_TOOLS video {before:?} unchanged with meters+scopes and after close");
            app.session.begin_drag();
            app.v.drag = Seek;
            app.v.seek = 1.75;
            app.tick();
            let dc = GetDC(hwnd);
            let c = Canvas::new(dc, (720, 405), 1.);
            app.draw_plane(&c, R(0, 0, 720, 405));
            if let Some(out) = std::env::var_os("MPLAYER_TEST_FRAMES") {
                c.save_frame(PathBuf::from(out).join("proxy-720x405.bgr"));
            }
            ReleaseDC(hwnd, dc);
            app.session.finish_drag(Some(app.v.seek));
            app.v.drag = Blank;
            wait_for(&mut app, |a| {
                a.session.settled() && (a.session.st.time() - 1.75).abs() < 0.01
            });
            app.apply_prefs(original, false);
            app.session.seek(1.25);
            wait_for(&mut app, |a| {
                a.session.settled() && (a.session.st.time() - 1.25).abs() < 0.01
            });
            eprintln!("PROXY scrub landed on source 1.750");
        }
        // Render the thumbnail popover into a private bitmap without touching the desktop.
        let path = dir.join("h264-aac.mp4");
        let start = Instant::now();
        while !app.preview.precise() {
            app.preview.request(&path, 1.25, 3.);
            std::thread::sleep(Duration::from_millis(
                if std::env::var_os("PV_MOTION_BENCH").is_some() {
                    1
                } else {
                    10
                },
            ));
            assert!(start.elapsed().as_secs() < 4);
        }
        let dc = GetDC(hwnd);
        let canvas = Canvas::new(dc, (172, 128), 1.);
        app.draw_preview(&canvas);
        if let Some(out) = std::env::var_os("MPLAYER_TEST_FRAMES") {
            canvas.save_frame(PathBuf::from(out).join("thumbnail.bgr"))
        }
        drop(canvas);
        ReleaseDC(hwnd, dc);
        app.hide_preview();
        if std::env::var_os("MPLAYER_EXTRA").is_some() {
            check_rescan(&mut app);
            app.session.open(vec![dir.join("extra/prores422.mov")]);
            wait_for(&mut app, |a| {
                a.session.ready
                    && a.session
                        .st
                        .timeline()
                        .is_some_and(|tc| tc.sourced && tc.drop_frame())
            });
            app.action(Play);
            wait_for(&mut app, |a| a.session.st.pause);
            app.begin_address();
            for digit in b"01000110" {
                app.key(*digit as usize, false)
            }
            app.key(13, false);
            wait_for(&mut app, |a| {
                a.session.st.tc_label(a.session.st.time()) == "01:00:01;10"
            });
            assert!(app.session.st.pause);
        }
        if std::env::var_os("MPLAYER_BENCH").is_some() {
            let path = dir.join("stress/8k24.mp4");
            app.session.open(vec![path.clone()]);
            wait_for(&mut app, |a| {
                a.session.ready && a.session.st.w == 7680 && a.session.st.pos > 0.12
            });
            app.action(Play);
            wait_for(&mut app, |a| a.session.st.pause);
            render(&mut app, "stress");
            let mut probe = preview::Preview::default();
            let mut moves = Vec::new();
            let mut release = Vec::new();
            let mut seen = false;
            for end in [28, 53, 76, 37, 14] {
                app.event(WM_LBUTTONDOWN, 0, point(10));
                for i in 0..48 {
                    let start = Instant::now();
                    app.event(WM_MOUSEMOVE, 1, point(5 + (i * 4) % 90));
                    app.tick();
                    probe.request(&path, app.v.seek, app.session.st.dur);
                    seen |= probe.image().is_some();
                    moves.push(start.elapsed().as_micros());
                    let mut msg = MSG::default();
                    while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    std::thread::sleep(Duration::from_millis(16));
                }
                let target = app.session.st.dur * ((track.2 * end / 100) as f64 / track.2 as f64);

                let begin = Instant::now();
                app.event(WM_LBUTTONUP, 0, point(end));
                wait_for(&mut app, |a| {
                    a.session.settled()
                        && a.session.st.pause
                        && (a.session.st.time() - target).abs() < 0.045
                });
                release.push(begin.elapsed().as_millis());
            }
            assert!(seen);
            moves.sort();
            release.sort();
            eprintln!(
                "8K drag handlers (us) p50={} p95={} release (ms) {release:?}",
                moves[moves.len() / 2],
                moves[moves.len() * 95 / 100]
            );
        }
        let mut cfg = app.prefs;
        cfg[prefs::pause] = 1;
        cfg[prefs::speed] = 5;
        cfg[prefs::volume] = 0;
        cfg[prefs::rotate] = 1;
        cfg[prefs::ratio] = 1;
        cfg[prefs::sub_size] = 2;
        cfg[prefs::brightness] = 3;
        cfg[prefs::sharp] = 1;
        cfg[prefs::deband] = 1;
        cfg[prefs::delay] = 3;
        cfg[prefs::pitch] = 0;
        cfg[prefs::hw] = 1;
        app.apply_prefs(cfg, false);
        wait_for(&mut app, |a| {
            (a.session.st.vol - 25.).abs() < 0.001 && (a.session.st.rate - 1.5).abs() < 0.01
        });
        app.key(115, false);
        assert!(!app.session.ready);
        app.session.open(vec![dir.join("h264-aac.mp4")]);
        wait_for(&mut app, |a| {
            a.session.ready
                && a.session.settled()
                && a.session.st.pause
                && !a.session.st.pix.is_empty()
                && a.session.st.hw == "no"
        });
        app.apply_prefs(prefs::Prefs::default(), false);
        wait_for(&mut app, |a| {
            (a.session.st.vol - 75.).abs() < 0.001 && (a.session.st.rate - 1.).abs() < 0.01
        });
        app.key(70, false);
        wait_for(&mut app, |a| a.session.st.pos > 0.01 && a.session.st.pause);
        app.key(68, false);
        wait_for(&mut app, |a| a.session.st.pos < 0.01 && a.session.st.pause);
        app.action(Reload);
        wait_for(&mut app, |a| {
            a.session.ready && !a.session.st.pause && a.session.st.pos > 0.1
        });
        assert_eq!(app.session.st.hw, original_hw);
        review_tools(&mut app, &dir);
        app.apply_prefs(prefs::Prefs::default(), false);
        check_sequences(&mut app);
        if std::env::var_os("PV_SOAK").is_some() {
            soak(&mut app, &dir);
        }
        drop(app);
        DestroyWindow(hwnd);
        GdiplusShutdown(token);
    }
}

// Optional digital chart, generated by scripts/qc-fixtures.ps1. Colorimeter
// measurements after the swapchain cannot be inferred from these bytes.
#[test]
#[ignore = "requires GPU and scripts/qc-fixtures.ps1"]
fn qc_patches_and_edges() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("samples/qc");
    if !root.exists() {
        eprintln!("No digital QC fixtures. Run scripts/qc-fixtures.ps1");
        return;
    }
    for codec in ["prores_ks", "qtrle", "png"] {
        let file = root.join(format!("edge-{codec}.mov"));
        for (at, expected) in [(0.25, 96), (0.75, 159)] {
            let p = inspect::source(&file, at).unwrap();
            let alpha = |x| p.at(x, 90)[3];
            eprintln!("QC edge {codec} t={at} mid={} ", alpha(160));
            for i in 34..95 {
                assert!(alpha(i).abs_diff((i % 2 * 255) as u8) <= 3);
            }
            assert!(alpha(160).abs_diff(expected) < 5);
            assert!(alpha(96) < 3 && alpha(207) > 252);
            assert!((96..206).all(|x| alpha(x) <= alpha(x + 1).saturating_add(1)));
        }
    }
    unsafe {
        let win = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null(),
            WS_POPUP | WS_CLIPCHILDREN,
            0,
            0,
            640,
            360,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        assert!(!win.is_null());
        for range in ["tv", "pc"] {
            let mut m = engine::player(win as isize, true).unwrap();
            Profile::Studio.apply(&m);
            let file = root.join(format!("chart-709-{range}.mkv"));
            engine::load(&m, &file, 52);
            preview::wait(&mut m, false).expect("chart frame");
            std::thread::sleep(Duration::from_millis(150));
            m.command(91, &["screenshot-raw", "window", "rgba"]);
            let output =
                inspect::Pixels::read(preview::wait(&mut m, true).expect("chart pixels")).unwrap();
            let mut error = 0;
            for (i, patch) in [
                [0, 0, 0],
                [16; 3],
                [64; 3],
                [128; 3],
                [192; 3],
                [255; 3],
                [198, 134, 100],
                [119, 73, 52],
            ]
            .iter()
            .enumerate()
            {
                let got = output.at((2 * i + 1) * output.w / 16, output.h / 2);
                for k in 0..3 {
                    error = error.max(got[k].abs_diff(patch[k]));
                }
                eprintln!("QC {range} {patch:?} -> {got:?}");
            }
            assert!(error <= 4, "BT.709 {range} max error {error}");
        }
        DestroyWindow(win);
    }
}
proptest::proptest! {
    #[test]
    fn open_and_hide_are_reversible_in_both_chromeless_modes(w in 640i32..3841,h in 408i32..2161,fullscreen in proptest::bool::ANY,epoch in 1u64..u64::MAX){
        let mut v=View{w,h,full:fullscreen,frameless:!fullscreen,motion:false,..Default::default()};
        let area=v.viewport();
        v.opening(epoch,true,false);
        v.opening(epoch,false,true);
        proptest::prop_assert!(v.entered.is_none()&&v.loading_since.is_none());
        v.controls(true);
        proptest::prop_assert!(v.hidden);
        proptest::prop_assert_eq!(v.viewport(),R(0,0,w,h));
        v.controls(false);
        proptest::prop_assert_eq!(v.viewport(),area);
    }
    #[test]
    fn stationary_pointer_cannot_rearm_fullscreen_idle(x in -32000i32..32000,y in -32000i32..32000, repeats in 1usize..100) {
        let mut pointer=None;
        proptest::prop_assert!(!stationary(&mut pointer,(x,y),Blank));
        for _ in 0..repeats {proptest::prop_assert!(stationary(&mut pointer,(x,y),Blank));}
        proptest::prop_assert!(!stationary(&mut pointer,(x,y),Seek));
        proptest::prop_assert!(!stationary(&mut pointer,(x+1,y),Blank));
    }

    #[test]
    fn opening_effects_fire_only_on_first_ready(epoch in 1u64..u64::MAX, motion in proptest::bool::ANY, polls in 1usize..48) {
        let mut v=View{motion,..Default::default()};
        v.launch();
        proptest::prop_assert_eq!(v.launch_at.is_some(),motion);
        v.opening(epoch,true,false);
        proptest::prop_assert_eq!(v.loading_since.is_some(),motion);
        v.opening(epoch,false,true);
        let at=v.entered;
        proptest::prop_assert_eq!(at.is_some(),motion);
        for _ in 0..polls {v.opening(epoch,false,true);proptest::prop_assert_eq!(v.entered,at);}
        v.opening(epoch+1,true,false);
        proptest::prop_assert!(v.entered.is_none());
    }

    #[test]
    fn adjacent_pointer_positions_change_seek_fraction(width in 640i32..8000,x in 1i32..500) {
        let mut v=View::default();
        v.hits.push((R(16,10,width,22),Seek));
        v.mouse=(16+x,20);
        let a=v.fraction(Seek);
        v.mouse.0+=1;
        proptest::prop_assert!((v.fraction(Seek)-a-1./width as f64).abs()<1e-12);
    }
}

// Dev-only native layout switch. No fixtures or branches in normal playback.
fn stress_layout(app: &mut App, folder: PathBuf) {
    use pvplayer::app::play_queue::PlayQueue;
    let dc = unsafe { GetDC(app.win) };
    std::fs::create_dir_all(&folder).unwrap();
    for (id, n, lang, font, width, scale) in [
        ("empty", 0usize, 0, 0, 640, 1),
        ("one", 1, 0, 0, 1100, 1),
        ("worst", 1284, 1, 2, 640, 1),
        ("large", 1284, 2, 2, 780, 2),
        ("ko", 1284, 3, 1, 1020, 1),
        ("wide", 1284, 0, 2, 2560, 1),
    ] {
        let height = if width < 800 { 408 } else { 640 };
        let dims = (width * scale, height * scale);
        app.v.w = width;
        app.v.h = height;
        app.v.scale = scale as f32;
        app.v.panel = Panel::Queue;
        app.v.tc_mode = 2;
        app.v.motion = false;
        app.v.mouse = (-1, -1);
        app.v.query.clear();
        locale::select(lang);
        draw::set_font(font);
        skin::select(if id == "ko" { 1 } else { 2 });
        app.session.queue = PlayQueue::from_paths((0..n).map(|i| {
            PathBuf::from(match i {
                0 if n == 1 => "review.mov".into(),
                0 | 1 => format!(
                    "2026年冬季发布_宣传动画_第七章_合成与色彩_短片_演员访谈_交付版_{i:04}_v012.mov"
                ),
                2 => "J.mp4".into(),
                3 => "🌙 Đặng Thị Ngọc Hân & نور الهدى.mov".into(),
                _ => format!("SH_{i:05}_lighting_final_v07.mov"),
            })
        }));
        assert_eq!(app.session.queue.len(), n);
        app.session.title = app
            .session
            .queue
            .current()
            .map_or_else(String::new, |p| p.to_string_lossy().into());
        app.session.ready = n > 0;
        let st = &mut app.session.st;
        st.w = 1920;
        st.h = 1080;
        st.pause = true;
        st.fps = if n > 1 { 120. } else { 24. };
        st.dur = if n > 1 { 86_400. } else { 90. };
        st.pos = if n > 1 { 86_399.99 } else { 0. };
        let c = Canvas::new(dc, dims, scale as f32);
        for state in ["normal", "filtered", "end"] {
            if state == "filtered" {
                app.v.query = "lighting_final_unreleased_v002_final_deadline".into();
                app.v.matches.clear();
            } else {
                app.v.query.clear();
                app.v.offset = if state == "end" {
                    n.saturating_sub(4)
                } else {
                    0
                };
            }
            app.v.paint(&c, &app.session, &app.displays, &mut app.qc);
            let rows = app
                .v
                .hits
                .iter()
                .filter(|(_, a)| matches!(a, Pick(_)))
                .count();
            assert!(rows < 40);
            if state == "filtered" || n == 0 {
                assert_eq!(rows, 0);
            }
            let out = folder.join(format!("{id}-{state}-{}x{}.bgr", dims.0, dims.1));
            c.save_frame(out);
        }
    }
    app.v.panel = Panel::None;
    app.v.tc_mode = 0;
    app.v.h = 408;
    app.v.scale = 1.;
    draw::set_font(0);
    let rect = |v: &View, a| v.hits.iter().find(|(_, hit)| *hit == a).map(|r| r.0);
    for width in [640, 1100, 1440] {
        app.v.w = width;
        let canvas = Canvas::new(dc, (width, 408), 1.);
        let mut previous = None;
        for (index, secs) in [3599., 3600.].into_iter().enumerate() {
            app.session.st.dur = 7321.;
            app.session.st.pos = secs;
            app.session.title = if index == 0 {
                "v02.mov".into()
            } else {
                "冬季预告片_第一序列_第3章_人物合成与特效_海外版_审片_版本031_加长重新剪辑_低码率代理.mov".into()
            };
            app.v
                .paint(&canvas, &app.session, &app.displays, &mut app.qc);
            for action in [Seek, Volume, Review, Scopes, AudioDock, Pin] {
                if let Some(r) = rect(&app.v, action) {
                    assert!(r.3 >= 32);
                    app.v.mouse = (r.mid().0, r.1 + 1);
                    assert_eq!(app.v.hit(), action);
                    app.v.mouse = (-1, -1);
                }
            }
            let fixed = (rect(&app.v, Time), rect(&app.v, Review));
            eprintln!("STABLE {width} {index} {fixed:?}");
            if let Some(before) = previous {
                assert_eq!(fixed, before);
            }
            previous = Some(fixed);
            canvas.save_frame(folder.join(format!("shift{width}-{index}-{width}x408.bgr")));
        }
    }
    app.v.w = 1200;
    app.v.motion = true;
    app.session.ready = false;
    app.session.st.w = 0;
    app.session.title.clear();
    draw::set_font(2);
    let c = Canvas::new(dc, (1200, 408), 1.);
    for lang in 0..4 {
        locale::select(lang);
        let mut previous = None;
        for ms in [0, 100, 280] {
            app.v.launch_at = Some(Instant::now() - Duration::from_millis(ms));
            app.v.paint(&c, &app.session, &app.displays, &mut app.qc);
            let open = rect(&app.v, Open).unwrap();
            let dir = rect(&app.v, Folder).unwrap();
            if let Some(last) = previous {
                assert_eq!((open, dir), last);
            }
            previous = Some((open, dir));
            assert!(open.2 - 92 >= c.text_width(&locale::tr("打开文件"), -15, false));
            assert_eq!(dir.0 - (open.0 + open.2), 10);
            for (a, label) in [
                (Review, "审片"),
                (StudioToggle(prefs::waveform), "波形"),
                (AudioDock, "响度"),
                (Scopes, "监看"),
            ] {
                assert!(
                    rect(&app.v, a).unwrap().2 - view::kit::XL
                        >= c.text_width(&locale::tr(label), view::kit::CAPTION, false)
                );
            }
        }
        c.save_frame(folder.join(format!("launch{lang}-1200x408.bgr")));
    }
    unsafe {
        ReleaseDC(app.win, dc);
    }
}

fn resident_cycles(a: &mut App) {
    use windows_sys::Win32::System::{ProcessStatus::*, Threading::*};
    let measure = || unsafe {
        let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let proc = GetCurrentProcess();
        assert_ne!(
            GetProcessMemoryInfo(
                proc,
                (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                size
            ),
            0
        );
        let mut handles = 0;
        assert_ne!(GetProcessHandleCount(proc, &mut handles), 0);
        (
            m.PrivateUsage / 1048576,
            m.WorkingSetSize / 1048576,
            GetGuiResources(proc, GR_GDIOBJECTS),
            handles,
        )
    };
    let mut cfg = a.prefs;
    cfg[prefs::pause] = 1;
    cfg[prefs::strip] = 0;
    cfg[prefs::remember] = 0;
    a.apply_prefs(cfg, false);
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples");
    let mut base = (0, 0, 0, 0);
    for i in 0..16 {
        let start = Instant::now();
        a.wake_window();
        a.session
            .open(vec![dir.join(["alpha-4444.mov", "h264-aac.mp4"][i % 2])]);
        wait_for(a, |p| {
            p.session.ready && p.session.settled() && p.session.st.w > 0 && p.session.st.pause
        });
        let ms = start.elapsed().as_millis();
        let playing = measure();
        a.sleep_window();
        assert!(a.life.idle.is_some());
        assert!(!a.yield_cold_window());
        if std::env::var_os("PV_IDLE_COLD").is_some() || i == 15 {
            a.life.idle = Some(Instant::now() - Duration::from_secs(16));
        }
        let wait = Instant::now();
        wait_for(a, |_| wait.elapsed().as_millis() >= 450);
        let idle = measure();
        eprintln!("IDLE {} wake_ms={ms} open={playing:?} idle={idle:?}", i + 1);
        if i == 5 {
            base = idle;
        }
        if i == 15 {
            assert!(idle.0 <= base.0 + 48 && idle.2 <= base.2 + 8 && idle.3 <= base.3 + 12);
            let job = a.jobs.0.clone();
            assert!(!a.yield_cold_window());
            drop(job);
            assert!(a.yield_cold_window());
        }
    }
}
fn soak(a: &mut App, dir: &std::path::Path) {
    use windows_sys::Win32::System::{ProcessStatus::*, Threading::*};
    let measure = || unsafe {
        let mut m = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        assert_ne!(
            GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&mut m as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                size
            ),
            0
        );
        (
            m.PrivateUsage / 1048576,
            GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS),
        )
    };
    let mut base = (0, 0);
    let mut peak = (0, 0);
    let mut cfg = a.prefs;
    cfg[prefs::pause] = 1;
    cfg[prefs::remember] = 0;
    cfg[prefs::strip] = 0;
    a.apply_prefs(cfg, false);
    for i in 0..24 {
        let path = dir.join(["alpha-4444.mov", "h264-aac.mp4"][i % 2]);
        a.session.open(vec![path]);
        wait_for(a, |p| {
            p.session.ready && p.session.settled() && p.session.st.w > 0 && p.session.st.pause
        });
        a.action(Full);
        a.key(27, false);
        assert!(!a.v.full);
        if a.v.panel != Panel::Notes {
            a.action(NotesPanel);
        }
        a.session
            .notes
            .mark(0, notes::Region([2500, 2500, 6000, 7500]), "")
            .unwrap();
        a.display_tick(true, false);
        a.action(Hide);
        a.action(Scopes);
        wait_for(a, |p| p.session.scopes.layout_for_test() > 0);
        a.action(Scopes);
        a.tick();
        let sample = measure();
        if i == 5 {
            base = sample;
        }
        if i >= 5 {
            peak = (peak.0.max(sample.0), peak.1.max(sample.1));
        }
        eprintln!("SOAK {} private_mib={} gdi={}", i + 1, sample.0, sample.1);
    }
    assert!(
        peak.1 <= base.1 + 64 && peak.0 <= base.0 + 256,
        "base={base:?} peak={peak:?}"
    );
}

// Optional foreground measurement. No global hooks or injected desktop input.
// Count distinct transport positions after WM_PAINT on this test window.
fn measure_edge(mut app: App) {
    let win = app.win;
    app.session.pause_on_start = true;
    app.session.open(vec![
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples/h264-aac.mp4"),
    ]);
    wait_for(&mut app, |a| {
        a.session.ready && a.session.st.w > 0 && a.session.settled()
    });
    app.v.motion = true;
    app.v.panel = Panel::None;
    app.v.deck = 0;
    unsafe {
        ShowWindow(win, SW_SHOWNOACTIVATE);
    }
    app.fullscreen();
    app.layout();
    let host = app.host;
    let rect = monitor(win).rcMonitor;
    let height = rect.bottom - rect.top;
    let width = rect.right - rect.left;
    eprintln!("CHROME {}x{} dpi_scale={}", width, height, app.v.scale);
    APP.with(|c| c.replace(Some(app)));
    let result = std::panic::catch_unwind(|| unsafe {
        for trial in 0..=8 {
            let open = trial % 2 == 1;
            if trial == 5 {
                APP.with(|cell| cell.borrow_mut().as_mut().unwrap().action(Play));
            }
            let t = Instant::now();
            let y = if open { height - 2 } else { height / 2 };
            let point = ((y as isize) << 16) | ((width / 2) as isize);
            APP.with(|cell| cell.borrow_mut().as_mut().unwrap().mouse(point, 0, false));
            let mut positions = Vec::new();
            let mut msg = MSG::default();
            while t.elapsed() < Duration::from_millis(340) {
                if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                    MsgWaitForMultipleObjects(0, null(), 0, 10, QS_ALLINPUT);
                    continue;
                }
                if msg.message == WM_QUIT
                    || msg.message == WM_CLOSE
                    || (msg.message == WM_KEYDOWN && msg.wParam == 27)
                {
                    return;
                }
                if msg.hwnd == win && (msg.message == WM_MOUSEMOVE || msg.message == MOUSE_LEAVE) {
                    continue;
                }
                DispatchMessageW(&msg);
                if msg.hwnd == win && msg.message == WM_PAINT {
                    APP.with(|cell| {
                        let borrow = cell.borrow();
                        let a = borrow.as_ref().unwrap();
                        assert!(a.host == host);
                        let exposed = a.v.h - a.v.viewport().3;
                        if positions.last().is_none_or(|&(_, prev)| prev != exposed) {
                            positions.push((t.elapsed().as_millis(), exposed));
                        }
                    });
                }
            }
            if trial > 0 {
                let max = positions
                    .windows(2)
                    .map(|win| win[1].0 - win[0].0)
                    .max()
                    .unwrap_or_default();
                eprintln!(
                    "CHROME trial={trial} open={open} positions={} max_ms={max} {positions:?}",
                    positions.len()
                );
                assert!(positions.len() >= 3);
                assert!(positions.windows(2).all(|w| if open {
                    w[1].1 > w[0].1
                } else {
                    w[1].1 < w[0].1
                }));
                assert_eq!(positions.last().unwrap().1, if open { 84 } else { 0 });
            }
        }
    });
    let mut app = APP.with(|c| c.take()).unwrap();
    unsafe {
        ShowWindow(win, SW_HIDE);
    }
    app.shutdown();
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

fn hidden_control_probe<T>(probe: impl FnOnce(&mut App) -> T) -> T {
    unsafe {
        let mut token = 0;
        GdiplusStartup(
            &mut token,
            &GdiplusStartupInput {
                GdiplusVersion: 1,
                ..Default::default()
            },
            null_mut(),
        );
        let hwnd = CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            null(),
            STYLE,
            0,
            0,
            1100,
            710,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        );
        assert!(!hwnd.is_null());
        let mut app = App::create(hwnd, false).unwrap();
        let result = probe(&mut app);
        assert_eq!(IsWindowVisible(hwnd), 0);
        drop(app);
        DestroyWindow(hwnd);
        GdiplusShutdown(token);
        result
    }
}

#[test]
#[ignore = "requires Win32, libmpv and the PNG/EXR fixtures"]
fn resident_releases_sequence_directory() {
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;
    // Use a separate process so changing the working directory cannot race
    // other tests. Only move disposable copies in our own temporary folder.
    if let Some(root) = std::env::var_os("PV_TRAY_SEQUENCE_TEST") {
        let root = PathBuf::from(root);
        let dir = root.join("序列素材");
        assert_eq!(std::env::current_dir().unwrap(), dir);
        let frame = "shot.1001.png";
        let startup = launch_files(std::iter::once(frame.into()));
        assert_eq!(startup, [dir.join(frame)]);
        hidden_control_probe(|app| {
            let mut cfg = prefs::Prefs::default();
            cfg[prefs::warm] = 2;
            cfg[prefs::pause] = 1;
            cfg[prefs::strip] = 0;
            cfg[prefs::img_detect] = 1;
            app.apply_prefs(cfg, false);
            let moved = root.join("已移动");
            for (n, ext) in ["png", "exr", "png"].into_iter().enumerate() {
                if n == 0 {
                    app.session.open(startup.clone());
                } else {
                    app.wake_window();
                    app.session.open(vec![dir.join(format!("shot.1001.{ext}"))]);
                }
                if n == 2 {
                    assert!(app.session.scan.is_some());
                } else {
                    wait_for(app, |a| {
                        a.session.ready && a.session.settled() && a.session.st.w > 0
                    });
                    assert_eq!(app.session.seq.as_ref().unwrap().files.len(), 12);
                    app.session.toggle();
                    wait_for(app, |a| a.session.st.pos > 0.);
                }
                app.close_window();
                assert!(app.life.idle.is_some());
                assert!(!app.session.ready && app.session.seq.is_none());
                assert!(app.session.scan.is_none() && app.creator.scan.is_none());
                let start = Instant::now();
                loop {
                    let result = (1001..=1012)
                        .try_for_each(|i| {
                            fs::File::options()
                                .read(true)
                                .share_mode(0)
                                .open(dir.join(format!("shot.{i}.{ext}")))
                                .map(drop)
                        })
                        .map_err(|e| format!("exclusive frame open: {e}"))
                        .and_then(|_| {
                            fs::rename(&dir, &moved).map_err(|e| format!("folder move: {e}"))
                        });
                    match result {
                        Ok(()) => break,
                        Err(e) if start.elapsed() >= Duration::from_secs(1) => {
                            panic!("tray still locks {ext} after {:?}: {e}", start.elapsed());
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(10)),
                    }
                }
                eprintln!("{ext} movable after {:?} in tray", start.elapsed());
                fs::rename(&moved, &dir).unwrap();
            }
        });
        return;
    }
    let root = std::env::temp_dir().join(format!("pv-tray-test-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let dir = root.join("序列素材");
    fs::create_dir(&dir).unwrap();
    for (kind, ext) in [("png16", "png"), ("half", "exr")] {
        for i in 1001..=1012 {
            fs::copy(
                format!("samples/sequence/渲染, shot.{kind}.{i}.{ext}"),
                dir.join(format!("shot.{i}.{ext}")),
            )
            .unwrap();
        }
    }
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "ui_test::resident_releases_sequence_directory",
            "--ignored",
            "--nocapture",
        ])
        .current_dir(&dir)
        .env("PV_TRAY_SEQUENCE_TEST", &root)
        .status()
        .unwrap();
    fs::remove_dir_all(root).unwrap();
    assert!(status.success());
}

#[test]
#[ignore = "requires Win32, libmpv and MP4/MOV fixtures"]
fn resident_releases_video_files() {
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;
    let root = std::env::temp_dir().join(format!("pv-video-move-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let source = root.join("视频素材");
    fs::create_dir(&source).unwrap();
    let moved = root.join("移走");
    let mut clips = vec!["h264-aac.mp4", "alpha-4444.mov", "h264.mov"];
    if std::env::var_os("PV_MOVE_4K").is_some() {
        clips.extend(["scrub60.mp4", "4k-base.mov", "4k-alpha-base.mov"]);
    }
    for (i, clip) in clips.iter().enumerate() {
        let samples = if i < 3 { "samples" } else { "samples/stress" };
        fs::copy(PathBuf::from(samples).join(clip), source.join(clip)).unwrap();
    }
    let release = |clip: &str, action: &str| {
        let start = Instant::now();
        let file = source.join(clip);
        let dest = root.join(clip);
        loop {
            let result = fs::File::options()
                .read(true)
                .share_mode(0)
                .open(&file)
                .map(drop)
                .and_then(|_| fs::rename(&file, &dest));
            match result {
                Ok(()) => break,
                Err(e) if start.elapsed() >= Duration::from_secs(1) => {
                    panic!("{clip} still locked after {action}: {e}");
                }
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        eprintln!("{clip} {action}: moved after {:?}", start.elapsed());
        fs::rename(&dest, file).unwrap();
    };
    hidden_control_probe(|app| {
        let mut cfg = prefs::Prefs::default();
        cfg[prefs::warm] = 2;
        cfg[prefs::pause] = 1;
        cfg[prefs::strip] = 1;
        app.apply_prefs(cfg, false);
        app.session.volume(0.);
        let play = |app: &mut App, clip: &str| {
            app.session.open(vec![source.join(clip)]);
            wait_for(app, |a| {
                a.session.ready && a.session.settled() && a.session.st.pause && a.session.st.w > 0
            });
            app.session.toggle();
            wait_for(app, |a| !a.session.st.pause && a.session.st.pos >= 0.15);
        };
        for &clip in &clips {
            for pause in [false, true] {
                app.wake_window();
                play(app, clip);
                if pause {
                    app.session.toggle();
                    wait_for(app, |a| a.session.st.pause);
                }
                app.close_window();
                assert!(app.life.idle.is_some());
                release(
                    clip,
                    if pause {
                        "paused close"
                    } else {
                        "playing close"
                    },
                );
                fs::rename(&source, &moved).unwrap();
                fs::rename(&moved, &source).unwrap();
            }
        }
        app.wake_window();
        play(app, clips[0]);
        for i in 0..clips.len() {
            play(app, clips[(i + 1) % clips.len()]);
            release(clips[i], "switch");
        }
        app.close_window();
        release(clips[0], "final close");
    });
    fs::remove_dir_all(root).unwrap();
}

#[test]
#[ignore = "requires hidden Win32, bundled libmpv and the 60 fps MP4 fixture"]
fn live_video_rate_follows_play_and_seek() {
    hidden_control_probe(|app| {
        let mut cfg = prefs::Prefs::default();
        cfg[prefs::pause] = 1;
        cfg[prefs::strip] = 0;
        app.apply_prefs(cfg, false);
        app.session.volume(0.);
        app.session.open(vec![
            std::env::current_dir()
                .unwrap()
                .join("samples/stress/scrub60.mp4"),
        ]);
        wait_for(app, |a| {
            a.session.ready && a.session.st.pause && a.session.st.dur > 0.
        });
        assert!(!app.session.video_rate.indexed());
        app.v.panel = Panel::Media;
        wait_for(app, |a| a.session.video_rate.indexed());
        let rate = |s: &Session| s.video_rate.label(&s.st);
        let first = rate(&app.session);
        app.session.toggle();
        let changes = std::cell::RefCell::new(vec![first.clone()]);
        wait_for(app, |a| {
            let mut list = changes.borrow_mut();
            let next = rate(&a.session);
            if list.last() != Some(&next) {
                list.push(next);
            }
            a.session.st.pos >= 2.
        });
        eprintln!("2s MP4 playback: {} changes", changes.borrow().len() - 1);
        assert!(changes.borrow().len() >= 15);
        app.session.toggle();
        wait_for(app, |a| a.session.st.pause);
        app.session.seek(0.);
        wait_for(app, |a| a.session.settled() && a.session.st.pos < 0.1);
        assert_eq!(rate(&app.session), first);
        app.v.panel = Panel::Queue;
        app.tick();
        assert!(!app.session.video_rate.indexed());
    });
}

#[test]
#[ignore = "requires hidden Win32 window and the pinned libmpv DLL"]
fn grouped_info_scroll_and_scale() {
    hidden_control_probe(|app| unsafe {
        let dc = GetDC(app.win);
        let s = &mut app.session;
        s.ready = true;
        s.queue = pvplayer::app::play_queue::PlayQueue::single("fixture.mp4".into());
        s.layout = "stereo".into();
        s.st = session::Status {
            w: 1920,
            h: 1080,
            fps: 60.,
            dur: 151.3,
            pos: 68.4,
            rate: 0.5,
            bytes: 112500000,
            codec: "h264".into(),
            hw: "d3d11va".into(),
            surface: "nv12".into(),
            audio: "aac".into(),
            hz: 48000,
            rates: [8119000., 203000.],
            prim: "bt.709".into(),
            gamma: "bt.1886".into(),
            matrix: "bt.709".into(),
            range: "limited".into(),
            out_prim: "bt.709".into(),
            out_gamma: "bt.1886".into(),
            ..Default::default()
        };
        for (width, height, dpi) in [(1100, 710, 1.), (1100, 710, 1.5), (700, 400, 2.)] {
            let size = ((width as f32 * dpi) as i32, (height as f32 * dpi) as i32);
            let mut c = Canvas::new(dc, size, dpi);
            c.p = if dpi == 1. { skin::LIGHT } else { skin::DARK };
            let v = &mut app.v;
            v.w = width;
            v.h = height;
            v.scale = dpi;
            v.panel = Panel::Media;
            v.motion = false;
            for scroll in [0, usize::MAX] {
                v.info_scroll = scroll;
                v.paint(&c, s, &app.displays, &mut app.qc);
                assert!(v.info_scroll < 32);
                if scroll == 0 {
                    assert_eq!(v.info_scroll, 0);
                }
                if scroll > 0 && height == 400 {
                    assert!(v.info_scroll > 0);
                }
                let color: Vec<_> = v.hits.iter().filter(|(_, a)| *a == Color).collect();
                assert_eq!(
                    color.len(),
                    1,
                    "only the information panel has a color button"
                );
                assert!(color[0].0.1 >= 46 && color[0].0.1 + color[0].0.3 <= height);
                assert!(v.hits.iter().any(|(r, a)| *a == Scopes && r.1 < 46));
                if let Some(out) = std::env::var_os("MPLAYER_TEST_FRAMES") {
                    c.save_frame(PathBuf::from(out).join(format!(
                        "info-{}-{}x{}.bgr",
                        usize::from(scroll > 0),
                        size.0,
                        size.1
                    )));
                }
            }
            s.generation += 1;
            v.paint(&c, s, &app.displays, &mut app.qc);
            assert_eq!(v.info_scroll, 0);
        }
        ReleaseDC(app.win, dc);
    });
}

fn click_audio_close(app: &mut App) {
    let hwnd = app.displays.audio.hwnd;
    let scale = 1.5;
    let size = (588, 840);
    unsafe {
        let dc = GetDC(hwnd);
        let canvas = Canvas::new(dc, size, scale);
        app.paint_tool(Tool::Audio, &canvas, size, scale);
        drop(canvas);
        ReleaseDC(hwnd, dc);
    }
    let (x, y) = app
        .displays
        .audio
        .view
        .hits
        .iter()
        .find(|(_, a)| *a == Close)
        .unwrap()
        .0
        .mid();
    let pt = (x as f32 * scale) as isize | (((y as f32 * scale) as isize) << 16);
    for msg in [WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP] {
        assert!(app.tool_event(Tool::Audio, msg, 0, pt));
    }
}

#[test]
#[ignore = "requires Win32, libmpv, FFmpeg and the 440 Hz AAC fixture"]
fn restored_audio_dock_works_without_waveform() {
    hidden_control_probe(|app| {
        let mut cfg = prefs::Prefs::default();
        cfg[prefs::pause] = 1;
        app.apply_prefs(cfg, false);
        assert!(!app.prefs.flag(prefs::waveform) && !app.prefs.flag(prefs::audio_meter));
        app.apply_saved_layout("1 0 0 0 0\n0 0 0 0 0\n1 0 0 0 0\n");
        assert!(app.displays.audio.open);
        app.session.open(vec![
            std::env::current_dir()
                .unwrap()
                .join("samples/h264-aac.mp4"),
        ]);
        wait_for(app, |a| {
            a.session.ready
                && a.session.st.pause
                && a.session.st.audio == "aac"
                && a.session.st.dur > 0.
        });
        wait_for(app, |a| !a.session.studio.busy());
        let samples = app.session.studio.meter_samples();
        eprintln!(
            "AUDIO restored open={} enabled={} waveform={} levels/spectra={samples:?}",
            app.displays.audio.open,
            app.prefs.flag(prefs::audio_meter),
            app.prefs.flag(prefs::waveform)
        );
        assert!(samples.0 > 0 && samples.1 > 0);
        assert!(app.prefs.flag(prefs::audio_meter));
        assert!(app.session.audio_cfg.flag(prefs::audio_meter));
        assert!(!app.prefs.flag(prefs::waveform));
        assert_eq!(app.v.deck, 0);
        let viewport = app.v.viewport();
        click_audio_close(app);
        app.tick();
        assert!(!app.displays.audio.open);
        assert!(!app.prefs.flag(prefs::audio_meter));
        assert_eq!(app.session.studio.meter_samples(), (0, 0));
        assert_eq!(app.v.viewport(), viewport);

        app.shortcut(77, false, false, true, false);
        wait_for(app, |a| !a.session.studio.busy());
        assert_eq!(app.session.studio.meter_samples(), samples);
        app.action(StudioToggle(prefs::waveform));
        app.tick();
        assert_eq!(app.session.studio.meter_samples(), samples);
        click_audio_close(app);
        app.tick();
        assert!(!app.displays.audio.open);
        assert!(app.prefs.flag(prefs::waveform));
        assert_eq!(app.session.studio.meter_samples(), samples);
        app.action(AudioDock);
        app.action(StudioToggle(prefs::waveform));
        app.tick();
        assert!(app.displays.audio.open && !app.prefs.flag(prefs::waveform));
        assert_eq!(app.session.studio.meter_samples(), samples);
        app.action(AudioDock);
        app.tick();
        assert_eq!(app.session.studio.meter_samples(), (0, 0));
    });
}

#[test]
#[ignore = "requires Win32 and libmpv"]
fn restored_audio_dock_matches_saved_layout_and_closes_independently() {
    hidden_control_probe(|app| {
        for enabled in [false, true] {
            for mode in 0..=2 {
                let mut cfg = app.prefs;
                cfg[prefs::audio_meter] = usize::from(enabled);
                app.apply_prefs(cfg, false);
                app.apply_saved_layout(&format!("1 0 0 0 0\n1 0 0 0 0\n{mode} 0 0 0 0\n"));
                let open = mode != 0;
                assert_eq!(app.displays.audio.open, open);
                assert_eq!(app.displays.audio.floating(), mode == 2);
                assert_eq!(app.prefs.flag(prefs::audio_meter), open);
                assert_eq!(app.session.audio_cfg.flag(prefs::audio_meter), open);
                if !open {
                    app.action(AudioDock);
                }
                if enabled {
                    assert!(app.tool_event(Tool::Audio, WM_CLOSE, 0, 0));
                } else {
                    assert!(app.tool_event(Tool::Audio, WM_KEYDOWN, 27, 0));
                }
                assert!(!app.displays.audio.open && app.displays.scopes.open);
                assert!(!app.prefs.flag(prefs::audio_meter));
                assert!(!app.session.audio_cfg.flag(prefs::audio_meter));
            }
        }
    });
}

#[test]
#[ignore = "requires Win32, libmpv and FFmpeg"]
fn creator_stills_and_sequence_controls() {
    use creator::Op::*;
    let root = std::env::temp_dir().join(format!(
        "pv-creator-ui-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let first = root.join("render.0001.png");
    let second = root.join("render.0002.png");
    for f in [&first, &second] {
        std::fs::copy("docs/about.png", f).unwrap();
    }
    hidden_control_probe(|app| {
        app.apply_prefs(prefs::Prefs::default(), false);
        app.session.pause_on_start = true;
        let ready = |app: &mut App, count: usize| {
            wait_for(app, |a| {
                a.session.ready
                    && a.session.settled()
                    && a.session.st.w > 0
                    && a.session
                        .seq
                        .as_ref()
                        .is_some_and(|q| q.files.len() == count)
            });
            assert_eq!(app.v.still, count == 1);
        };
        app.session.open(vec![first.clone()]);
        ready(app, 2);
        app.action(Create(Images(1)));
        assert!(explorer::accepts(&first));
        ready(app, 1);
        app.action(Create(Actual));
        assert!(app.creator.actual.is_some());
        let (span, _) = app.image_transform();
        assert!((span[0] * app.v.scale as f64 - app.session.st.w as f64).abs() < 0.001);
        app.action(Create(Actual));
        assert!(app.creator.actual.is_none());
        app.action(Create(Images(2)));
        ready(app, 2);
        let third = root.join("render.0003.png");
        let mut cfg = app.prefs;
        cfg[prefs::render_watch] = 2;
        app.apply_prefs(cfg, false);
        wait_for(app, |a| a.creator.watching());
        std::fs::copy(&first, &third).unwrap();
        ready(app, 3);
        wait_for(app, |a| {
            a.session
                .seq
                .as_ref()
                .is_some_and(|q| q.index(a.session.st.time()) == 2)
        });
        cfg[prefs::render_watch] = 0;
        app.apply_prefs(cfg, false);
        app.action(Create(Images(3)));
        ready(app, 1);
        assert_eq!(app.session.queue.current(), Some(third.as_path()));
        for ext in ["webp", "avif"] {
            let file = root.join(format!("single.{ext}"));
            assert!(
                studio::command(&first)
                    .unwrap()
                    .args(["-frames:v", "1", "-vf", "scale=128:72"])
                    .arg(&file)
                    .status()
                    .unwrap()
                    .success()
            );
            app.session.open(vec![file.clone()]);
            ready(app, 1);
            assert_eq!(app.session.st.w, 128, "{ext}");
            eprintln!("verified {ext}");
        }
        for ext in ["heic", "heif"] {
            let file = root.join(format!("solid.{ext}"));
            std::fs::copy("tests/solid.heic", &file).unwrap();
            app.session.open(vec![file]);
            ready(app, 1);
            assert_eq!((app.session.st.w, app.session.st.h), (128, 72), "{ext}");
            eprintln!("verified {ext}");
        }
        app.action(Create(Plane(1)));
        assert_eq!(app.creator.plane, 1);
        app.action(SetBackground(0));
        assert_eq!(app.creator.plane, 0);
        app.action(Create(Back(0x888888)));
        app.action(Create(Plane(0)));
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("samples/sequence/渲染, shot.half.1001.exr");
        if fixture.is_file() {
            app.session.open(vec![fixture]);
            ready(app, 24);
            app.layout();
            app.action(Create(Back(0x808080)));
            let gray = frame_probe(app);
            assert!(gray[0][0].abs_diff(128) < 4, "{gray:?}");
            app.action(Create(Plane(6)));
            let semi = frame_probe(app);
            assert!(semi[1][0] > 240 && semi[1][2] < 20, "{semi:?}");
            app.action(Create(Plane(0)));
            app.action(Create(Depth));
            wait_for(app, |a| a.creator.plane == 9);
            app.action(Create(Plane(0)));
            let png = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("samples/sequence/渲染, shot.png8.1001.png");
            app.session.open(vec![png]);
            ready(app, 24);
            app.action(Create(Plane(7)));
            let residual = frame_probe(app);
            assert!(
                residual[0][0] > 220 && residual[0][2] > 220 && residual[1][0] < 20,
                "{residual:?}"
            );
            app.action(Create(Plane(0)));
            let normal = frame_probe(app);
            assert!(normal[0][0] < 200 && normal[2][0].abs_diff(118) <= 2);
        }
        app.session.stop();
    });
    std::fs::remove_dir_all(root).unwrap()
}

#[test]
#[ignore = "requires hidden Win32 window, libmpv and ffmpeg"]
fn still_photo_folder_navigation() {
    let root = std::env::temp_dir().join(format!(
        "pv-photo-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().unwrap().as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let png = root.join("设计图1.PNG");
    let jpg = root.join("设计图2.jpg");
    let last = root.join("设计图10.JPEG");
    std::fs::copy("docs/about.png", &png).unwrap();
    assert!(
        studio::command(&png)
            .unwrap()
            .args(["-vframes", "1", "-vf", "scale=320:180", "-update", "1"])
            .arg(&jpg)
            .status()
            .unwrap()
            .success()
    );
    std::fs::copy(&jpg, &last).unwrap();
    let other = root.join("设计图3.mp4");
    std::fs::write(&other, []).unwrap();
    let nested = root.join("设计图5.png");
    std::fs::create_dir(&nested).unwrap();
    hidden_control_probe(|app| {
        app.apply_prefs(prefs::Prefs::default(), false);
        app.v.motion = false;
        let ready = |app: &mut App, path: &std::path::Path| {
            wait_for(app, |a| {
                let s = &a.session;
                s.ready
                    && s.settled()
                    && s.st.pause
                    && !s.photo_pending()
                    && s.queue.current() == Some(path)
                    && s.st.w > 0
            });
            assert!(app.v.still && app.v.banner.is_none());
        };
        app.session.open(vec![png.clone()]);
        ready(app, &png);
        let vol = app.session.st.vol;
        render(app, "single-photo");
        assert!(app.v.hits.iter().any(|(_, a)| *a == Photo(true)));
        assert!(app.v.hits.iter().any(|(_, a)| *a == Photo(false)));
        assert!(
            !app.v
                .hits
                .iter()
                .any(|(_, a)| matches!(a, Seek | Play | Speed | Volume | Time | SequenceRate))
        );
        app.key(40, false);
        ready(app, &jpg);
        assert_eq!(app.session.st.w, 320);
        render(app, "next-photo");
        assert_eq!(app.session.photo_position(), Some((2, 3)));
        app.key(40, true);
        ready(app, &last);
        app.key(40, false);
        ready(app, &last);
        assert_eq!(app.session.photo_position(), Some((3, 3)));
        assert_eq!(app.session.queue.len(), 1);
        app.key(38, false);
        app.key(38, true);
        ready(app, &png);
        assert_eq!(app.session.st.vol, vol);
        assert_eq!(app.session.photo_position(), Some((1, 3)));
        app.key(38, false);
        ready(app, &png);
        assert_eq!(app.session.photo_position(), Some((1, 3)));
        // A multi-selection must keep its existing entries and deduplicate
        // images visited by the photo toolbar.
        app.session.open(vec![png.clone(), last.clone()]);
        ready(app, &png);
        assert_eq!(app.session.queue.len(), 2);
        for target in [&jpg, &last] {
            app.action(Photo(true));
            ready(app, target);
        }
        assert_eq!(app.session.queue.len(), 3);
        assert!(app.session.queue.items().contains(&png));
        app.action(Photo(false));
        ready(app, &jpg);
        assert_eq!(app.session.queue.len(), 3);
        // A normal direct open still detects numbered frames.
        let first = root.join("render.0001.png");
        let second = root.join("render.0002.png");
        for p in [&first, &second] {
            std::fs::copy(&png, p).unwrap();
        }
        app.session.pause_on_start = true;
        app.session.open(vec![first.clone()]);
        wait_for(app, |a| {
            a.session.ready && a.session.st.pause && a.session.settled()
        });
        assert!(!app.v.still && app.session.photo_position().is_none());
        assert_eq!(app.session.seq.as_ref().unwrap().files.len(), 2);
        render(app, "numbered-sequence");
        assert!(app.v.hits.iter().any(|(_, a)| *a == Seek));
        app.key(40, false);
        wait_for(app, |a| a.session.st.vol < vol);
        assert_eq!(app.session.queue.current(), Some(first.as_path()));
        let clip = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples/h264-aac.mp4");
        if clip.is_file() {
            app.session.open(vec![clip.clone()]);
            wait_for(app, |a| {
                a.session.ready && a.session.st.pause && a.session.settled()
            });
            assert!(!app.v.still);
            render(app, "video-after-photo");
            assert!(app.v.hits.iter().any(|(_, a)| *a == Seek));
            let quiet = app.session.st.vol;
            app.key(38, false);
            wait_for(app, |a| a.session.st.vol > quiet);
            assert_eq!(app.session.queue.current(), Some(clip.as_path()));
        }
        app.session.stop();
        for p in [first, second] {
            std::fs::remove_file(p).unwrap();
        }
    });
    for p in [png, jpg, last, other] {
        std::fs::remove_file(p).unwrap();
    }
    std::fs::remove_dir(nested).unwrap();
    std::fs::remove_dir(root).unwrap();
}

/// A sidebar should consume wheel input only inside its actual content bounds.
#[test]
#[ignore = "requires hidden Win32 window and the pinned libmpv DLL"]
fn sidebar_wheel_targets_visible_controls() {
    let failures = hidden_control_probe(|app| unsafe {
        let hwnd = app.win;
        let dc = GetDC(hwnd);
        let mut failures = vec![];
        app.session.ready = true;
        app.session.st.fps = 60.;
        app.session.st.dur = 180.;
        app.v.motion = false;
        for width in [640, 1100] {
            let c = Canvas::new(dc, (width, 640), 1.);
            for panel in [Panel::None, Panel::Notes, Panel::Quality, Panel::Media] {
                app.v.panel = panel;
                app.v.w = width;
                app.v.h = 640;
                app.v.scale = 1.;
                app.v.info_scroll = 0;
                app.v.paint(&c, &app.session, &app.displays, &mut app.qc);
                let (r, _) = app.v.hits.iter().find(|(_, a)| *a == Seek).unwrap();
                let (x, y) = (r.0 + r.2 - 32, r.mid().1);
                app.v.mouse = (x, y);
                assert_eq!(app.v.hit(), Seek);
                let mut pt = POINT { x, y };
                ClientToScreen(hwnd, &mut pt);
                let at = ((pt.y as isize) << 16) | (pt.x as u16 as isize);
                let fraction = app.v.fraction(Seek);
                let zoom = app.prefs[prefs::video_zoom];
                let volume = app.session.st.vol;
                app.session.notice = None;
                for hit in [Seek, Marker(15), NoteAt(30)] {
                    app.v.hits.push((R(x - 1, y - 1, 3, 3), hit));
                    for d in [120i16, 60, -240] {
                        app.v.mouse = (0, 0);
                        app.event(WM_MOUSEWHEEL, ((d as u16 as usize) << 16) | 8, at);
                        if app.v.fraction(Seek) != fraction
                            || app.prefs[prefs::video_zoom] != zoom
                            || app.session.st.vol != volume
                            || app.session.notice.is_some()
                            || app.v.info_scroll != 0
                        {
                            failures.push((width, panel, hit, d));
                        }
                    }
                    app.v.hits.pop();
                }
            }
        }
        ReleaseDC(hwnd, dc);
        failures
    });
    assert!(failures.is_empty(), "Ctrl+wheel misrouted: {failures:?}");
}

#[test]
#[ignore = "requires hidden Win32 window and the pinned libmpv DLL"]
fn queue_bottom_wheel_and_note_safety() {
    hidden_control_probe(|app| unsafe {
        app.v.w = 1200;
        app.v.h = 700;
        app.v.scale = 1.;
        app.v.panel = Panel::Queue;
        app.v.reveal_current = true;
        app.v.offset = 5;
        app.v.mouse = (1100, 680);
        assert!(app.v.sidebar().hit(app.v.mouse));
        assert!(!app.v.viewport().hit(app.v.mouse));
        let mut pt = POINT { x: 1100, y: 680 };
        ClientToScreen(app.win, &mut pt);
        let at = ((pt.y as isize) << 16) | (pt.x as u16 as isize);
        app.event(WM_MOUSEWHEEL, 120 << 16, at);
        assert!(!app.v.reveal_current && app.v.offset < 5);
        app.session.notes.remember = false;
        app.session.notes.update(100, "keep this draft").unwrap();
        assert!(app.session.notes.dirty());
        for a in [Open, Folder, Stop, Quit, Close] {
            assert!(app.leaves_media(a), "{a:?}");
        }
        for a in [
            Tab(Panel::Notes),
            WriteNotes,
            Reload,
            BackFrame,
            Play,
            Next,
            Pick(100),
        ] {
            assert!(!app.leaves_media(a), "{a:?}");
        }
        app.dispatch_action(Tab(Panel::Queue));
        assert_eq!(app.v.panel, Panel::Queue);
        assert!(app.session.notes.dirty());
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("samples");
        let a = dir.join("h264-aac.mp4");
        let b = dir.join("alpha-4444.mov");
        app.session.queue = pvplayer::app::play_queue::PlayQueue::single(a.clone());
        let generation = app.session.generation;
        assert_eq!(app.session.enqueue(vec![b.clone()]), 1);
        app.qc.issue_at(b);
        app.action(GoQc(0));
        assert_eq!(app.session.queue.current(), Some(a.as_path()));
        assert_eq!(app.session.generation, generation);
        assert!(app.session.notes.dirty());
        assert_eq!(app.session.notice.as_deref(), Some("请先保存当前批注"));
    });
}

/// Holding a toggle key must not undo the first press on auto-repeat.
#[test]
#[ignore = "requires hidden Win32 window and the pinned libmpv DLL"]
fn shortcut_repeats_do_not_toggle_modes() {
    let failures = hidden_control_probe(|app| {
        let mut failures = vec![];
        for key in [82, 84] {
            let snapshot = |a: &App| (a.session.repeat, a.v.tc_mode);
            let old = snapshot(app);
            app.shortcut(key, false, false, true, false);
            let first = snapshot(app);
            app.shortcut(key, true, false, true, false);
            let held = snapshot(app);
            eprintln!("TOGGLE Shift+{key} before={old:?} down={first:?} repeat={held:?}");
            if first == old || first != held {
                failures.push(key);
            }
        }
        failures
    });
    assert!(
        failures.is_empty(),
        "auto-repeat toggled modes: {failures:?}"
    );
}

/// Re-selecting a scope tab should preserve zoom and pan.
#[test]
#[ignore = "requires hidden Win32 window and the pinned libmpv DLL"]
fn active_scope_tab_preserves_zoom() {
    let failures = hidden_control_probe(|app| {
        let mut failures = vec![];
        for k in 1..=4 {
            let scopes = &mut app.session.scopes;
            let saved = scopes.workspace();
            let native = saved
                .split_whitespace()
                .skip(11)
                .collect::<Vec<_>>()
                .join(" ");
            scopes.restore(&format!("scope 1 {k} 0 12 85 552 410 2 113 97 {native}"));
            let before = scopes.workspace();
            app.action(ScopeSelect(k));
            let after = app.session.scopes.workspace();
            eprintln!(
                "SCOPE tab={k} before={} after={}",
                before.trim(),
                after.trim()
            );
            if before != after {
                failures.push(k);
            }
        }
        failures
    });
    assert!(failures.is_empty(), "re-selected scope reset: {failures:?}");
}

#[test]
#[ignore = "requires hidden Win32 window, libmpv and a local long GOP clip"]
fn key_jump_latency() {
    let file =
        std::env::var_os("PV_KEY_FILE").unwrap_or_else(|| "samples/stress/scrub60.mp4".into());
    hidden_control_probe(|app| {
        let mut cfg = prefs::Prefs::default();
        cfg[prefs::jump] = 1;
        app.apply_prefs(cfg, false);
        app.session.pause_on_start = true;
        app.session.m.set("mute", &Value::Flag(true));
        app.session.open(vec![file.into()]);
        wait_for(app, |a| {
            a.session.ready && a.session.settled() && a.session.st.pause && a.session.st.dur > 15.
        });
        for delta in [1, 1, 1, -1, -1, 1, 1, -1, 1, -1, -1, 1] {
            let base = app.session.st.time();
            // Measure the user's requested interval independently of the seek implementation.
            let t = base + 5. * delta as f64;
            let tolerance = 0.51 / app.session.st.frame_rate();
            let now = Instant::now();
            let key = if delta < 0 { 100 } else { 102 };
            app.event(WM_KEYDOWN, key, 0);
            app.event(WM_KEYUP, key, 0);
            let preview = app.session.quick.visible();
            let submit = now.elapsed().as_micros();
            wait_for(app, |a| {
                a.session.settled()
                    && !a.session.st.seeking
                    && (a.session.st.pos - t).abs() < tolerance
            });
            eprintln!(
                "JUMP {base:.3} -> {:.3} preview={preview} submit_us={submit} ready_ms={}",
                app.session.st.pos,
                now.elapsed().as_millis()
            );
        }
    });
}

#[test]
#[ignore = "Win32 playback cadence test with a long local clip"]
fn key_release_cadence() {
    let Some(file) = std::env::var_os("PV_KEY_FILE") else {
        return;
    };
    hidden_control_probe(|app| {
        for (sync, buffer) in [(0, 0), (0, 1), (1, 0), (2, 0), (3, 0)] {
            let mut cfg = prefs::Prefs::default();
            cfg[prefs::sync_mode] = sync;
            cfg[prefs::audio_buffer] = buffer;
            app.apply_prefs(cfg, false);
            app.session.m.set("mute", &Value::Flag(true));
            app.session.open(vec![file.clone().into()]);
            wait_for(app, |a| {
                a.session.ready
                    && a.session.settled()
                    && !a.session.st.pause
                    && a.session.st.pos > 0.75
            });
            for key in [39, 102] {
                app.event(WM_KEYDOWN, key, 0);
                wait_for(app, |a| a.session.st.rate == 3.);
                let start = Instant::now();
                wait_for(app, |_| start.elapsed().as_secs_f64() > 0.8);
                let drops = app.session.st.drops;
                let dec = app.session.st.decoder_drops;
                let base = app.session.st.pos;
                app.event(WM_KEYUP, key, 0);
                let mut last = base;
                let mut trace = Vec::new();
                let begin = Instant::now();
                while begin.elapsed().as_millis() < 850 {
                    app.tick();
                    let s = &app.session.st;
                    if s.pos != last {
                        trace.push((
                            begin.elapsed().as_millis(),
                            ((s.pos - last) * s.fps).round() as i32,
                        ));
                        last = s.pos;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                let s = &app.session.st;
                let gap = trace
                    .windows(2)
                    .map(|v| v[1].0 - v[0].0)
                    .max()
                    .unwrap_or_default();
                eprintln!(
                    "CAD {sync}/{buffer} {key} drop={} dec={} delta={:.3} gap={gap} first={:?}",
                    s.drops - drops,
                    s.decoder_drops - dec,
                    last - base,
                    &trace[..trace.len().min(15)]
                );
                assert_eq!(s.rate, 1.);
                assert!(
                    (0.65..1.15).contains(&(last - base)),
                    "media clock surged after key up"
                );
                assert!(gap < 180 && !trace.is_empty(), "stalled on release");
                assert!(
                    s.drops - drops < 4 && s.decoder_drops - dec < 4,
                    "burst of drops"
                );
            }
            app.session.stop();
            wait_for(app, |a| !a.session.ready);
        }
    });
}

#[test]
#[ignore = "requires libmpv and a seekable video over 16 seconds"]
fn key_hold_release_continuity() {
    let file =
        std::env::var_os("PV_KEY_FILE").unwrap_or_else(|| "samples/stress/scrub60.mp4".into());
    hidden_control_probe(|app| {
        app.apply_prefs(prefs::Prefs::default(), false);
        app.session.m.set("mute", &Value::Flag(true));
        app.session.open(vec![file.into()]);
        wait_for(app, |a| {
            a.session.ready && a.session.settled() && !a.session.st.pause
        });
        app.session.seek(5.);
        wait_for(app, |a| a.session.settled() && a.session.st.pos >= 5.1);
        for key in [102, 37, 39, 100] {
            let left = matches!(key, 37 | 100);
            let start_pos = app.session.st.pos;
            app.event(WM_KEYDOWN, key, 0);
            for _ in 0..16 {
                app.event(WM_KEYDOWN, key, 1 << 30);
                let sample = Instant::now();
                wait_for(app, |_| sample.elapsed().as_millis() >= 60);
                assert!(app.arrow.is_some(), "auto-repeat cancelled the hold");
                if !left {
                    assert!(!app.session.st.seeking);
                }
            }
            let at = app.session.shuttle.unwrap_or(app.session.st.pos);
            assert_eq!(app.session.shuttle.is_some(), left);
            assert!(if left {
                at < start_pos - 1.
            } else {
                at > start_pos + 1.
            });
            let seeks = app.session.completed_seeks;
            app.event(WM_KEYUP, key, 0);
            let released = Instant::now();
            let prev = std::cell::Cell::new((at, 0.));
            let worst = std::cell::Cell::new(0_f64);
            wait_for(app, |a| {
                let now = released.elapsed().as_secs_f64();
                if !left {
                    let (last, stamp) = prev.replace((a.session.st.pos, now));
                    worst.set(
                        worst
                            .get()
                            .max((a.session.st.pos - last).abs() - 3. * (now - stamp)),
                    );
                }
                now > 0.55
                    && a.session.settled()
                    && !a.session.st.seeking
                    && !a.session.st.pause
                    && a.session.st.rate == 1.
            });
            let end = app.session.st.pos;
            eprintln!(
                "HOLD key={key} start={start_pos:.3} release={at:.3} end={end:.3} excess={:.3}",
                worst.get()
            );
            assert!((at - 0.1..at + 1.4).contains(&end));
            if !left {
                assert_eq!(seeks, app.session.completed_seeks);
                assert!(worst.get() < 0.18);
            }
        }
    });
}

#[test]
#[ignore = "requires PV_KEY_FILE, a supported 4K AVC long GOP file and FFmpeg"]
fn key_warm_preview_matches_exact_source() {
    let Some(file) = std::env::var_os("PV_KEY_FILE") else {
        return;
    };
    hidden_control_probe(|app| {
        let mut cfg = prefs::Prefs::default();
        cfg[prefs::jump] = 1;
        app.apply_prefs(cfg, false);
        app.session.pause_on_start = true;
        app.session.m.set("mute", &Value::Flag(true));
        app.session.open(vec![file.into()]);
        wait_for(app, |a| {
            a.session.ready && a.session.settled() && a.session.st.pause
        });
        if !app.session.seek_threads {
            return;
        }
        let dc = unsafe { GetDC(app.win) };
        let canvas = Canvas::new(dc, (1920, 1080), 1.);
        unsafe {
            ReleaseDC(app.win, dc);
        }
        let warm = Instant::now();
        wait_until(app, 12, |a| a.session.quick.at(15.015).is_some());
        check_preview_size(app.session.quick.at(15.015).unwrap());
        eprintln!("WARM 15s in {} ms", warm.elapsed().as_millis());
        for key in [39, 102, 39, 100, 37, 39, 37, 102, 39, 100, 37, 100] {
            let base = app.session.st.pos;
            let seconds = if matches!(key, 37 | 100) { -5. } else { 5. };
            let start = Instant::now();
            app.event(WM_KEYDOWN, key, 0);
            app.event(WM_KEYUP, key, 0);
            let (t, _) = app.session.quick.frame().expect("no warm preview");
            assert!((t - base - seconds).abs() <= 0.51 / app.session.st.frame_rate());
            assert!(app.draw_plane(&canvas, R(0, 0, 1920, 1080)));
            unsafe {
                GdiFlush();
            }
            assert!(app.displays.painted(t));
            let us = start.elapsed().as_micros();
            wait_for(app, |a| {
                a.session.settled() && !a.session.st.seeking && (a.session.st.pos - t).abs() < 0.02
            });
            eprintln!(
                "WARM {base:.3} -> {t:.3} paint_us={us} ready_ms={}",
                start.elapsed().as_millis()
            );
        }
        wait_for(app, |a| !a.session.quick.visible());
        // Move outside all retained pages. The first tap must still work
        // from a cold position, then the next taps should paint while playing.
        let middle = app.session.st.dur * 0.5;
        app.session.seek(middle);
        wait_for(app, |a| {
            a.session.settled() && (a.session.st.pos - middle).abs() < 0.06
        });
        app.action(Play);
        wait_for(app, |a| {
            !a.session.st.pause && a.session.st.pos > middle + 0.1
        });
        for (i, key) in [39, 37, 102, 100].into_iter().enumerate() {
            if i > 0 {
                wait_until(app, 12, |a| {
                    let t = a.session.st.pos;
                    !a.session.quick.visible()
                        && a.session.quick.at(t - 5.).is_some()
                        && a.session.quick.at(t + 5.).is_some()
                });
            }
            let base = app.session.st.pos;
            let seconds = if matches!(key, 37 | 100) { -5. } else { 5. };
            let start = Instant::now();
            app.event(WM_KEYDOWN, key, 0);
            app.event(WM_KEYUP, key, 0);
            let preview = app.session.quick.visible();
            if i > 0 {
                assert!(preview);
                let (target, _) = app.session.quick.frame().unwrap();
                assert!((target - base - seconds).abs() < 0.03);
                assert!(app.draw_plane(&canvas, R(0, 0, 1920, 1080)));
                unsafe {
                    GdiFlush();
                }
                assert!(app.displays.painted(target));
            }
            let us = start.elapsed().as_micros();
            wait_for(app, |a| {
                a.session.settled()
                    && !a.session.st.seeking
                    && !a.session.st.pause
                    && (a.session.st.pos - base - seconds).abs() < 0.15
            });
            eprintln!(
                "MID {base:.3} -> {:.3} preview={preview} submit_paint_us={us} ready_ms={}",
                app.session.st.pos,
                start.elapsed().as_millis()
            );
        }
    });
}

#[test]
#[ignore = "requires libmpv and a seekable video over 16 seconds"]
fn key_playing_five_seconds() {
    let file =
        std::env::var_os("PV_KEY_FILE").unwrap_or_else(|| "samples/stress/scrub60.mp4".into());
    hidden_control_probe(|app| {
        let mut cfg = prefs::Prefs::default();
        cfg[prefs::jump] = 1;
        app.apply_prefs(cfg, false);
        app.session.m.set("mute", &Value::Flag(true));
        app.session.open(vec![file.into()]);
        wait_for(app, |a| {
            a.session.ready && a.session.settled() && !a.session.st.pause
        });
        app.session.seek(10.427);
        wait_for(app, |a| a.session.settled() && a.session.st.pos > 11.);
        let mut failures = Vec::new();
        for key in [37, 100, 39, 102] {
            let base = app.session.st.pos;
            let seconds = if matches!(key, 37 | 100) { -5. } else { 5. };
            let completed = app.session.completed_seeks;
            app.event(WM_KEYDOWN, key, 0);
            app.event(WM_KEYUP, key, 0);
            wait_for(app, |a| {
                a.session.completed_seeks > completed
                    && a.session.settled()
                    && !a.session.st.seeking
                    && !a.session.st.pause
                    && (a.session.st.pos - base).abs() > 0.2
            });
            let pos = app.session.st.pos;
            eprintln!("PLAY key={key} {base:.3} -> {pos:.3}");
            if (pos - base - seconds).abs() > 0.15 {
                failures.push((key, base, pos));
            }
            wait_for(app, |a| a.session.st.pos > pos + 0.5);
        }
        assert!(failures.is_empty(), "incorrect jumps: {failures:?}");
    });
}

#[test]
#[ignore = "requires libmpv and a seekable video"]
fn key_transport() {
    let file =
        std::env::var_os("PV_KEY_FILE").unwrap_or_else(|| "samples/stress/scrub60.mp4".into());
    hidden_control_probe(|app| {
        app.apply_prefs(prefs::Prefs::default(), false);
        app.session.pause_on_start = true;
        app.session.m.set("mute", &Value::Flag(true));
        app.session.open(vec![file.into()]);
        wait_for(app, |a| {
            a.session.ready && a.session.settled() && a.session.st.pause && a.session.st.dur > 15.
        });
        app.session.configure_audio(app.prefs, Some(1.5));
        for key in [102, 39, 37] {
            app.event(WM_KEYDOWN, key, 0);
            app.event(WM_KEYUP, key, 0);
        }
        wait_for(app, |a| {
            a.session.settled() && (a.session.st.pos - 1.).abs() < 0.03 && a.session.st.rate == 1.5
        });
        for (key, up) in [(102, 39), (37, 100)] {
            let t = app.session.st.pos;
            let left = key == 37;
            app.event(WM_KEYDOWN, key, 0);
            app.event(WM_KEYDOWN, key, 1 << 30);
            assert!(app.session.st.pause && app.session.settled());
            wait_for(app, |a| {
                if left {
                    a.session.shuttle.is_some()
                } else {
                    a.session.st.rate == 3. && !a.session.st.backward && !a.session.st.pause
                }
            });
            let now = Instant::now();
            wait_for(app, |a| {
                if left {
                    a.session.shuttle.is_some_and(|v| v < t - 0.9)
                } else {
                    a.session.st.pos > t + 0.9
                }
            });
            eprintln!(
                "HOLD key={key} from={t} to={} elapsed_ms={}",
                app.session.st.pos,
                now.elapsed().as_millis()
            );
            let goal = app.session.shuttle;
            app.event(WM_KEYUP, up, 0);
            if let Some(goal) = goal {
                wait_for(app, |a| {
                    a.session.settled() && (a.session.st.pos - goal).abs() < 0.14
                });
            }
            wait_for(app, |a| {
                a.session.st.pause
                    && a.session.st.rate == 1.5
                    && !a.session.st.backward
                    && !a.session.st.seeking
            });
        }
        app.action(Play);
        wait_for(app, |a| !a.session.st.pause);
        app.event(WM_KEYDOWN, 102, 0);
        wait_for(app, |a| a.session.st.rate == 3.);
        app.event(WM_KILLFOCUS, 0, 0);
        wait_for(app, |a| a.session.st.rate == 1.5 && !a.session.st.pause);
        app.event(WM_KEYUP, 102, 0);
        assert!(app.arrow.is_none());
        app.v.entry = Some(String::new());
        app.event(WM_KEYDOWN, 100, 0);
        app.event(WM_KEYUP, 100, 0);
        assert_eq!(app.v.entry.as_deref(), Some("4"));
    });
}

#[test]
#[ignore = "opt-in visible desktop check using alternating solid PNG/JPEG fixtures"]
fn key_photo_display() {
    let Some(path) = std::env::var_os("PV_PHOTO_TEST") else {
        return;
    };
    hidden_control_probe(|app| unsafe {
        app.apply_prefs(prefs::Prefs::default(), false);
        app.v.motion = true;
        SetWindowPos(
            app.win,
            HWND_TOPMOST,
            90,
            110,
            640,
            410,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        app.session.open(vec![path.into()]);
        wait_for(app, |a| {
            a.session.ready && a.session.settled() && a.session.st.pause
        });
        let start = Instant::now();
        wait_for(app, |_| start.elapsed().as_millis() > 250);
        let mut r = RECT::default();
        GetWindowRect(app.video, &mut r);
        let dc = GetDC(null_mut());
        let red = || GetPixel(dc, (r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let mut samples = 0;
        let mut bad = 0;
        let mut hidden = 0;
        let mut failures = vec![];
        eprintln!("start={:x}", red());
        for i in 0..16 {
            let key = if i % 2 == 0 { 40 } else { 38 };
            app.event(WM_KEYDOWN, key, 0);
            let start = Instant::now();
            loop {
                app.tick();
                let px = red();
                samples += 1;
                if px & 255 < 180 || px == u32::MAX {
                    bad += 1;
                    if failures.len() < 16 {
                        failures.push((i, start.elapsed().as_millis(), px));
                    }
                }
                if IsWindowVisible(app.video) == 0 {
                    hidden += 1;
                }
                if app.session.ready
                    && app.session.settled()
                    && !app.session.photo_pending()
                    && start.elapsed().as_millis() > 95
                {
                    assert_eq!(px >> 8 & 255 > 180, i % 2 == 1, "{i} {px:x}");
                    break;
                }
                assert!(start.elapsed().as_secs() < 4);
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        ReleaseDC(null_mut(), dc);
        ShowWindow(app.win, SW_HIDE);
        eprintln!("PHOTO samples={samples} hidden={hidden} bad={bad} {failures:?}");
        assert_eq!((hidden, bad), (0, 0));
    });
}

fn check_preview_size(bytes: &[u8]) {
    use zune_jpeg::{JpegDecoder, zune_core::bytestream::ZCursor};
    let mut jpeg = JpegDecoder::new(ZCursor::new(bytes));
    jpeg.decode_headers().unwrap();
    let size = jpeg.info().unwrap();
    eprintln!("PREVIEW {}x{}", size.width, size.height);
    assert!(size.width >= 1920);
}

#[test]
#[ignore = "requires a long local video"]
fn key_long_drag() {
    let Some(file) = std::env::var_os("PV_KEY_FILE") else {
        return;
    };
    hidden_control_probe(|app| {
        let mut cfg = prefs::Prefs::default();
        cfg[prefs::live] = 1;
        app.apply_prefs(cfg, false);
        app.session.pause_on_start = true;
        app.session.m.set("mute", &Value::Flag(true));
        app.session.open(vec![file.into()]);
        wait_for(app, |a| {
            a.session.ready
                && a.session.settled()
                && a.session.st.pause
                && a.session.st.w > 0
                && a.session.st.dur > 300.
        });
        render(app, "keys");
        let track = app.v.hits.iter().find(|e| e.1 == Seek).unwrap().0;
        let scale = app.v.scale;
        let pos = |x: i32| {
            ((track.mid().1 as f32 * scale).round() as isize) << 16
                | ((track.0 + track.2 * x / 1000) as f32 * scale).round() as isize
        };
        let dc = unsafe { GetDC(app.win) };
        let canvas = Canvas::new(dc, (1920, 1080), 1.);
        unsafe {
            ReleaseDC(app.win, dc);
        }
        for mode in [1, 0, 2, 3] {
            if mode >= 2 && !app.session.seek_threads {
                break;
            }
            cfg[prefs::quick_mp4] = usize::from(mode != 1);
            app.apply_prefs(cfg, false);
            let pause = Instant::now();
            wait_for(app, |_| pause.elapsed().as_millis() > 250);
            if mode >= 2 {
                wait_until(app, 30, |a| {
                    a.session.quick.has_sync() && !a.session.quick.visible()
                });
                eprintln!("SYNC ready after {}ms", pause.elapsed().as_millis());
            }
            let mut last = None;
            let mut times = Vec::new();
            let mut x = if mode == 3 { 690 } else { 400 };
            let start = Instant::now();
            app.event(WM_LBUTTONDOWN, 1, pos(x));
            let before = app.session.completed_seeks;
            let mut count = 0;
            let mut first = None;
            while start.elapsed().as_millis() < 2400 {
                let ms = start.elapsed().as_millis() as i32;
                let p = if mode == 3 {
                    690 - ms / 8
                } else {
                    400 + ms / 8
                };
                let request = Instant::now();
                if p != x {
                    x = p;
                    app.event(WM_MOUSEMOVE, 1, pos(p));
                }
                app.tick();
                if mode >= 2
                    && let Some((t, bytes)) = app.session.quick.frame()
                    && last != Some(t)
                {
                    if last.is_none() {
                        check_preview_size(bytes);
                    }
                    if let Some(previous) = last {
                        assert!(if mode == 3 {
                            t < previous
                        } else {
                            t > previous
                        });
                    }
                    assert!(app.draw_plane(&canvas, R(0, 0, 1920, 1080)));
                    unsafe {
                        GdiFlush();
                    }
                    assert!(app.displays.painted(t));
                    first.get_or_insert(start.elapsed().as_millis() as i32);
                    times.push(request.elapsed().as_micros());
                    last = Some(t);
                }
                count = app.session.completed_seeks - before;
                if count > 0 {
                    first.get_or_insert(ms);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(app.session.scrubbing);
            if mode >= 2 {
                times.sort_unstable();
                assert!(times.len() >= 2);
                eprintln!(
                    "SYNC mode={mode} painted={} p50_us={} p95_us={}",
                    times.len(),
                    times[times.len() / 2],
                    times[times.len() * 95 / 100]
                );
            }
            let end = Instant::now();
            app.event(WM_LBUTTONUP, 0, pos(x + if mode == 3 { -2 } else { 0 }));
            if mode == 3 {
                assert!(
                    app.session.quick.visible(),
                    "final mouse-up discarded preview"
                );
            }
            wait_for(app, |a| {
                a.session.settled()
                    && !a.session.st.seeking
                    && (a.session.st.pos - a.v.seek).abs() * a.session.st.fps < 0.6
            });
            eprintln!(
                "DRAG mode={mode} first_ms={first:?} completed={count} release_ms={} target={} pos={}",
                end.elapsed().as_millis(),
                app.v.seek,
                app.session.st.pos
            );
            if mode >= 2 {
                wait_for(app, |a| !a.session.quick.visible());
            }
        }
    });
}

#[test]
#[ignore = "opt-in SDR desktop check using 960x400 circle and edge bars"]
fn key_resize_display() {
    let Some(file) = std::env::var_os("PV_ROUND_TEST") else {
        return;
    };
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    hidden_control_probe(|app| unsafe {
        app.apply_prefs(prefs::Prefs::default(), false);
        SetWindowPos(
            app.win,
            HWND_TOPMOST,
            100,
            140,
            700,
            540,
            SWP_SHOWWINDOW | SWP_NOACTIVATE,
        );
        app.session.pause_on_start = true;
        app.session.open(vec![file.into()]);
        wait_for(app, |a| {
            a.session.ready && a.session.settled() && a.session.st.pause && a.session.st.aspect > 0.
        });
        let start = Instant::now();
        wait_for(app, |_| start.elapsed().as_millis() > 200);
        let dc = GetDC(null_mut());
        let small = CreateCompatibleDC(dc);
        SetStretchBltMode(small, COLORONCOLOR);
        let bitmap = CreateCompatibleBitmap(dc, 192, 80);
        let old = SelectObject(small, bitmap);
        let mut seen = 0;
        let mut bad = 0;
        let mut worst = 0;
        let mut skipped = 0;
        for action in [Full, Full, Max, Max, Full, Full] {
            app.action(action);
            let start = Instant::now();
            while start.elapsed().as_millis() < 240 {
                app.tick();
                let mut r = RECT::default();
                GetWindowRect(app.video, &mut r);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                assert!((w * 5 - h * 12).abs() <= 7, "{w} {h}");
                assert_ne!(
                    StretchBlt(small, 0, 0, 192, 80, dc, r.left, r.top, w, h, SRCCOPY),
                    0
                );
                let white = |x, y| GetPixel(small, x, y) & 255 > 200;
                let x = (5..187).filter(|i| white(*i, 40)).count();
                let y = (5..75).filter(|i| white(96, *i)).count();
                if (seen + skipped) % 30 == 0 {
                    eprintln!(
                        "sample {w} {h} at {},{} {x} {y} center={:x} edge={:x} screen={:x}",
                        r.left,
                        r.top,
                        GetPixel(small, 96, 40),
                        GetPixel(small, 14, 14),
                        GetPixel(dc, r.left + w / 2, r.top + h / 2)
                    );
                }
                if white(96, 40) && !white(14, 14) && !white(178, 66) && x > 10 && y > 10 {
                    seen += 1;
                    worst = worst.max(x.abs_diff(y));
                    if x.abs_diff(y) > 3 {
                        bad += 1;
                    }
                } else {
                    skipped += 1;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            if app.v.full {
                app.last_move = Instant::now() - Duration::from_secs(10);
                app.tick();
                assert!(app.cursor_idle);
                app.event(WM_SETCURSOR, 0, HTCLIENT as isize);
                assert!(GetCursor().is_null());
                app.event(WM_MOUSEMOVE, 0, 170 | (154 << 16));
                assert!(!app.cursor_idle && !GetCursor().is_null());
            }
        }
        SelectObject(small, old);
        DeleteObject(bitmap);
        DeleteDC(small);
        ReleaseDC(null_mut(), dc);
        ShowWindow(app.win, SW_HIDE);
        eprintln!("RESIZE circles={seen} worst_px={worst} bad={bad} skipped={skipped}");
        assert!(seen > 10 && bad == 0);
    });
}
