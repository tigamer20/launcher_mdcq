//! Install: client jar, libraries, assets, logging config, Java, natives.
use super::version::{library_path, str_of};
use super::{install_java, join_rel, load_version, resolve_libraries, tracker, LibFile, ASSETS_URL};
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
    let tasks: Vec<Task> = objects.iter().map(|(_, t)| t.clone()).collect();
    download_all(&tasks, &tracker(step, text, on_status))?;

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
    let java = install_java(root, component, &tracker(step, text, on_status))?;

    // Natives (only used by Minecraft 1.18 and older)
    let natives_dir = root.join("versions").join(&id).join("natives");
    let _ = fs::remove_dir_all(&natives_dir);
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
}
