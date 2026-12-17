//! Manual Windows integration probe. Only runs the helper's read-only "check".
//! A private .NET config on a temporary copy simulates two network faults.
use std::{
    fs,
    net::TcpListener,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

fn check(exe: &Path, version: &str, scenario: &str, expected: i32) -> String {
    let start = Instant::now();
    let mut child = Command::new(exe)
        .args(["check", version])
        .stdout(Stdio::piped())
        .spawn()
        .expect("Cannot run the staged PvIntegration helper");
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(15) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{scenario} did not return before its deadline");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let result = child.wait_with_output().unwrap();
    let elapsed = start.elapsed();
    let response = String::from_utf8(result.stdout).unwrap().trim().to_owned();
    println!(
        "{scenario} {version} exit={:?} time_ms={} {response}",
        result.status.code(),
        elapsed.as_millis()
    );
    assert_eq!(result.status.code(), Some(expected));
    assert!(elapsed < Duration::from_secs(15));
    if expected != 0 {
        assert!(response.is_empty());
    }
    response
}

fn main() -> std::io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let package = fs::canonicalize(args.next().expect("Pass a PvPlayer-x64 directory"))?;
    let online = matches!(args.next().as_deref(), Some(v) if v == "--online");
    let current = env!("CARGO_PKG_VERSION");
    let helper = package.join("PvIntegration.exe");
    let start = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let folder = std::env::temp_dir().join(format!("pv-update-probe-{}", start.as_nanos()));
    fs::create_dir(&folder)?;
    let exe = folder.join("PvIntegration.exe");
    let config = exe.with_extension("exe.config");
    fs::copy(&helper, &exe)?;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    fs::write(
        &config,
        format!(
            r#"<configuration><system.net><defaultProxy enabled="true">
            <proxy usesystemdefault="false" proxyaddress="http://{}" bypassonlocal="false"/>
            </defaultProxy></system.net></configuration>"#,
            listener.local_addr()?
        ),
    )?;
    // Accept no requests and never proxy any traffic. First the proxy stalls,
    // then it is absent. Both tests must exercise the actual error responses.
    check(&exe, current, "stalled", 3);
    listener.set_nonblocking(true)?;
    let (socket, _) = listener.accept()?;
    drop(socket);
    drop(listener);
    check(&exe, current, "unreachable", 2);
    fs::remove_file(config)?;
    if online {
        let response = check(&exe, current, "reconnected", 0);
        assert!(response == "current" || response.starts_with("available v"));
        let older = check(&helper, "1.0.0", "older", 0);
        assert!(older.starts_with("available v"));
        let same = check(&helper, older.trim_start_matches("available v"), "same", 0);
        assert_eq!(same, "current");
    }
    fs::remove_file(exe)?;
    fs::remove_dir(folder)?;
    Ok(())
}
