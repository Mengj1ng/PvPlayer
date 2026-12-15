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
    let script = p.with_file_name("PvIntegration.ps1");
    if !script.exists() {
        return "请使用完整发布包".into();
    }
    if std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-File"])
        .arg(script)
        .arg("Manage")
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
use std::os::windows::ffi::OsStrExt;
#[repr(C)]
struct Transfer {
    tag: usize,
    len: u32,
    payload: *const u16,
}
const MAGIC: usize = 0x50565037;
pub fn reuse(paths: &[PathBuf], mode: usize) -> bool {
    unsafe {
        let w = FindWindowW(wide("PvPlayer.Main.1").as_ptr(), std::ptr::null());
        if w.is_null() {
            return false;
        }
        if paths.is_empty() {
            return IsWindowVisible(w) == 0 && SendMessageW(w, lifecycle::RESTORE, 0, 0) == 1;
        }
        if mode == 0 && IsWindowVisible(w) != 0 {
            return false;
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
    if l == 0 || mode == 0 && app.life.idle.is_none() {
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
    app.wake_window();
    if mode == 2 && app.session.ready {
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
pub fn updates() -> Option<String> {
    let exe = PathBuf::from(std::env::var_os("SystemRoot")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let release=std::process::Command::new(exe).args(["-NoProfile","-NonInteractive","-Command","(Invoke-RestMethod -TimeoutSec 8 -Uri https://api.github.com/repos/Mengj1ng/PvPlayer/releases/latest).tag_name"])
        .creation_flags(0x08000000)
        .output()
        .ok()?;
    if !release.status.success() {
        return None;
    }
    let name = String::from_utf8(release.stdout).ok()?;
    (version(&name)? > version(env!("CARGO_PKG_VERSION"))?)
        .then(|| format!("可更新至 {} · 在基本设置中查看", name.trim()))
}
#[test]
fn numeric_version() {
    assert!(version("v0.10.0") > version("0.7.0"));
    assert!(version("v0.9.0-beta").is_none());
}
