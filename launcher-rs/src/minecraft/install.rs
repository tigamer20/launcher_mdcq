//! Install: client jar, libraries, assets, logging config, Java, natives.
use super::version::{library_path, str_of};
use super::java::install_java_from;
use super::{join_rel, load_version, resolve_libraries, tracker, LibFile, ASSETS_URL, JAVA_MANIFEST};
use crate::download::{download_all, Task};
use crate::events::{OnStatus, Status, Step};
use crate::http::Result;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// What launch() needs, returned by install().
#[derive(Clone, Debug)]
pub struct Installed {
    /// The merged version JSON (inheritsFrom resolved)
    pub version: Value,
    pub java: PathBuf,
    pub libraries: Vec<LibFile>,
    pub client_jar: PathBuf,
    pub natives_dir: PathBuf,
    /// -Dlog4j.configurationFile=... when the version has a logging config
    pub logging_arg: Option<String>,
    /// Folder of assets by name for very old versions (before 1.7.10)
    pub legacy_assets: Option<PathBuf>,
}

fn task(info: &Value, dest: PathBuf) -> Option<Task> {
    Some(Task {
        url: str_of(info, "url")?.to_string(),
        dest,
        sha1: str_of(info, "sha1").map(String::from),
        size: info.get("size").and_then(Value::as_u64),
        executable: false,
    })
}

fn none(_: u64, _: u64, _: usize, _: usize) {}

/// Downloads everything Minecraft needs for `version_id` into root. Reports step Minecraft (like main.js prepare()).
pub fn install(root: &Path, version_id: &str, on_status: OnStatus) -> Result<Installed> {
    install_from(root, version_id, on_status, JAVA_MANIFEST)
}

pub(crate) fn install_from(root: &Path, version_id: &str, on_status: OnStatus, java_manifest: &str) -> Result<Installed> {
    let step = Step::Minecraft;
    on_status(Status::new(step, "Lecture de la version..."));
    let version = load_version(root, version_id)?;
    let id = str_of(&version, "id").unwrap_or(version_id).to_string();

    // Client jar: downloaded once for the vanilla version, copied for the mod loader version.
    let jar_id = str_of(&version, "jar").unwrap_or(&id).to_string();
    let vanilla_jar = root.join("versions").join(&jar_id).join(format!("{jar_id}.jar"));
    if let Some(client) = version.get("downloads").and_then(|d| d.get("client")).and_then(|c| task(c, vanilla_jar.clone())) {
        let text = "Téléchargement du jeu...";
        on_status(Status::new(step, text));
        download_all(&[client], &tracker(step, text, on_status))?;
    }
    let client_jar = root.join("versions").join(&id).join(format!("{id}.jar"));
    if client_jar != vanilla_jar {
        if let Some(dir) = client_jar.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::copy(&vanilla_jar, &client_jar)?;
    }

    // Libraries
    let text = "Téléchargement des librairies...";
    on_status(Status::new(step, text));
    let libraries = resolve_libraries(&version);
    if let Some(missing) = libraries.iter().find(|l| l.url.is_none() && !library_path(root, l).exists()) {
        return Err(format!("Librairie manquante sur le serveur de fichiers: libraries/{}", missing.path).into());
    }
    let lib_tasks: Vec<Task> = libraries
        .iter()
        .filter_map(|l| {
            let url = l.url.clone()?;
            Some(Task { url, dest: library_path(root, l), sha1: l.sha1.clone(), size: l.size, executable: false })
        })
        .collect();
    download_all(&lib_tasks, &tracker(step, text, on_status))?;

    // Assets (sounds, textures, languages...)
    let text = "Téléchargement des ressources...";
    on_status(Status::new(step, text));
    let assets_dir = root.join("assets");
    let index_info = version.get("assetIndex").ok_or("Version Minecraft invalide: assetIndex manquant")?;
    let index_id = str_of(index_info, "id").ok_or("Version Minecraft invalide: assetIndex manquant")?;
    let index_file = assets_dir.join("indexes").join(format!("{index_id}.json"));
    if let Some(t) = task(index_info, index_file.clone()) {
        download_all(&[t], &none)?;
    }
    let index: Value = serde_json::from_str(&fs::read_to_string(&index_file)?)
        .map_err(|e| format!("Fichier JSON invalide: {} ({e})", index_file.display()))?;
    let objects = asset_objects(&index, &assets_dir);
    download_all(&unique_tasks(&objects), &tracker(step, text, on_status))?;

    // Very old versions (before 1.7.10) read assets by name instead of by hash.
    let flag = |k: &str| index.get(k).is_some_and(super::version::truthy);
    let mut legacy_assets = None;
    if flag("virtual") || flag("map_to_resources") {
        let dir = if flag("map_to_resources") { root.join("resources") } else { assets_dir.join("virtual").join(index_id) };
        for (name, obj) in &objects {
            let target = join_rel(&dir, name);
            if target.exists() {
                continue;
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&obj.dest, &target)?;
        }
        legacy_assets = Some(dir);
    }

    // Log4j configuration (also protects older versions against "Log4Shell")
    let mut logging_arg = None;
    if let Some(client) = version.get("logging").and_then(|l| l.get("client")) {
        if let Some(file) = client.get("file").filter(|f| super::version::truthy(f)) {
            let file_id = str_of(file, "id").unwrap_or("client.xml");
            let dest = assets_dir.join("log_configs").join(file_id);
            if let Some(t) = task(file, dest.clone()) {
                download_all(&[t], &none)?;
            }
            if let Some(arg) = str_of(client, "argument") {
                logging_arg = Some(arg.replacen("${path}", &dest.to_string_lossy(), 1));
            }
        }
    }

    // Java
    let text = "Installation de Java...";
    on_status(Status::new(step, text));
    let component = version.get("javaVersion").and_then(|j| str_of(j, "component")).unwrap_or("jre-legacy");
    let java = install_java_from(root, component, &tracker(step, text, on_status), java_manifest)?;

    // Natives (only used by Minecraft 1.18 and older)
    let natives_dir = root.join("versions").join(&id).join("natives");
    // Only "not there" is ignored (JS rmSync force): a DLL locked by another game instance is a clear error here.
    match fs::remove_dir_all(&natives_dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    fs::create_dir_all(&natives_dir)?;
    for lib in libraries.iter().filter(|l| l.native) {
        let mut exclude = vec!["META-INF/".to_string()];
        exclude.extend(lib.exclude.iter().cloned());
        crate::unzip::extract(&library_path(root, lib), &natives_dir, &|name| !exclude.iter().any(|p| name.starts_with(p.as_str())))?;
    }

    Ok(Installed { version, java, libraries, client_jar, natives_dir, logging_arg, legacy_assets })
}

/// (name, download) for every object of an asset index, stored by hash in ROOT/assets/objects.
pub(crate) fn asset_objects(index: &Value, assets_dir: &Path) -> Vec<(String, Task)> {
    let mut out = Vec::new();
    for (name, obj) in index.get("objects").and_then(Value::as_object).into_iter().flatten() {
        let Some(hash) = obj.get("hash").and_then(Value::as_str).filter(|h| h.len() >= 2 && h.is_ascii()) else { continue };
        let prefix = &hash[..2];
        out.push((
            name.clone(),
            Task {
                url: format!("{ASSETS_URL}{prefix}/{hash}"),
                dest: assets_dir.join("objects").join(prefix).join(hash),
                sha1: Some(hash.to_string()),
                size: obj.get("size").and_then(Value::as_u64),
                executable: false,
            },
        ));
    }
    out
}

/// One download per hash: several names can share a file, and two workers must not write the same .part.
pub(crate) fn unique_tasks(objects: &[(String, Task)]) -> Vec<Task> {
    let mut seen = std::collections::HashSet::new();
    objects.iter().filter(|(_, t)| seen.insert(t.dest.clone())).map(|(_, t)| t.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn assets() {
        let index = json!({ "objects": { "minecraft/sounds/a.ogg": { "hash": "0123abcd", "size": 7 } } });
        let objs = asset_objects(&index, Path::new("/a"));
        assert_eq!(objs.len(), 1);
        assert_eq!(objs[0].1.url, "https://resources.download.minecraft.net/01/0123abcd");
        assert_eq!(objs[0].1.dest, Path::new("/a").join("objects").join("01").join("0123abcd"));
        assert_eq!(objs[0].1.sha1.as_deref(), Some("0123abcd"));
    }

    #[test]
    fn assets_same_hash_downloaded_once() {
        let index = json!({ "objects": {
            "a.ogg": { "hash": "0123abcd", "size": 7 },
            "b.ogg": { "hash": "0123abcd", "size": 7 },
            "c.ogg": { "hash": "ffee", "size": 1 }
        } });
        let objs = asset_objects(&index, Path::new("/a"));
        assert_eq!(objs.len(), 3); // every name is kept for the legacy copy
        let tasks = unique_tasks(&objs);
        assert_eq!(tasks.len(), 2);
        assert_ne!(tasks[0].dest, tasks[1].dest);
    }

    fn sha1_hex(data: &[u8]) -> String {
        use sha1::{Digest, Sha1};
        Sha1::digest(data).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A ZIP with stored entries (crc left at 0: unzip doesn't check it).
    fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = out.len() as u32;
            let n = name.len() as u16;
            let len = data.len() as u32;
            out.extend(0x0403_4b50u32.to_le_bytes());
            out.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend(0u32.to_le_bytes());
            out.extend(len.to_le_bytes());
            out.extend(len.to_le_bytes());
            out.extend(n.to_le_bytes());
            out.extend(0u16.to_le_bytes());
            out.extend(name.as_bytes());
            out.extend(*data);
            central.extend(0x0201_4b50u32.to_le_bytes());
            central.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend(0u32.to_le_bytes());
            central.extend(len.to_le_bytes());
            central.extend(len.to_le_bytes());
            central.extend(n.to_le_bytes());
            central.extend([0u8; 12]);
            central.extend(offset.to_le_bytes());
            central.extend(name.as_bytes());
        }
        let cd_offset = out.len() as u32;
        let cd_len = central.len() as u32;
        let count = entries.len() as u16;
        out.extend(central);
        out.extend(0x0605_4b50u32.to_le_bytes());
        out.extend([0u8; 4]);
        out.extend(count.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend(cd_len.to_le_bytes());
        out.extend(cd_offset.to_le_bytes());
        out.extend(0u16.to_le_bytes());
        out
    }

    fn write_json(path: &Path, v: &Value) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, serde_json::to_vec(v).unwrap()).unwrap();
    }

    /// The whole install() with a local server: client jar copy, libraries, natives, asset index, legacy copy, logging.
    #[test]
    fn install_end_to_end() {
        let client = b"client jar".to_vec();
        let lib = b"library".to_vec();
        let natives = stored_zip(&[("META-INF/MANIFEST.MF", b"m"), ("liblwjgl.so", b"so"), ("lwjgl.dll", b"dll")]);
        let asset = b"sound".to_vec();
        let hash = sha1_hex(&asset);
        let index = json!({ "virtual": true, "objects": { "a/one.ogg": { "hash": hash, "size": 5 }, "b/two.ogg": { "hash": hash, "size": 5 } } });
        let index_bytes = serde_json::to_vec(&index).unwrap();
        let base = crate::minecraft::fake_server(vec![
            ("/client.jar", 200, client.clone()),
            ("/lib.jar", 200, lib.clone()),
            ("/natives.jar", 200, natives.clone()),
            ("/index.json", 200, index_bytes.clone()),
            ("/client.xml", 200, b"<xml/>".to_vec()),
            ("/java.json", 200, b"{}".to_vec()),
        ]);

        let root = std::env::temp_dir().join(format!("atm-mc-install-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let os = super::super::os_name();
        write_json(
            &root.join("versions/1.5.2/1.5.2.json"),
            &json!({
                "id": "1.5.2", "type": "release", "mainClass": "M", "minecraftArguments": "--username ${auth_player_name}",
                "assetIndex": { "id": "pre-1.6", "url": format!("{base}/index.json"), "sha1": sha1_hex(&index_bytes) },
                "downloads": { "client": { "url": format!("{base}/client.jar"), "sha1": sha1_hex(&client), "size": client.len() } },
                "logging": { "client": { "argument": "-Dlog4j.configurationFile=${path}", "file": { "id": "client-1.12.xml", "url": format!("{base}/client.xml") } } },
                "libraries": [
                    { "name": "a.b:lib:1", "downloads": { "artifact": { "path": "a/b/lib/1/lib-1.jar", "url": format!("{base}/lib.jar"), "sha1": sha1_hex(&lib) } } },
                    { "name": "org.lwjgl:lwjgl-platform:2", "natives": { os: "natives" }, "extract": { "exclude": ["lwjgl.dll"] },
                      "downloads": { "classifiers": { "natives": { "path": "n/natives.jar", "url": format!("{base}/natives.jar") } } } }
                ]
            }),
        );
        write_json(
            &root.join("versions/modded/modded.json"),
            &json!({ "id": "modded", "inheritsFrom": "1.5.2", "libraries": [
                { "name": "shipped:by-server:1", "downloads": { "artifact": { "path": "s/shipped.jar", "url": "" } } }
            ] }),
        );
        // The asset is already there (resources.download.minecraft.net is not reachable from the tests).
        let object = root.join("assets/objects").join(&hash[..2]).join(&hash);
        fs::create_dir_all(object.parent().unwrap()).unwrap();
        fs::write(&object, &asset).unwrap();
        // A stale native from an earlier start is removed.
        fs::create_dir_all(root.join("versions/modded/natives")).unwrap();
        fs::write(root.join("versions/modded/natives/old.so"), b"old").unwrap();

        // The server-shipped library is missing: clear error.
        let err = install_from(&root, "modded", &|_| {}, &format!("{base}/java.json")).unwrap_err();
        assert_eq!(err.to_string(), "Librairie manquante sur le serveur de fichiers: libraries/s/shipped.jar");

        fs::create_dir_all(root.join("libraries/s")).unwrap();
        fs::write(root.join("libraries/s/shipped.jar"), b"shipped").unwrap();
        let inst = install_from(&root, "modded", &|_| {}, &format!("{base}/java.json")).unwrap();

        assert_eq!(fs::read(root.join("versions/1.5.2/1.5.2.jar")).unwrap(), client);
        assert_eq!(inst.client_jar, root.join("versions/modded/modded.jar"));
        assert_eq!(fs::read(&inst.client_jar).unwrap(), client);
        assert_eq!(fs::read(root.join("libraries/a/b/lib/1/lib-1.jar")).unwrap(), lib);
        assert_eq!(inst.java, PathBuf::from("java")); // no Mojang Java in the fake list
        assert_eq!(inst.natives_dir, root.join("versions/modded/natives"));
        assert!(inst.natives_dir.join("liblwjgl.so").exists());
        assert!(!inst.natives_dir.join("lwjgl.dll").exists());
        assert!(!inst.natives_dir.join("META-INF").exists());
        assert!(!inst.natives_dir.join("old.so").exists());
        let legacy = root.join("assets/virtual/pre-1.6");
        assert_eq!(inst.legacy_assets.as_deref(), Some(legacy.as_path()));
        assert_eq!(fs::read(legacy.join("a/one.ogg")).unwrap(), asset);
        assert_eq!(fs::read(legacy.join("b/two.ogg")).unwrap(), asset);
        let log_config = root.join("assets").join("log_configs").join("client-1.12.xml");
        assert!(log_config.exists());
        assert_eq!(inst.logging_arg, Some(format!("-Dlog4j.configurationFile={}", log_config.to_string_lossy())));
        assert_eq!(inst.libraries.len(), 3);
        let _ = fs::remove_dir_all(&root);
    }
}
