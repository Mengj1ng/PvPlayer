use super::*;

#[test]
fn opening_animates_once_per_file_and_honors_reduced_motion() {
    let mut view = View {
        motion: true,
        ..Default::default()
    };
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
    view.opening(2, false, true);
    assert!(view.loading_since.is_none() && view.entered.is_none());
}

#[track_caller]
fn wait_for(app: &mut App, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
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
            start.elapsed().as_secs() < 6,
            "timeout: {} {} ready {} pause {} time {} eof {} alpha {}",
            app.session.title,
            app.session.error,
            app.session.ready,
            app.session.st.pause,
            app.session.st.pos,
            app.session.st.eof,
            app.session.st.pix
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn render(app: &mut App, name: &str) {
    unsafe {
        let dc = GetDC(app.win);
        let size = (app.v.w, app.v.h);
        let c = Canvas::new(dc, size, 1.);
        app.v.paint(&c, &app.session);
        if let Some(out) = std::env::var_os("MPLAYER_TEST_FRAMES") {
            c.save_frame(PathBuf::from(out).join(format!("{name}-{}x{}.bgr", size.0, size.1)));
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
    app.session.open(vec![path]);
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
        app.tick();
        if Instant::now() >= next_paint {
            next_paint += Duration::from_micros(16683);
            app.refresh();
            app.paint();
            paints += 1;
        }
        let t = &app.session.st;
        assert!(app.session.error.is_empty(), "opening reference failed");
        if app.session.ready && t.w > 0 && t.pos > 0. {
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
fn run_hidden(reference: Option<PathBuf>) {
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
        let class = wide(if reference.is_some() {
            "Mplayer.Reference"
        } else {
            "Mplayer.Test"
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
        let mut app = App::create(hwnd).unwrap();
        if let Some(path) = reference {
            realtime(&mut app, path);
            drop(app);
            DestroyWindow(hwnd);
            GdiplusShutdown(token);
            return;
        }
        let orig = (app.v.w, app.v.h);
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
        }
        ReleaseDC(hwnd, dc);
        app.apply_prefs(Default::default(), false);
        render(&mut app, "empty");
        for fkey in [116, 118] {
            app.key(fkey, false);
            assert_eq!(IsWindowEnabled(hwnd), 0);
            let cls = wide("Mplayer.Options");
            let dialog = FindWindowExW(null_mut(), null_mut(), cls.as_ptr(), null());
            assert!(!dialog.is_null());
            assert_eq!(GetWindow(dialog, GW_OWNER), hwnd);
            SendMessageW(dialog, WM_KEYDOWN, 40, 0);
            SendMessageW(dialog, WM_KEYDOWN, 9, 0);
            SendMessageW(dialog, WM_KEYDOWN, 32, 0);
            SendMessageW(dialog, WM_KEYDOWN, 27, 0);
            wait_for(&mut app, |_| IsWindowEnabled(hwnd) != 0);
            assert_eq!(app.prefs, prefs::Prefs::default());
        }
        app.key(117, false);
        assert!(app.v.panel == Panel::Queue);
        app.key(117, false);
        assert!(app.v.panel == Panel::None);
        let do_click = |app: &mut App, a: Action| {
            let r = app.v.hits.iter().find(|item| item.1 == a).unwrap().0;
            let (x, y) = r.mid();
            let scale = app.v.scale;
            let l = ((y as f32 * scale) as isize) << 16 | (x as f32 * scale) as isize;
            app.event(WM_LBUTTONDOWN, 0, l);
            app.event(WM_LBUTTONUP, 0, l);
        };
        do_click(&mut app, Info);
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
        app.key(190, false);
        wait_for(&mut app, |a| a.session.st.pos > 1.53 && a.session.st.pause);
        app.key(188, false);
        wait_for(&mut app, |a| a.session.st.pos < 1.52 && a.session.st.pause);
        app.key(71, false);
        assert_eq!(app.session.back, Backdrop::Black);
        app.key(76, false);
        render(&mut app, "queue");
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
        wait_for(&mut app, |a| {
            !a.session.st.pause && a.session.st.pos > 1.76 && a.session.st.pos < 2.1
        });
        assert!(!app.session.scrubbing);
        app.action(Play);
        wait_for(&mut app, |a| a.session.st.pause);
        app.begin_address();
        for key in b"00000106" {
            app.key(*key as usize, false)
        }
        app.key(13, false);
        wait_for(&mut app, |a| {
            a.session.st.tc_label(a.session.st.time()) == "00:00:01:06"
        });
        assert!(app.session.st.pause);
        // Render the thumbnail popover into a private bitmap without touching the desktop.
        let path = dir.join("h264-aac.mp4");
        let start = Instant::now();
        while !app.preview.precise() {
            app.preview.request(&path, 1.25, 3.);
            std::thread::sleep(Duration::from_millis(10));
            assert!(start.elapsed().as_secs() < 4);
        }
        let dc = GetDC(hwnd);
        let canvas = Canvas::new(dc, (236, 164), 1.);
        app.draw_preview(&canvas);
        if let Some(out) = std::env::var_os("MPLAYER_TEST_FRAMES") {
            canvas.save_frame(PathBuf::from(out).join("thumbnail.bgr"))
        }
        drop(canvas);
        ReleaseDC(hwnd, dc);
        app.hide_preview();
        if std::env::var_os("MPLAYER_EXTRA").is_some() {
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
        drop(app);
        DestroyWindow(hwnd);
        GdiplusShutdown(token);
    }
}
