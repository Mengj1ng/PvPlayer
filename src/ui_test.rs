use super::*;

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
        if let Some(out) = std::env::var_os("LUMA_TEST_FRAMES") {
            c.save_frame(PathBuf::from(out).join(format!("{name}-{}x{}.bgr", size.0, size.1)));
        }
        drop(c);
        ReleaseDC(app.win, dc);
    }
}

#[test]
#[ignore = "requires libmpv and synthetic fixtures"]
fn hidden_window() {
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
        let class = wide("LumaPlayer.Test");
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
        let orig = (app.v.w, app.v.h);
        render(&mut app, "empty");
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
        drop(app);
        DestroyWindow(hwnd);
        GdiplusShutdown(token);
    }
}
