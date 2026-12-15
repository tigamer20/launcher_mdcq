//! Keeps the player's extra files (resource packs, options, servers list...) identical to the ones on the file
//! server (port of src/main/sync.js). Also reads the server manifest.
use crate::download::{self, Task};
use crate::events::{OnStatus, Status, Step};
use crate::http::{self, Result};
use crate::modpack::{join_inside, list_files, InOrder};
use crate::pack::ServerManifest;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// "https://x.onrender.com" -> "https://x.onrender.com/"
fn base_url(server_url: &str) -> String {
    if server_url.ends_with('/') { server_url.to_string() } else { format!("{server_url}/") }
}

/// Refuses paths that would escape the game folder (e.g. "../../something").
fn safe_join(root: &Path, relative: &str) -> Result<PathBuf> {
    join_inside(root, relative).ok_or_else(|| format!("Chemin refusé: {relative}").into())
}

/// JS encodeURIComponent.
fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// URL of a file of the admin website's files/ folder.
fn file_url(base: &str, path: &str) -> String {
    let encoded: Vec<String> = path.split('/').map(encode_component).collect();
    format!("{base}files/{}", encoded.join("/"))
}

/// The server manifest: season, server, news, maintenance, modpack, files...
pub fn fetch_manifest(server_url: &str) -> Result<ServerManifest> {
    http::get_json(&format!("{}manifest.json", base_url(server_url)))
}

/// Downloads new/changed files and deletes files the server removed (only inside the folders listed in
/// "syncDirs", e.g. "resourcepacks"). Progress goes to on_status with Step::Files.
pub fn sync(root: &Path, server_url: &str, manifest: &ServerManifest, on_status: OnStatus) -> Result<()> {
    let base = base_url(server_url);
    let mut tasks = Vec::new();
    let mut expected = HashSet::new();

    for file in &manifest.files {
        let dest = safe_join(root, &file.path)?;
        expected.insert(dest.clone());
        if file.overwrite == Some(false) && dest.exists() {
            continue; // the player may edit this one
        }
        tasks.push(Task { url: file_url(&base, &file.path), dest, sha1: file.sha1.clone(), size: file.size, executable: false });
    }

    on_status(Status::new(Step::Files, "Vérification des fichiers du serveur..."));
    let order = Mutex::new(InOrder::default()); // reports come from several threads: keep them in order
    download::download_all(&tasks, &|done, total, files_done, _| {
        let mut order = order.lock().unwrap_or_else(|e| e.into_inner());
        if order.accept(done, files_done) {
            let mut s = Status::new(Step::Files, "Mise à jour des fichiers...");
            s.progress = if total > 0 { Some((done as f64 / total as f64).min(1.0) as f32) } else { None };
            on_status(s);
        }
    })?;

    for dir in &manifest.sync_dirs {
        for file in list_files(&safe_join(root, dir)?)? {
            if !expected.contains(&file) {
                std::fs::remove_file(&file)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modpack::tests::{control_guard, fake_server, sha1_hex, temp_dir};
    use crate::pack::ServerFile;
    use std::fs;

    #[test]
    fn urls() {
        assert_eq!(base_url("https://a.b"), "https://a.b/");
        assert_eq!(base_url("https://a.b/"), "https://a.b/");
        assert_eq!(file_url("https://a.b/", "resourcepacks/Mon pack (v2)#é.zip"), "https://a.b/files/resourcepacks/Mon%20pack%20(v2)%23%C3%A9.zip");
    }

    #[test]
    fn refuses_escapes() {
        assert_eq!(safe_join(Path::new("g"), "../x").unwrap_err().to_string(), "Chemin refusé: ../x");
    }

    #[test]
    fn sync_with_fake_server() {
        let _control = control_guard();
        let dir = temp_dir("sync");
        let pack = b"pack".to_vec();
        let opts = b"server options".to_vec();
        let base = fake_server(vec![
            ("/files/resourcepacks/Mon%20pack.zip".into(), pack.clone()),
            ("/files/options.txt".into(), opts.clone()),
            ("/manifest.json".into(), br#"{"season":"Saison 9","files":[]}"#.to_vec()),
        ]);
        assert_eq!(fetch_manifest(&base).unwrap().season_name(), "Saison 9");

        fs::create_dir_all(dir.join("resourcepacks")).unwrap();
        fs::write(dir.join("resourcepacks/removed.zip"), b"x").unwrap();
        fs::write(dir.join("options.txt"), b"mine").unwrap();
        let manifest = ServerManifest {
            sync_dirs: vec!["resourcepacks".into()],
            files: vec![
                ServerFile { path: "resourcepacks/Mon pack.zip".into(), size: Some(pack.len() as u64), sha1: Some(sha1_hex(&pack)), overwrite: None },
                ServerFile { path: "options.txt".into(), size: Some(opts.len() as u64), sha1: Some(sha1_hex(&opts)), overwrite: Some(false) },
            ],
            ..Default::default()
        };
        sync(&dir, &base, &manifest, &|s| assert_eq!(s.step, Step::Files)).unwrap();
        assert_eq!(fs::read(dir.join("resourcepacks/Mon pack.zip")).unwrap(), pack);
        assert_eq!(fs::read(dir.join("options.txt")).unwrap(), b"mine"); // overwrite: false and already there
        assert!(!dir.join("resourcepacks/removed.zip").exists());
        fs::remove_file(dir.join("options.txt")).unwrap();
        sync(&dir, &base, &manifest, &|_| {}).unwrap();
        assert_eq!(fs::read(dir.join("options.txt")).unwrap(), opts);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sync_refuses_malformed_entries_and_stops_when_cancelled() {
        let _control = control_guard();
        let dir = temp_dir("sync-bad");
        // an entry without a path (kept by the lenient parsing) fails at sync time, like the JS
        let manifest: ServerManifest = serde_json::from_str(r#"{ "files": [42] }"#).unwrap();
        assert_eq!(sync(&dir, "http://127.0.0.1:9", &manifest, &|_| {}).unwrap_err().to_string(), "Chemin refusé: ");

        let data = b"x".to_vec();
        let base = fake_server(vec![("/files/a.txt".into(), data.clone())]);
        let manifest = ServerManifest {
            files: vec![ServerFile { path: "a.txt".into(), size: Some(1), sha1: Some(sha1_hex(&data)), overwrite: None }],
            ..Default::default()
        };
        crate::control::cancel();
        assert!(sync(&dir, &base, &manifest, &|_| {}).is_err());
        assert!(!dir.join("a.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
