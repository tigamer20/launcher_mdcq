//! Everything needed to install and start Minecraft: versions, libraries, assets, Java and launch.
//! Port of src/main/minecraft.js.
mod install;
mod java;
mod launch;
mod neoforge;
mod version;

// The public API used by main / the interface (not all of it is wired yet).
#[allow(unused_imports)]
pub use install::{install, Installed};
#[allow(unused_imports)]
pub use java::{install_java, java_platform};
#[allow(unused_imports)]
pub use launch::{build_args, flatten_args, launch, Account, Game, LaunchOptions, Server};
#[allow(unused_imports)]
pub use neoforge::install_neoforge;
#[allow(unused_imports)]
pub use version::{library_files, load_version, maven_path, merge_inherited, os_name, os_release, read_version_json, resolve_libraries, rules_allow, LibFile};

use crate::events::{OnStatus, Status, Step};
use crate::progress::Tracker;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const VERSION_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const JAVA_MANIFEST: &str =
    "https://launchermeta.mojang.com/v1/products/java-runtime/2ec0cc96c44e5a76b9c8b7c39df7210883d12871/all.json";
pub const ASSETS_URL: &str = "https://resources.download.minecraft.net/";
pub const LIBRARIES_URL: &str = "https://libraries.minecraft.net/";
pub const NEOFORGE_MAVEN: &str = "https://maven.neoforged.net/releases/net/neoforged/neoforge/";

#[cfg(windows)]
pub const CP_SEPARATOR: &str = ";";
#[cfg(not(windows))]
pub const CP_SEPARATOR: &str = ":";

/// base + "a/b/c.jar", one component at a time so Windows gets backslashes like Node's path.join.
pub(crate) fn join_rel(base: &Path, rel: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    for part in rel.split('/').filter(|s| !s.is_empty()) {
        p.push(part);
    }
    p
}

/// A download_all progress callback that reports Status::download(step, text, ...) (JS progressTracker).
pub(crate) fn tracker<'a>(step: Step, text: &'a str, on_status: OnStatus<'a>) -> impl Fn(u64, u64, usize, usize) + Sync + 'a {
    let t = Mutex::new(Tracker::new());
    move |done, total, files_done, files_total| {
        let p = t.lock().unwrap_or_else(|e| e.into_inner()).update(done, total, files_done, files_total);
        on_status(Status::download(step, text, &p));
    }
}

/// Hide the console window of child processes on Windows.
pub(crate) fn hide_console(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// Writes an executable shell script for the tests, and waits until it can run: another test thread that
/// forks at the same time can briefly hold the write handle ("Text file busy").
#[cfg(all(test, unix))]
pub(crate) fn test_script(path: &Path, content: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, content).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    for _ in 0..100 {
        let probe = std::process::Command::new(path).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
        match probe {
            Err(e) if e.raw_os_error() == Some(26) => std::thread::sleep(std::time::Duration::from_millis(10)),
            _ => return,
        }
    }
}

/// A local HTTP server for the tests: path -> (status, body). Answers until the test process ends.
#[cfg(test)]
pub(crate) fn fake_server(routes: Vec<(&str, u16, Vec<u8>)>) -> String {
    use std::io::{BufRead, BufReader, Write};
    let routes: std::collections::HashMap<String, (u16, Vec<u8>)> = routes.into_iter().map(|(p, s, b)| (p.to_string(), (s, b))).collect();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            if r.read_line(&mut line).is_err() {
                continue;
            }
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).map_or(true, |n| n <= 2) {
                    break;
                }
            }
            let path = line.split(' ').nth(1).unwrap_or("").to_string();
            let (status, body) = routes.get(&path).cloned().unwrap_or((404, b"not found".to_vec()));
            let _ = write!(s, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(&body);
        }
    });
    base
}
