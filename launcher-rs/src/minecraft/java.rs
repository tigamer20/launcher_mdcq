//! Java runtime (downloaded from Mojang, same as the official launcher).
use super::{join_rel, JAVA_MANIFEST};
use crate::download::{download_all, OnProgress, Task};
use crate::http::{self, Result};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// Mojang's name for this platform in the Java runtime list (None: no official build, use the PC's Java).
pub fn java_platform() -> Option<&'static str> {
    let os = if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        return None;
    };
    let arch = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "x86") {
        "ia32"
    } else if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        return None;
    };
    match (os, arch) {
        ("win32", "x64") => Some("windows-x64"),
        ("win32", "ia32") => Some("windows-x86"),
        ("win32", "arm64") => Some("windows-arm64"),
        ("darwin", "x64") => Some("mac-os"),
        ("darwin", "arm64") => Some("mac-os-arm64"),
        ("linux", "x64") => Some("linux"),
        ("linux", "ia32") => Some("linux-i386"),
        _ => None,
    }
}

/// Downloads the Java `component` (e.g. "java-runtime-delta") into ROOT/runtime/<component>.
/// Returns the java executable (javaw.exe on Windows), or "java" when Mojang has no build for this system.
pub fn install_java(root: &Path, component: &str, on_progress: OnProgress) -> Result<PathBuf> {
    install_java_from(root, component, on_progress, JAVA_MANIFEST)
}

pub(crate) fn install_java_from(root: &Path, component: &str, on_progress: OnProgress, java_manifest: &str) -> Result<PathBuf> {
    let all: Value = http::get_json(java_manifest)?;
    let entry = java_platform().and_then(|p| all.get(p)).and_then(|p| p.get(component)).and_then(|c| c.get(0));
    let Some(manifest_url) = entry.and_then(|e| e.get("manifest")).and_then(|m| m.get("url")).and_then(Value::as_str) else {
        return Ok(PathBuf::from("java")); // no official build for this system: use the Java installed on the PC
    };

    let dir = root.join("runtime").join(component);
    let manifest: Value = http::get_json(manifest_url)?;
    let (tasks, links) = runtime_files(&manifest, &dir);
    download_all(&tasks, on_progress)?;
    for (dest, target) in links {
        if fs::symlink_metadata(&dest).is_ok() {
            continue;
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        // Links only appear in the Linux / macOS runtimes.
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &dest)?;
        #[cfg(not(unix))]
        let _ = target;
    }

    if cfg!(windows) {
        return Ok(dir.join("bin").join("javaw.exe"));
    }
    let mac_java = dir.join("jre.bundle").join("Contents").join("Home").join("bin").join("java");
    Ok(if mac_java.exists() { mac_java } else { dir.join("bin").join("java") })
}

/// Files to download (raw, not lzma) and symbolic links (dest, target) from a runtime manifest.
pub(crate) fn runtime_files(manifest: &Value, dir: &Path) -> (Vec<Task>, Vec<(PathBuf, String)>) {
    let mut tasks = Vec::new();
    let mut links = Vec::new();
    for (name, info) in manifest.get("files").and_then(Value::as_object).into_iter().flatten() {
        let dest = join_rel(dir, name);
        match info.get("type").and_then(Value::as_str) {
            Some("file") => {
                let Some(raw) = info.get("downloads").and_then(|d| d.get("raw")) else { continue };
                let Some(url) = raw.get("url").and_then(Value::as_str) else { continue };
                tasks.push(Task {
                    url: url.to_string(),
                    dest,
                    sha1: raw.get("sha1").and_then(Value::as_str).map(String::from),
                    size: raw.get("size").and_then(Value::as_u64),
                    executable: info.get("executable").and_then(Value::as_bool).unwrap_or(false),
                });
            }
            Some("link") => {
                if let Some(target) = info.get("target").and_then(Value::as_str) {
                    links.push((dest, target.to_string()));
                }
            }
            _ => {}
        }
    }
    (tasks, links)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn manifest_files() {
        let m = json!({ "files": {
            "bin": { "type": "directory" },
            "bin/java": { "type": "file", "executable": true, "downloads": {
                "lzma": { "url": "https://x/java.lzma" }, "raw": { "url": "https://x/java", "sha1": "ab", "size": 12 } } },
            "lib/libjli.so": { "type": "link", "target": "../jli/libjli.so" }
        }});
        let (tasks, links) = runtime_files(&m, Path::new("/r"));
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].url, "https://x/java");
        assert!(tasks[0].executable);
        assert_eq!(tasks[0].size, Some(12));
        assert_eq!(tasks[0].dest, Path::new("/r").join("bin").join("java"));
        assert_eq!(links, vec![(Path::new("/r").join("lib").join("libjli.so"), "../jli/libjli.so".to_string())]);
    }

    #[test]
    fn platform() {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        assert_eq!(java_platform(), Some("linux"));
        #[cfg(all(windows, target_arch = "x86_64"))]
        assert_eq!(java_platform(), Some("windows-x64"));
    }
}
