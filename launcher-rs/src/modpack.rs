//! Installs and updates the season's modpack in the game folder (port of src/main/modpack.js).
//!
//! The modpack is published from the server's Mac (paper-agent, "Publier le modpack" on the admin website) or the
//! admin website's editor as GitHub release assets, described by a pack::ModpackManifest. Only files whose SHA-1
//! changed are downloaded, so updates are quick.
use crate::download::{self, Task};
use crate::events::{OnStatus, Status, Step};
use crate::http::{self, Result};
use crate::pack::ModpackManifest;
use crate::progress::Tracker;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

fn state_file(game_dir: &Path) -> PathBuf {
    game_dir.join(".launcher").join("modpack.json")
}

/// Resolves `relative` inside `root`, or None when it would escape it (like `path.resolve` + startsWith in the JS:
/// "..", absolute paths, drive letters and the root itself are refused). Both / and \ separate folders, because
/// on Windows they both do.
pub(crate) fn join_inside(root: &Path, relative: &str) -> Option<PathBuf> {
    if relative.starts_with('/') || relative.starts_with('\\') {
        return None;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in relative.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            // "C:", "file:stream", or anything Rust doesn't see as a plain name (Windows prefixes)
            p if p.contains(':') && cfg!(windows) => return None,
            p if !matches!(Path::new(p).components().next(), Some(Component::Normal(_))) => return None,
            p => parts.push(p),
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut target = root.to_path_buf();
    target.extend(parts);
    Some(target)
}

/// Refuses paths that would escape the game folder (e.g. "../../something").
pub fn safe_join(root: &Path, relative: &str) -> Result<PathBuf> {
    join_inside(root, relative).ok_or_else(|| format!("Chemin refusé dans le modpack: {relative}").into())
}

/// `relative === p || relative.startsWith(p + '/')` for one of the patterns.
fn matches(relative: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|p| {
        let dir = if p.ends_with('/') { p.clone() } else { format!("{p}/") };
        relative == p || relative.starts_with(&dir)
    })
}

/// What's installed in a game folder (.launcher/modpack.json).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct InstalledState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minecraft: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub neoforge: Option<String>,
    pub bundle_sha1: Option<String>,
}

/// None until the modpack has been installed once in this folder (the button says INSTALLER, then JOUER).
pub fn installed_state(game_dir: &Path) -> Option<InstalledState> {
    let text = fs::read_to_string(state_file(game_dir)).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_state(game_dir: &Path, state: &InstalledState) -> Result<()> {
    fs::write(state_file(game_dir), serde_json::to_vec(state)?)?;
    Ok(())
}

pub fn fetch_modpack_manifest(url: &str) -> Result<ModpackManifest> {
    http::get_json(url)
}

/// Every file (not folder) under `dir`, recursively; nothing when it doesn't exist. Symlinks count as files.
pub(crate) fn list_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            out.extend(list_files(&entry.path())?);
        } else {
            out.push(entry.path());
        }
    }
    Ok(out)
}

/// `path.relative(base, full)` with / separators.
fn relative_slash(base: &Path, full: &Path) -> String {
    let rel = full.strip_prefix(base).unwrap_or(full);
    rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// Downloads with the French progress line of the install panel.
fn download_with_status(tasks: &[Task], step: Step, text: &str, on_status: OnStatus) -> Result<usize> {
    let tracker = Mutex::new(Tracker::new());
    download::download_all(tasks, &|done, total, files_done, files_total| {
        let p = tracker.lock().unwrap_or_else(|e| e.into_inner()).update(done, total, files_done, files_total);
        on_status(Status::download(step, text, &p));
    })
}

/// Copies the bundle's files into the game folder, except the player's own settings that already exist.
fn apply_bundle(temp: &Path, game_dir: &Path, keep_player_changes: &[String]) -> Result<()> {
    for full in list_files(temp)? {
        let relative = relative_slash(temp, &full);
        let dest = safe_join(game_dir, &relative)?;
        if matches(&relative, keep_player_changes) && dest.exists() {
            continue; // the player's own settings
        }
        if let Some(dir) = dest.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::copy(&full, &dest)?;
    }
    Ok(())
}

/// Removes the files of `sync_dirs` the modpack no longer has. Returns how many were removed.
fn remove_extra_files(game_dir: &Path, sync_dirs: &[String], expected: &HashSet<&str>) -> Result<usize> {
    let mut removed = 0;
    for dir in sync_dirs {
        for full in list_files(&safe_join(game_dir, dir)?)? {
            if !expected.contains(relative_slash(game_dir, &full).as_str()) {
                fs::remove_file(&full)?;
                removed += 1;
            }
        }
    }
    Ok(removed)
}

/// Brings the game folder to `manifest`'s version. Progress goes to on_status with Step::Modpack.
pub fn sync_modpack(game_dir: &Path, manifest: &ModpackManifest, on_status: OnStatus) -> Result<()> {
    let status = |text: &str| on_status(Status::new(Step::Modpack, text));
    fs::create_dir_all(game_dir.join(".launcher"))?;

    // 1. Mods and big files: download only what's missing or changed.
    status("Vérification des mods...");
    let tasks = manifest
        .files
        .iter()
        .map(|f| Ok(Task { url: f.url.clone(), dest: safe_join(game_dir, &f.path)?, sha1: f.sha1.clone(), size: f.size, executable: false }))
        .collect::<Result<Vec<_>>>()?;
    download_with_status(&tasks, Step::Modpack, "Téléchargement du modpack...", on_status)?;

    // 2. Small files (configs, scripts...): one zip, re-applied only when it changed.
    let previous = installed_state(game_dir);
    let bundle = manifest.bundle.as_ref();
    if let Some(bundle) = bundle {
        let changed = previous.as_ref().and_then(|p| p.bundle_sha1.as_deref()) != bundle.sha1.as_deref();
        let mut missing = false;
        for f in &bundle.files {
            if !safe_join(game_dir, f)?.exists() {
                missing = true;
                break;
            }
        }
        if changed || missing {
            let text = "Téléchargement des configurations...";
            status(text);
            let zip = game_dir.join(".launcher").join("bundle.zip");
            let task = Task { url: bundle.url.clone(), dest: zip.clone(), sha1: bundle.sha1.clone(), size: bundle.size, executable: false };
            download_with_status(&[task], Step::Modpack, text, on_status)?;
            status("Installation des configurations...");
            let temp = game_dir.join(".launcher").join("bundle");
            remove_dir_if_exists(&temp)?;
            crate::unzip::extract(&zip, &temp, &|_| true)?;
            apply_bundle(&temp, game_dir, &manifest.keep_player_changes)?;
            remove_dir_if_exists(&temp)?;
            remove_file_if_exists(&zip)?;
        }
    }

    // 3. Remove mods the server no longer uses (only in syncDirs, e.g. "mods").
    let mut expected: HashSet<&str> = manifest.files.iter().map(|f| f.path.as_str()).collect();
    if let Some(bundle) = bundle {
        expected.extend(bundle.files.iter().map(String::as_str));
    }
    let default_dirs = ["mods".to_string()];
    let sync_dirs = manifest.sync_dirs.as_deref().unwrap_or(&default_dirs);
    remove_extra_files(game_dir, sync_dirs, &expected)?;

    write_state(
        game_dir,
        &InstalledState {
            version: manifest.version.clone(),
            minecraft: manifest.minecraft.clone(),
            neoforge: manifest.neoforge.clone(),
            bundle_sha1: bundle.and_then(|b| b.sha1.clone()),
        },
    )
}

fn remove_dir_if_exists(dir: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn remove_file_if_exists(file: &Path) -> std::io::Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Settings > "Supprimer le modpack installé" (main.js 'delete-modpack')
// ---------------------------------------------------------------------------

/// The player's worlds, screenshots, settings and maps, kept when keep_personal is on.
pub const PERSONAL: [&str; 12] = [
    "saves",
    "screenshots",
    "schematics",
    "options.txt",
    "optionsof.txt",
    "optionsshaders.txt",
    "servers.dat",
    "journeymap",
    "XaeroWaypoints",
    "XaeroWorldMap",
    "shaderpacks",
    "resourcepacks",
];

/// Message when the game or an installation is running (the caller checks that before calling delete_modpack).
pub const DELETE_WHILE_PLAYING: &str = "Attends la fin de l'installation ou ferme le jeu avant de supprimer le modpack.";

/// rmSync(..., { recursive, force, maxRetries: 3 }): files can stay locked a moment on Windows.
fn remove_entry(path: &Path) -> std::io::Result<()> {
    let mut attempt = 0;
    loop {
        let meta = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        let result = if meta.is_dir() {
            fs::remove_dir_all(path)
        } else {
            // a symlink to a folder is removed with remove_dir on Windows
            fs::remove_file(path).or_else(|e| fs::remove_dir(path).map_err(|_| e))
        };
        match result {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) if attempt >= 3 => return Err(e),
            Err(_) => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(100 * attempt));
            }
        }
    }
}

/// Empties a season's game folder (paths::instance_dir), so the button becomes INSTALLER. Java, Minecraft and
/// NeoForge (shared by every season) stay, so installing again is quicker. Returns how many entries were deleted.
pub fn delete_modpack(dir: &Path, keep_personal: bool) -> std::io::Result<usize> {
    if !dir.exists() {
        return Ok(0);
    }
    let mut deleted = 0;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if keep_personal && name.to_str().is_some_and(|n| PERSONAL.contains(&n)) {
            continue;
        }
        remove_entry(&entry.path())?;
        deleted += 1;
    }
    Ok(deleted)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::pack::{Bundle, ModpackFile};
    use std::io::{Read, Write};
    use std::net::TcpListener;

    pub(crate) fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("atm-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub(crate) fn sha1_hex(data: &[u8]) -> String {
        use sha1::{Digest, Sha1};
        Sha1::digest(data).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Serves `files` (path -> body) over plain HTTP on 127.0.0.1; returns the base URL ("http://127.0.0.1:port").
    pub(crate) fn fake_server(files: Vec<(String, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let files = std::sync::Arc::new(files);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let files = files.clone();
                std::thread::spawn(move || {
                    let mut req = Vec::new();
                    let mut buf = [0u8; 1024];
                    while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                        match stream.read(&mut buf) {
                            Ok(0) | Err(_) => return,
                            Ok(n) => req.extend_from_slice(&buf[..n]),
                        }
                    }
                    let text = String::from_utf8_lossy(&req);
                    let path = text.split_whitespace().nth(1).unwrap_or("/").to_string();
                    let found = files.iter().find(|(p, _)| *p == path);
                    let (head, body): (&str, &[u8]) = match found {
                        Some((_, body)) => ("200 OK", body),
                        None => ("404 Not Found", b"not found"),
                    };
                    let _ = write!(stream, "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = stream.write_all(body);
                });
            }
        });
        format!("http://{addr}")
    }

    /// A ZIP with stored (uncompressed) entries, enough for crate::unzip.
    pub(crate) fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        fn crc32(data: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &b in data {
                crc ^= b as u32;
                for _ in 0..8 {
                    crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
                }
            }
            !crc
        }
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = out.len() as u32;
            let crc = crc32(data);
            let n = name.len() as u16;
            let len = data.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&len.to_le_bytes());
            out.extend_from_slice(&n.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&len.to_le_bytes());
            central.extend_from_slice(&len.to_le_bytes());
            central.extend_from_slice(&n.to_le_bytes());
            central.extend_from_slice(&[0; 12]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let cd_offset = out.len() as u32;
        let cd_len = central.len() as u32;
        let count = entries.len() as u16;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_len.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn safe_join_refuses_escapes() {
        let root = Path::new("game");
        assert_eq!(safe_join(root, "mods/a.jar").unwrap(), root.join("mods").join("a.jar"));
        assert_eq!(safe_join(root, "./config/../mods/a.jar").unwrap(), root.join("mods").join("a.jar"));
        assert_eq!(safe_join(root, "config\\x.toml").unwrap(), root.join("config").join("x.toml"));
        for bad in ["../x", "mods/../../x", "/etc/passwd", "\\x", "", ".", "mods/..", "..\\..\\x"] {
            let err = safe_join(root, bad).unwrap_err().to_string();
            assert_eq!(err, format!("Chemin refusé dans le modpack: {bad}"));
        }
        #[cfg(windows)]
        assert!(safe_join(root, "C:\\Windows").is_err());
    }

    #[test]
    fn keep_patterns() {
        let p = vec!["options.txt".to_string(), "config/jei/".to_string(), "journeymap".to_string()];
        assert!(matches("options.txt", &p));
        assert!(matches("config/jei/a.ini", &p));
        assert!(matches("journeymap/x/y", &p));
        assert!(!matches("options.txt.bak", &p));
        assert!(!matches("journeymapx", &p));
    }

    #[test]
    fn state_roundtrip() {
        let dir = temp_dir("state");
        assert_eq!(installed_state(&dir), None);
        fs::create_dir_all(dir.join(".launcher")).unwrap();
        let state = InstalledState { version: Some("3.2".into()), minecraft: Some("1.21.1".into()), neoforge: None, bundle_sha1: None };
        write_state(&dir, &state).unwrap();
        let text = fs::read_to_string(state_file(&dir)).unwrap();
        // same JSON as the JS (undefined keys left out, bundleSha1 always written), so both launchers read it
        assert_eq!(text, r#"{"version":"3.2","minecraft":"1.21.1","bundleSha1":null}"#);
        assert_eq!(installed_state(&dir), Some(state));
        fs::write(state_file(&dir), "{broken").unwrap();
        assert_eq!(installed_state(&dir), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn removes_only_unlisted_files_in_sync_dirs() {
        let dir = temp_dir("remove");
        for f in ["mods/keep.jar", "mods/old.jar", "mods/sub/old2.jar", "mods/sub/keep2.jar", "config/extra.toml"] {
            let p = dir.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"x").unwrap();
        }
        let expected: HashSet<&str> = ["mods/keep.jar", "mods/sub/keep2.jar"].into_iter().collect();
        let removed = remove_extra_files(&dir, &["mods".to_string(), "missing".to_string()], &expected).unwrap();
        assert_eq!(removed, 2);
        assert!(dir.join("mods/keep.jar").exists());
        assert!(dir.join("mods/sub/keep2.jar").exists());
        assert!(!dir.join("mods/old.jar").exists());
        assert!(!dir.join("mods/sub/old2.jar").exists());
        assert!(dir.join("config/extra.toml").exists()); // not in syncDirs
        assert!(remove_extra_files(&dir, &["../x".to_string()], &expected).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_keeps_personal() {
        let dir = temp_dir("delete");
        for d in ["saves/world", "mods", "config", "screenshots"] {
            fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in ["options.txt", "mods/a.jar", "saves/world/level.dat", "launcher_log.txt"] {
            fs::write(dir.join(f), b"x").unwrap();
        }
        assert_eq!(delete_modpack(&dir, true).unwrap(), 3); // mods, config, launcher_log.txt
        assert!(dir.join("saves/world/level.dat").exists());
        assert!(dir.join("options.txt").exists());
        assert!(dir.join("screenshots").exists());
        assert!(!dir.join("mods").exists() && !dir.join("config").exists() && !dir.join("launcher_log.txt").exists());
        assert_eq!(delete_modpack(&dir, false).unwrap(), 3);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        assert_eq!(delete_modpack(&dir.join("nope"), true).unwrap(), 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_modpack_with_fake_server() {
        let dir = temp_dir("modpack");
        let jar = b"mod bytes".to_vec();
        let zip = stored_zip(&[("config/a.toml", b"a=1"), ("options.txt", b"server default")]);
        let base = fake_server(vec![("/a.jar".into(), jar.clone()), ("/bundle.zip".into(), zip.clone())]);
        // the player's options and a mod the pack dropped
        fs::create_dir_all(dir.join("mods")).unwrap();
        fs::write(dir.join("options.txt"), b"mine").unwrap();
        fs::write(dir.join("mods/old.jar"), b"old").unwrap();
        let manifest = ModpackManifest {
            version: Some("1.0".into()),
            minecraft: Some("1.21.1".into()),
            neoforge: Some("21.1.1".into()),
            files: vec![ModpackFile { path: "mods/a.jar".into(), url: format!("{base}/a.jar"), sha1: Some(sha1_hex(&jar)), size: Some(jar.len() as u64) }],
            bundle: Some(Bundle {
                url: format!("{base}/bundle.zip"),
                sha1: Some(sha1_hex(&zip)),
                size: Some(zip.len() as u64),
                files: vec!["config/a.toml".into(), "options.txt".into()],
            }),
            keep_player_changes: vec!["options.txt".into()],
            ..Default::default()
        };
        let texts = Mutex::new(Vec::new());
        sync_modpack(&dir, &manifest, &|s| {
            assert_eq!(s.step, Step::Modpack);
            texts.lock().unwrap().push(s.text);
        })
        .unwrap();
        assert_eq!(fs::read(dir.join("mods/a.jar")).unwrap(), jar);
        assert_eq!(fs::read(dir.join("config/a.toml")).unwrap(), b"a=1");
        assert_eq!(fs::read(dir.join("options.txt")).unwrap(), b"mine");
        assert!(!dir.join("mods/old.jar").exists());
        assert!(!dir.join(".launcher/bundle.zip").exists() && !dir.join(".launcher/bundle").exists());
        let state = installed_state(&dir).unwrap();
        assert_eq!(state.version.as_deref(), Some("1.0"));
        assert_eq!(state.bundle_sha1, manifest.bundle.as_ref().unwrap().sha1);
        let texts = texts.into_inner().unwrap();
        assert_eq!(texts.first().map(String::as_str), Some("Vérification des mods..."));
        assert!(texts.iter().any(|t| t == "Installation des configurations..."));

        // Second run: the bundle is unchanged, so it is not applied again (a changed config stays).
        fs::write(dir.join("config/a.toml"), b"edited").unwrap();
        sync_modpack(&dir, &manifest, &|_| {}).unwrap();
        assert_eq!(fs::read(dir.join("config/a.toml")).unwrap(), b"edited");
        // A missing bundle file makes it apply again.
        fs::remove_file(dir.join("config/a.toml")).unwrap();
        sync_modpack(&dir, &manifest, &|_| {}).unwrap();
        assert_eq!(fs::read(dir.join("config/a.toml")).unwrap(), b"a=1");
        let _ = fs::remove_dir_all(&dir);
    }
}
