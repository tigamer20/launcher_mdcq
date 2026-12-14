//! NeoForge: installed with the official NeoForge installer, run in the background (like the official launcher).
use super::version::str_of;
use super::{hide_console, install_java, load_version, tracker, NEOFORGE_MAVEN};
use crate::control;
use crate::download::{download_all, Task};
use crate::events::{OnStatus, Status, Step};
use crate::http::{self, Result};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

const INSTALLING: &str = "Installation de NeoForge (1 à 3 minutes)...";

/// Makes sure NeoForge `neoforge_version` (for Minecraft `minecraft_version`) is installed in root.
/// Returns the version id to start, e.g. "neoforge-21.1.211". Reports steps Java then Neoforge.
pub fn install_neoforge(root: &Path, minecraft_version: &str, neoforge_version: &str, on_status: OnStatus) -> Result<String> {
    let id = format!("neoforge-{neoforge_version}");
    let version_file = root.join("versions").join(&id).join(format!("{id}.json"));
    if version_file.exists() {
        return Ok(id);
    }

    // 1. Java (the installer is a Java program) for this Minecraft version
    let text = "Installation de Java...";
    on_status(Status::new(Step::Java, text));
    let vanilla = load_version(root, minecraft_version)?;
    let component = vanilla.get("javaVersion").and_then(|j| str_of(j, "component")).unwrap_or("java-runtime-delta");
    let javaw = install_java(root, component, &tracker(Step::Java, text, on_status))?;
    let java = console_java(&javaw);

    // 2. The official installer from NeoForge's maven, checked with its SHA-1
    on_status(Status::new(Step::Neoforge, "Téléchargement de NeoForge..."));
    let installer_url = format!("{NEOFORGE_MAVEN}{neoforge_version}/neoforge-{neoforge_version}-installer.jar");
    let sha1 = fetch_sha1(&format!("{installer_url}.sha1"))?;
    let installers = root.join("installers");
    let installer = installers.join(format!("neoforge-{neoforge_version}-installer.jar"));
    download_all(&[Task { url: installer_url, dest: installer.clone(), sha1, size: None, executable: false }], &|_, _, _, _| {})?;

    // The installer only works in a folder that looks like the official launcher's.
    let profiles = root.join("launcher_profiles.json");
    if !profiles.exists() {
        fs::write(&profiles, r#"{"profiles":{}}"#)?;
    }

    // 3. Run it: it downloads NeoForge's libraries and patches Minecraft (1 to 3 minutes).
    on_status(Status::new(Step::Neoforge, INSTALLING));
    let (code, output) = run_with_fallback(&java, &installer, root, on_status)?;
    fs::create_dir_all(&installers)?;
    fs::write(installers.join(format!("neoforge-{neoforge_version}.log")), &output)?;
    if code != Some(0) || !version_file.exists() {
        return Err(format!("L'installation de NeoForge a échoué (voir installers/neoforge-{neoforge_version}.log)").into());
    }
    Ok(id)
}

/// The installer's published SHA-1. A network error fails (like the JS fetch); an error status or a body that
/// isn't a SHA-1 gives None, and the installer is then downloaded without the check (like the JS).
pub(crate) fn fetch_sha1(url: &str) -> Result<Option<String>> {
    let mut res = http::api().get(url).call()?;
    if !res.status().is_success() {
        return Ok(None);
    }
    let body = res.body_mut().with_config().limit(4096).read_to_vec();
    let body = match body {
        Ok(b) => b,
        Err(ureq::Error::BodyExceedsLimit(_)) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let sha1: String = String::from_utf8_lossy(&body).trim().chars().take(40).collect();
    let valid = sha1.len() == 40 && sha1.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c));
    Ok(valid.then_some(sha1))
}

/// javaw.exe has no console output on Windows: use java.exe for the installer.
fn console_java(javaw: &Path) -> PathBuf {
    if javaw.to_string_lossy().ends_with("javaw.exe") {
        javaw.with_file_name("java.exe")
    } else {
        javaw.to_path_buf()
    }
}

/// --install-client, then --installClient for older installers. Cancelling (Annuler) kills the installer.
pub(crate) fn run_with_fallback(java: &Path, installer: &Path, root: &Path, on_status: OnStatus) -> Result<(Option<i32>, String)> {
    control::checkpoint()?;
    let mut result = run(java, installer, "--install-client", root, on_status);
    control::checkpoint()?; // cancelled while the installer ran
    let lower = result.1.to_lowercase();
    if result.0 != Some(0) && (lower.contains("not a recognized option") || lower.contains("unrecognizedoption")) {
        result = run(java, installer, "--installClient", root, on_status);
    }
    Ok(result)
}

/// Exit code (None when killed, Some(-1) when Java couldn't start) and the whole output.
fn run(java: &Path, installer: &Path, flag: &str, root: &Path, on_status: OnStatus) -> (Option<i32>, String) {
    let mut cmd = Command::new(java);
    cmd.arg("-jar").arg(installer).arg(flag).arg(root).current_dir(root);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    hide_console(&mut cmd);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return (Some(-1), e.to_string()),
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let child = control::track(child); // stopped by Annuler
    let output = Mutex::new(String::new());
    let pump = |mut reader: Box<dyn Read + Send>| {
        let mut buf = [0u8; 8192];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            let chunk = String::from_utf8_lossy(&buf[..n]).into_owned();
            output.lock().unwrap_or_else(|e| e.into_inner()).push_str(&chunk);
            if let Some(last) = chunk.trim().split('\n').next_back().map(str::trim).filter(|s| !s.is_empty()) {
                let mut status = Status::new(Step::Neoforge, INSTALLING);
                status.detail = Some(last.chars().take(120).collect());
                on_status(status);
            }
        }
    };
    let status = std::thread::scope(|s| {
        if let Some(out) = stdout {
            s.spawn(move || pump(Box::new(out)));
        }
        if let Some(err) = stderr {
            s.spawn(move || pump(Box::new(err)));
        }
        control::wait(&child)
    });
    let output = output.into_inner().unwrap_or_else(|e| e.into_inner());
    match status {
        Ok(st) => (st.code(), output),
        Err(e) => (Some(-1), e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn javaw_to_java() {
        assert_eq!(console_java(Path::new("r/bin/javaw.exe")), Path::new("r/bin/java.exe"));
        assert_eq!(console_java(Path::new("r/bin/java")), Path::new("r/bin/java"));
    }

    // A fake "java" that only knows the old --installClient spelling, like old installers.
    #[cfg(unix)]
    #[test]
    fn falls_back_to_old_flag() {
        let _guard = control::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("atm-neoforge-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let java = dir.join("fake-java");
        crate::minecraft::test_script(
            &java,
            "#!/bin/sh\nif [ \"$3\" = \"--installClient\" ]; then echo 'Downloading libraries'; echo 'Successfully installed'; exit 0; fi\necho \"$3 is not a recognized option\" >&2; exit 1\n",
        );
        let details = Mutex::new(Vec::new());
        let on_status = |s: Status| {
            if let Some(d) = s.detail {
                details.lock().unwrap().push(d);
            }
        };
        let (code, output) = run_with_fallback(&java, Path::new("installer.jar"), &dir, &on_status).unwrap();
        assert_eq!(code, Some(0), "{output}");
        assert!(output.contains("Successfully installed"));
        assert_eq!(details.lock().unwrap().last().map(String::as_str), Some("Successfully installed"));
        let (code, output) = run(&dir.join("missing-java"), Path::new("x.jar"), "--install-client", &dir, &on_status);
        assert_eq!(code, Some(-1));
        assert!(!output.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn installer_sha1() {
        let good = "0123456789abcdef0123456789abcdef01234567";
        let base = crate::minecraft::fake_server(vec![
            ("/good.sha1", 200, format!("{good}  neoforge-installer.jar\n").into_bytes()),
            ("/html.sha1", 200, b"<html>maintenance</html>".to_vec()),
            ("/upper.sha1", 200, good.to_uppercase().into_bytes()),
            ("/huge.sha1", 200, vec![b'a'; 10_000]),
        ]);
        assert_eq!(fetch_sha1(&format!("{base}/good.sha1")).unwrap().as_deref(), Some(good));
        // Error status or not a SHA-1: downloaded without the check (like the JS).
        assert_eq!(fetch_sha1(&format!("{base}/missing.sha1")).unwrap(), None);
        assert_eq!(fetch_sha1(&format!("{base}/html.sha1")).unwrap(), None);
        assert_eq!(fetch_sha1(&format!("{base}/upper.sha1")).unwrap(), None);
        assert_eq!(fetch_sha1(&format!("{base}/huge.sha1")).unwrap(), None);
        // Network error: the install stops (like the JS fetch).
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        assert!(fetch_sha1(&format!("http://127.0.0.1:{port}/x.sha1")).is_err());
    }

    // Annuler while the installer runs kills it, and the install fails with "Installation annulée."
    #[cfg(unix)]
    #[test]
    fn cancel_kills_installer() {
        let _guard = control::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("atm-neoforge-cancel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let slow = dir.join("slow-java");
        crate::minecraft::test_script(&slow, "#!/bin/sh\n[ \"$1\" = -jar ] || exit 0\necho 'Downloading libraries'\nexec sleep 30\n");
        let quick = dir.join("quick-java");
        crate::minecraft::test_script(&quick, "#!/bin/sh\necho done\n");

        control::begin();
        let started = std::time::Instant::now();
        let (tx, rx) = std::sync::mpsc::channel();
        let java = slow.clone();
        let root = dir.clone();
        std::thread::spawn(move || {
            let r = run_with_fallback(&java, Path::new("installer.jar"), &root, &|_| {});
            let _ = tx.send(r.map_err(|e| e.to_string()));
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        control::cancel();
        let result = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("the installer was not stopped");
        assert_eq!(result.unwrap_err(), control::CANCELLED);
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        control::end();

        // Annuler at the moment the installer exits must not hang (lock order between cancel() and wait()).
        for i in 0..20u64 {
            control::begin();
            let (tx, rx) = std::sync::mpsc::channel();
            let java = quick.clone();
            let root = dir.clone();
            std::thread::spawn(move || {
                let _ = tx.send(run_with_fallback(&java, Path::new("installer.jar"), &root, &|_| {}).is_ok());
            });
            let canceller = std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(i % 5 * 10));
                for _ in 0..200 {
                    control::cancel();
                    std::thread::sleep(std::time::Duration::from_micros(500));
                }
            });
            rx.recv_timeout(std::time::Duration::from_secs(10)).expect("deadlock between Annuler and the installer");
            canceller.join().unwrap();
            control::end();
        }
        control::begin(); // end() keeps "cancelled": leave a clean state for the other tests
        control::end();
        let _ = fs::remove_dir_all(&dir);
    }
}
