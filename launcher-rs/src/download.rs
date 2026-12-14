//! Small download engine: 8 parallel downloads, SHA-1 checks, 3 tries, `.part` files, pause/cancel.
use crate::control;
use crate::http::{self, Result};
use sha1::{Digest, Sha1};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::Mutex;

const PARALLEL: usize = 8;
const RETRIES: u32 = 3;

#[derive(Clone, Debug)]
pub struct Task {
    pub url: String,
    pub dest: PathBuf,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    pub executable: bool,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash_file<D: Digest>(file: &Path) -> std::io::Result<String> {
    let mut f = fs::File::open(file)?;
    let mut h = D::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

pub fn sha1_file(file: &Path) -> std::io::Result<String> {
    hash_file::<Sha1>(file)
}

pub fn sha256_file(file: &Path) -> std::io::Result<String> {
    hash_file::<sha2::Sha256>(file)
}

/// True when the file exists and matches the expected size/hash (when known).
pub fn is_valid(file: &Path, sha1: Option<&str>, size: Option<u64>) -> bool {
    let Ok(meta) = fs::metadata(file) else { return false };
    if size.is_some_and(|s| s != meta.len()) {
        return false;
    }
    match sha1 {
        Some(expected) => sha1_file(file).is_ok_and(|h| h.eq_ignore_ascii_case(expected)),
        None => true,
    }
}

fn part_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

/// Downloads one file; on_bytes gets +n per chunk and -received when a try fails.
pub fn download_one(task: &Task, on_bytes: &(dyn Fn(i64) + Sync)) -> Result<()> {
    if let Some(dir) = task.dest.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = part_path(&task.dest);
    let mut last_error = String::new();
    let mut attempt = 1;
    while attempt <= RETRIES {
        let mut received: i64 = 0;
        let mut paused_during = false;
        let result: Result<()> = (|| {
            control::checkpoint()?;
            let mut res = http::files().get(&task.url).call()?;
            let status = res.status().as_u16();
            if !(200..300).contains(&status) {
                return Err(format!("HTTP {status}").into());
            }
            let mut reader = res.body_mut().as_reader();
            let mut out = fs::File::create(&tmp)?;
            let mut hash = Sha1::new();
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let n = reader.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hash.update(&buf[..n]);
                out.write_all(&buf[..n])?;
                received += n as i64;
                on_bytes(n as i64);
                // Waits here while the installation is paused (Pause button).
                if control::checkpoint()? {
                    paused_during = true;
                }
            }
            out.flush()?;
            drop(out);
            if let Some(expected) = &task.sha1 {
                if !hex(&hash.finalize()).eq_ignore_ascii_case(expected) {
                    return Err("somme SHA-1 invalide".into());
                }
            }
            fs::rename(&tmp, &task.dest)?;
            #[cfg(unix)]
            if task.executable {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&task.dest, fs::Permissions::from_mode(0o755))?;
            }
            Ok(())
        })();
        match result {
            Ok(()) => return Ok(()),
            Err(err) => {
                on_bytes(-received); // roll back progress for the failed try
                if control::is_cancelled() {
                    let _ = fs::remove_file(&tmp);
                    return Err(Box::new(control::Cancelled));
                }
                // A long pause can make the server close the connection: that try doesn't count.
                if !paused_during {
                    attempt += 1;
                }
                last_error = err.to_string();
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(format!("Échec du téléchargement de {} ({last_error})", task.url).into())
}

/// (done, total, files_done, files_total)
pub type OnProgress<'a> = &'a (dyn Fn(u64, u64, usize, usize) + Sync);

/// Downloads every task that is missing or outdated. Returns how many files were downloaded.
pub fn download_all(tasks: &[Task], on_progress: OnProgress) -> Result<usize> {
    let mut needed = Vec::new();
    for task in tasks {
        control::checkpoint()?;
        if !is_valid(&task.dest, task.sha1.as_deref(), task.size) {
            needed.push(task.clone());
        }
    }
    if needed.is_empty() {
        return Ok(0);
    }
    let total: u64 = needed.iter().map(|t| t.size.unwrap_or(0)).sum();
    let count = needed.len();
    let done = AtomicI64::new(0);
    let files_done = AtomicUsize::new(0);
    let report = |n: i64| {
        let d = (done.fetch_add(n, Ordering::SeqCst) + n).max(0) as u64;
        on_progress(d, total.max(d), files_done.load(Ordering::SeqCst), count);
    };
    let queue = Mutex::new(needed.into_iter());
    let first_error: Mutex<Option<http::Error>> = Mutex::new(None);
    std::thread::scope(|s| {
        for _ in 0..PARALLEL.min(count) {
            s.spawn(|| loop {
                if first_error.lock().unwrap().is_some() || control::checkpoint().is_err() {
                    break;
                }
                let Some(task) = queue.lock().unwrap().next() else { break };
                match download_one(&task, &report) {
                    Ok(()) => {
                        files_done.fetch_add(1, Ordering::SeqCst);
                        report(0);
                    }
                    Err(e) => {
                        let mut slot = first_error.lock().unwrap();
                        if slot.is_none() {
                            *slot = Some(e);
                        }
                        break;
                    }
                }
            });
        }
    });
    if control::is_cancelled() {
        return Err(Box::new(control::Cancelled));
    }
    match first_error.into_inner().unwrap() {
        Some(e) => Err(e),
        None => Ok(count),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore] // needs the network: cargo test -- --ignored
    fn real_download() {
        let dir = std::env::temp_dir().join("atm-dl-test");
        let _ = fs::remove_dir_all(&dir);
        let task = Task {
            url: "https://raw.githubusercontent.com/tigamer20/launcher_mdcq/main/package.json".into(),
            dest: dir.join("manifest.json"),
            sha1: None,
            size: None,
            executable: false,
        };
        control::begin();
        let n = download_all(&[task.clone()], &|d, t, f, ft| eprintln!("{d}/{t} {f}/{ft}")).unwrap();
        control::end();
        assert_eq!(n, 1);
        assert!(fs::metadata(&task.dest).unwrap().len() > 100);
    }
}
