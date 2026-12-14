#![windows_subsystem = "windows"]
use std::{
    env, fs,
    io::{self, Write},
    os::windows::process::CommandExt,
    process::Command,
};
const ZIP: &[u8] = include_bytes!(env!("PV_ARCHIVE"));
#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(owner: usize, text: *const u16, title: *const u16, flags: u32) -> i32;
}
fn prompt(s: &str, flags: u32) -> i32 {
    let body = s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let title = "PvPlayer".encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe { MessageBoxW(0, body.as_ptr(), title.as_ptr(), flags) }
}
fn install(verify: bool) -> io::Result<()> {
    let path = env::temp_dir().join(format!(
        "PvPlayer-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir(&path)?;
    let archive = path.join("PvPlayer.zip");
    let script = path.join("Install.ps1");
    let result = (|| {
        fs::File::create_new(&archive)?.write_all(ZIP)?;
        fs::File::create_new(&script)?.write_all(include_bytes!("Install.ps1"))?;
        let mut cmd = Command::new(
            std::path::PathBuf::from(env::var_os("SystemRoot").unwrap())
                .join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
        );
        cmd.creation_flags(0x08000000)
            .args(["-NoProfile", "-NonInteractive", "-File"])
            .arg(&script);
        if verify {
            cmd.arg("-VerifyOnly");
        }
        if !cmd.status()?.success() {
            return Err(io::Error::other(
                "安装失败。请关闭播放器，检查目录权限或使用便携版。",
            ));
        }
        Ok(())
    })();
    for file in [script, archive] {
        let _ = fs::remove_file(file);
    }
    let _ = fs::remove_dir(path);
    result
}
fn main() {
    let verify = env::args_os().nth(1).is_some_and(|v| v == "--verify");
    if !verify
        && prompt(
            "安装到当前用户的 AppData\\Local\\Programs\\PvPlayer，更新程序文件、桌面和开始菜单快捷方式？个人设置与默认应用保持不变。",
            0x124,
        ) != 6
    {
        return;
    }
    if let Err(e) = install(verify) {
        if !verify {
            prompt(&e.to_string(), 16);
        }
        std::process::exit(1);
    }
    if !verify {
        prompt(
            "已安装。请从桌面打开 PvPlayer，在 F5 → 文件关联 中选择格式。",
            64,
        );
    }
}
