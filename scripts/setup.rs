#![windows_subsystem = "windows"]
// The ZIP payload follows the executable. Start the UI before reading the archive.
use std::{
    env, fs,
    io::{self, Write},
    os::windows::process::CommandExt,
    process::Command,
};
fn run() -> io::Result<()> {
    let exe = env::current_exe()?;
    let verify = env::args_os().nth(1).is_some_and(|v| v == "--verify");
    let dir = env::temp_dir().join(format!(
        "PvPlayer-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir(&dir)?;
    let script = dir.join("Install.ps1");
    let mut file = fs::File::create_new(&script)?;
    file.write_all(include_bytes!(env!("PV_INSTALL_SCRIPT")))?;
    drop(file);
    let mut cmd = Command::new(
        std::path::PathBuf::from(env::var_os("SystemRoot").unwrap())
            .join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
    );
    cmd.creation_flags(0x08000000)
        .args([
            "-NoProfile",
            "-STA",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script);
    if cfg!(uninstall) {
        cmd.arg("-Remove")
            .arg("-Root")
            .arg(exe.parent().unwrap())
            .spawn()?;
        return Ok(());
    }
    cmd.arg("-Payload").arg(exe);
    if verify {
        cmd.arg("-VerifyOnly");
    }
    let status = cmd.status();
    let _ = fs::remove_file(script);
    let _ = fs::remove_dir(dir);
    if !status?.success() {
        return Err(io::Error::other("Setup failed"));
    }
    Ok(())
}
fn main() {
    if run().is_err() {
        std::process::exit(1);
    }
}
