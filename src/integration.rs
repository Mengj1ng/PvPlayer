use std::os::windows::process::CommandExt;
pub fn launch(task: &str) -> String {
    let url = match task {
        "defaults" => "ms-settings:defaultapps?registeredAppUser=PvPlayer",
        "updates" => "https://github.com/Mengj1ng/PvPlayer/releases/latest",
        _ => return manage(),
    };
    let result = unsafe {
        super::ShellExecuteW(
            std::ptr::null_mut(),
            super::wide("open").as_ptr(),
            super::wide(url).as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            super::SW_SHOWNORMAL,
        )
    };
    if result as usize <= 32 {
        "打开失败".into()
    } else {
        String::new()
    }
}
fn manage() -> String {
    let Ok(p) = std::env::current_exe() else {
        return "找不到程序".into();
    };
    let script = p.with_file_name("PvIntegration.exe");
    if !script.exists() {
        return "请使用完整发布包".into();
    }
    if std::process::Command::new(script)
        .arg("formats")
        .env(
            "PVPLAYER_UI_THEME",
            if skin::current().dark {
                "dark"
            } else {
                "light"
            },
        )
        .creation_flags(0x08000000)
        .spawn()
        .is_err()
    {
        "无法启动关联管理器".into()
    } else {
        String::new()
    }
}

use super::*;
pub const PROJECT: &str = "https://github.com/Mengj1ng/PvPlayer";
pub fn check_about() {
    if !cfg!(test) {
        std::thread::spawn(|| {
            updates(false, false);
        });
    }
}
use std::os::windows::ffi::OsStrExt;
#[repr(C)]
struct Transfer {
    tag: usize,
    len: u32,
    payload: *const u16,
}
const MAGIC: usize = 0x50565037;
pub fn window_class(preview: bool) -> &'static str {
    if preview {
        "PvPlayer.Preview.1"
    } else {
        "PvPlayer.Main.1"
    }
}
#[test]
fn preview_cannot_receive_regular_file_opens() {
    assert_eq!(window_class(false), "PvPlayer.Main.1");
    assert_ne!(window_class(false), window_class(true));
}
pub fn reuse(paths: &[PathBuf], mode: usize) -> bool {
    unsafe {
        let class = wide(window_class(false));
        let sleeping = wide(lifecycle::SLEEPING);
        let mut w = null_mut();
        // An unrelated visible window may be first in Z order. Keep the
        // requested "new window" policy but reuse the idle host if present.
        loop {
            w = FindWindowExW(null_mut(), w, class.as_ptr(), std::ptr::null());
            if w.is_null()
                || !GetPropW(w, sleeping.as_ptr()).is_null()
                || (!paths.is_empty() && mode != 0 && IsWindowVisible(w) != 0)
            {
                break;
            }
        }
        if w.is_null() {
            return false;
        }
        if paths.is_empty() {
            let mut ok = 0;
            SendMessageTimeoutW(
                w,
                lifecycle::RESTORE,
                0,
                0,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                1000,
                &mut ok,
            );
            return ok == 1;
        }
        let data = paths
            .iter()
            .flat_map(|p| p.as_os_str().encode_wide().chain([0]))
            .collect::<Vec<_>>();
        if data.len() > 32768 {
            return false;
        }
        let packet = Transfer {
            tag: MAGIC,
            len: (2 * data.len()) as u32,
            payload: data.as_ptr(),
        };
        let mut ok = 0;
        SendMessageTimeoutW(
            w,
            WM_COPYDATA,
            0,
            &packet as *const _ as isize,
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            1000,
            &mut ok,
        );
        if ok == 1 {
            ShowWindowAsync(w, SW_RESTORE);
            SetForegroundWindow(w);
            return true;
        }
        false
    }
}
pub unsafe fn accept(l: isize, app: &mut App) -> isize {
    let mode = app.prefs[prefs::instances];
    if l == 0 || app.creator.preview || mode == 0 && app.life.idle.is_none() {
        return 0;
    }
    let msg = unsafe { &*(l as *const Transfer) };
    if msg.tag != MAGIC || msg.len > 65536 || msg.len % 2 != 0 || msg.payload.is_null() {
        return 0;
    }
    let data = unsafe { std::slice::from_raw_parts(msg.payload, msg.len as usize / 2) };
    let paths = data
        .split(|v| *v == 0)
        .filter(|s| !s.is_empty())
        .map(|s| PathBuf::from(OsString::from_wide(s)))
        .collect::<Vec<_>>();
    if paths.is_empty()
        || !paths.iter().all(|p| {
            p.is_absolute()
                && !p.to_string_lossy().starts_with('\\')
                && pvplayer::app::media_ext::is_supported_media(p)
                && p.is_file()
        })
    {
        return 0;
    }
    // Returning zero lets Explorer open the incoming files in a new window.
    let enqueue = mode == 2 && app.session.ready;
    if !enqueue && (app.input.is_some() || app.session.notes.dirty()) {
        app.session.notice = Some("为保留当前编辑，文件将在新窗口打开".into());
        app.refresh();
        return 0;
    }
    if app.yield_cold_window() {
        return 0;
    }
    app.wake_window();
    if enqueue {
        app.session.enqueue(paths);
    } else {
        app.session.open(paths);
    }
    1
}
fn version(v: &str) -> Option<[u32; 3]> {
    let mut it = v.trim().trim_start_matches('v').split('.');
    let nums = [
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    ];
    it.next().is_none().then_some(nums)
}
const CHECKING: &str = "正在后台检查更新";
const FAILED: &str = "更新检查或校验失败";
const UNREACHABLE: &str = "无法连接 GitHub";
const TIMEOUT: &str = "连接超时";
const LIMITED: &str = "检查次数受限，请稍后重试";
const SERVICE: &str = "GitHub 暂时不可用";
#[derive(Clone, Copy, Debug)]
enum Phase {
    Connect,
    Receiving(u64),
    Retry(u64),
    Verify,
}
#[derive(Clone, Copy, Debug)]
pub struct Progress {
    done: u64,
    total: u64,
    phase: Phase,
    at: Instant,
}
impl Progress {
    pub fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split_ascii_whitespace();
        let kind = fields.next()?;
        let done = fields.next()?.parse().ok()?;
        let total = fields.next()?.parse().ok()?;
        if total == 0 || total > 1 << 30 || done > total {
            return None;
        }
        let phase = match kind {
            "connect" => Phase::Connect,
            "progress" => Phase::Receiving(fields.next()?.parse().ok()?),
            "verify" if done == total => Phase::Verify,
            "retry" => Phase::Retry(
                fields
                    .next()?
                    .parse()
                    .ok()
                    .filter(|v| (1..=3).contains(v))?,
            ),
            _ => return None,
        };
        fields.next().is_none().then(|| Self {
            done,
            total,
            phase,
            at: Instant::now(),
        })
    }
    pub fn fraction(self) -> f32 {
        self.done as f32 / self.total as f32
    }
    pub fn volume(self) -> String {
        format!(
            "{:.1} / {:.1} MiB",
            self.done as f64 / 1048576.,
            self.total as f64 / 1048576.
        )
    }
    pub fn detail(self) -> String {
        let rate = match self.phase {
            Phase::Connect => locale::tr("正在连接").into_owned(),
            Phase::Verify => locale::tr("正在校验").into_owned(),
            Phase::Retry(n) => format!("{} {n}/3", locale::tr("重试中")),
            Phase::Receiving(_) if self.at.elapsed() >= Duration::from_secs(3) => {
                locale::tr("等待网络").into_owned()
            }
            Phase::Receiving(0) => "— KiB/s".to_owned(),
            Phase::Receiving(v) if v < 1024 => format!("{v} B/s"),
            Phase::Receiving(v) if v < 1048576 => format!("{:.1} KiB/s", v as f64 / 1024.),
            Phase::Receiving(v) => format!("{:.1} MiB/s", v as f64 / 1048576.),
        };
        format!("{}%   ·   {rate}", self.done * 100 / self.total)
    }
}
#[derive(Clone, Default)]
pub struct UpdateState {
    pub status: Option<String>,
    pub latest: Option<String>,
    pub progress: Option<Progress>,
}
static STATE: std::sync::Mutex<UpdateState> = std::sync::Mutex::new(UpdateState {
    status: None,
    latest: None,
    progress: None,
});
pub fn snapshot() -> UpdateState {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
#[cfg(test)]
pub fn with_sample_progress(draw: impl FnOnce()) {
    let saved = snapshot();
    STATE.lock().unwrap().progress = Progress::parse("progress 84279214 147275264 475648");
    draw();
    *STATE.lock().unwrap() = saved;
}
impl UpdateState {
    fn begin(&mut self) -> bool {
        if self.status.as_deref() == Some(CHECKING) {
            return false;
        }
        self.latest = None;
        self.progress = None;
        self.status = Some(CHECKING.into());
        true
    }
    pub fn about_text(&self) -> String {
        if let Some(progress) = self.progress {
            return format!("{}    {}", progress.volume(), progress.detail());
        }
        if let Some(tag) = &self.latest {
            return format!("{}  {tag}   ›", locale::tr("发现新版本"));
        }
        locale::tr(match self.status.as_deref() {
            Some("已是最新版本") => "已是最新版本",
            Some(UNREACHABLE) => "无法连接 GitHub，点击重试",
            Some(TIMEOUT) => "连接超时，点击重试",
            Some(LIMITED) => LIMITED,
            Some(SERVICE) => "GitHub 暂时不可用，点击重试",
            Some(FAILED) => "检查失败，点击重试",
            _ => "正在检查更新…",
        })
        .into_owned()
    }
}
pub fn update_status() -> Option<String> {
    let state = snapshot();
    if state.progress.is_some() {
        return Some(state.about_text());
    }
    state.status
}
fn run_updater(
    exe: &std::path::Path,
    download: bool,
    current: &str,
) -> Result<String, &'static str> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(exe)
        .args([if download { "download" } else { "check" }, current])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|_| FAILED)?;
    // Drain the helper pipe during downloads so progress cannot block the writer.
    // Keep network reads and process waits off the UI thread.
    let mut final_line = None;
    if download {
        use std::io::{BufRead, BufReader};
        let pipe = child.stdout.take().ok_or(FAILED)?;
        for line in BufReader::new(pipe).lines() {
            let line = line.map_err(|_| FAILED)?;
            if let Some(progress) = Progress::parse(&line) {
                STATE.lock().map_err(|_| FAILED)?.progress = Some(progress);
            } else {
                final_line = Some(line);
            }
        }
    } else {
        let started = Instant::now();
        while child.try_wait().map_err(|_| FAILED)?.is_none() {
            if started.elapsed() >= Duration::from_secs(12) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(TIMEOUT);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    let result = child.wait_with_output().map_err(|_| FAILED)?;
    match result.status.code() {
        Some(0) if download => final_line.ok_or(FAILED),
        Some(0) => Ok(String::from_utf8(result.stdout)
            .map_err(|_| FAILED)?
            .trim()
            .to_string()),
        Some(2) => Err(UNREACHABLE),
        Some(3) => Err(TIMEOUT),
        Some(4) => Err(LIMITED),
        Some(5) => Err(SERVICE),
        _ => Err(FAILED),
    }
}
#[test]
fn download_progress_updates_speed_and_rejects_invalid_ranges() {
    let mut p = Progress::parse("progress 524288 1048576 2097152").unwrap();
    assert_eq!(p.fraction(), 0.5);
    assert_eq!(p.volume(), "0.5 / 1.0 MiB");
    assert!(p.detail().contains("2.0 MiB/s"));
    p.at -= Duration::from_secs(4);
    assert!(!p.detail().contains("MiB/s"));
    assert!(
        Progress::parse("retry 10 42 2")
            .unwrap()
            .detail()
            .ends_with("2/3")
    );
    for line in [
        "progress 1 0 1",
        "progress 7 6 88",
        "verify 2 3",
        "retry 1 2 8",
        "connect 0 2 2",
        "current",
    ] {
        assert!(Progress::parse(line).is_none());
    }
}
fn describe(state: &mut UpdateState, status: &str, download: bool, manual: bool) -> Option<String> {
    if status == "current" {
        return Some("已是最新版本".into());
    }
    let (phase, tag) = status.split_once(' ')?;
    if version(tag)? <= version(env!("CARGO_PKG_VERSION"))? {
        return None;
    }
    if phase == "available" || phase == "ready" && download {
        state.latest = Some(tag.to_owned());
    }
    match phase {
        "available" => Some(format!("可更新至 {tag} · 在基本设置中下载")),
        "ready" if download => {
            if manual {
                let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("PvPlayer/Updates");
                unsafe {
                    if ShellExecuteW(
                        std::ptr::null_mut(),
                        wide("open").as_ptr(),
                        wide(&dir).as_ptr(),
                        std::ptr::null(),
                        std::ptr::null(),
                        SW_SHOWNORMAL,
                    ) as usize
                        <= 32
                    {
                        return Some(format!("更新包已校验 · {}", dir.display()));
                    }
                }
            }
            Some(format!("更新包已校验 {tag} · 在基本设置中查看"))
        }
        _ => None,
    }
}
pub fn updates(download: bool, manual: bool) -> Option<String> {
    if !STATE.lock().ok()?.begin() {
        return None;
    }
    let result = std::env::current_exe().map_err(|_| FAILED).and_then(|exe| {
        run_updater(
            &exe.with_file_name("PvIntegration.exe"),
            download,
            env!("CARGO_PKG_VERSION"),
        )
    });
    let state = finish(result, download, manual);
    let show = manual || state.latest.is_some();
    let message = state.status.clone();
    *STATE.lock().ok()? = state;
    message.filter(|_| show)
}
fn finish(result: Result<String, &'static str>, download: bool, manual: bool) -> UpdateState {
    let mut state = UpdateState::default();
    let message = match result {
        Ok(status) => {
            describe(&mut state, &status, download, manual).unwrap_or_else(|| FAILED.into())
        }
        Err(error) => error.to_owned(),
    };
    state.status = Some(message);
    state
}
#[test]
fn about_only_shows_newer_stable_versions() {
    let check = |msg: &str| finish(Ok(msg.into()), false, false);
    assert!(check("current").latest.is_none());
    for invalid in [
        "available v0.99.99",
        "available v99.5.1-pre",
        "available unknown",
        "waiting v99.5.1",
        "ready v99.5.1",
    ] {
        assert_eq!(check(invalid).status.as_deref(), Some(FAILED));
        assert!(check(invalid).latest.is_none());
    }
    assert_eq!(
        check("available v99.5.1").latest.as_deref(),
        Some("v99.5.1")
    );
}
#[test]
fn update_retry_never_keeps_a_stale_release_link() {
    for error in [UNREACHABLE, TIMEOUT, LIMITED, SERVICE, FAILED] {
        let mut state = finish(Ok("available v99.5.1".into()), false, false);
        assert!(state.begin());
        assert!(!state.begin());
        assert!(state.latest.is_none());
        state = finish(Err(error), false, false);
        assert!(state.latest.is_none());
        assert_eq!(state.status.as_deref(), Some(error));
        assert!(!state.about_text().contains("99.5.1"));
        assert!(state.begin());
        state = finish(Ok("current".into()), false, false);
        assert_eq!(state.status.as_deref(), Some("已是最新版本"));
    }
}
#[test]
fn release_response() {
    assert!(version("v1.1.0") > version("1.0.0"));
    assert!(version("1.1.0.4").is_none());
}
#[test]
fn numeric_version() {
    assert!(version("v0.10.0") > version("0.7.0"));
    assert!(version("v0.9.0-beta").is_none());
}
