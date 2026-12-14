//! The two JSON documents the launcher reads:
//! - the server manifest (`<serverUrl>/manifest.json`, built by tools/build-manifest.js from the admin website's
//!   pack.json): season, Minecraft server, news, maintenance, live, gallery, the published modpack and files/;
//! - the modpack manifest (`pack.modpack.manifestUrl`, a GitHub release asset written by paper-agent/publish.js or
//!   admin-panel/modpack-editor.js): mods to download, the bundle zip of small files, syncDirs, keepPlayerChanges.
//!
//! The JS read these loosely, so a field with an unexpected type falls back to its default instead of making the
//! whole manifest unreadable. Unknown fields are kept in `extra`.
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// Any value of the wrong type becomes the field's default.
fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(serde_json::from_value(v).unwrap_or_default())
}

/// Strings, but numbers are accepted too ("version": 3 -> "3"), like JS template strings.
fn lenient_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::String(s) => Some(s),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    })
}

/// A list where malformed entries are skipped instead of failing the whole list.
fn lenient_vec<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Array(items) => items.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect(),
        _ => Vec::new(),
    })
}

/// JS truthiness for flags written by hand in pack.json (`Boolean(pack.modpackHidden)`).
fn truthy<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Bool(b) => b,
        Value::Null => false,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    })
}

// ---------------------------------------------------------------------------
// Server manifest (<serverUrl>/manifest.json)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ServerManifest {
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// "Saison 3"; also names the game folder (paths::instance_dir). None/empty means "Saison 3".
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub season: Option<String>,
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    /// Version of the server files (bumped by the admin website when files/ changes).
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Minecraft version ("1.21.1"); the admin website sets it to the modpack's when one is activated.
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub version_id: Option<String>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub server: Option<GameServer>,
    /// JOUER joins `server` directly.
    #[serde(deserialize_with = "truthy")]
    pub auto_connect: bool,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub maintenance: Option<Maintenance>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub live: Option<Live>,
    #[serde(deserialize_with = "lenient_vec")]
    pub news: Vec<News>,
    /// Visible photos of the background carousel (gallery.publicList()).
    #[serde(deserialize_with = "lenient_vec")]
    pub gallery: Vec<Photo>,
    /// The published modpack; absent while none is published or when an admin hid it.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub modpack: Option<ServerModpack>,
    #[serde(deserialize_with = "truthy")]
    pub modpack_hidden: bool,
    /// Folders (inside the game folder) where files the server removed are deleted, e.g. "resourcepacks".
    #[serde(deserialize_with = "lenient")]
    pub sync_dirs: Vec<String>,
    /// Everything in the admin website's files/ folder.
    pub files: Vec<ServerFile>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ServerManifest {
    /// `pack.season || 'Saison 3'`
    pub fn season_name(&self) -> &str {
        self.season.as_deref().filter(|s| !s.is_empty()).unwrap_or("Saison 3")
    }

    /// `pack.maintenance?.enabled ? pack.maintenance : null`
    pub fn active_maintenance(&self) -> Option<&Maintenance> {
        self.maintenance.as_ref().filter(|m| m.enabled)
    }

    /// `pack.live?.enabled ? pack.live : null`
    pub fn active_live(&self) -> Option<&Live> {
        self.live.as_ref().filter(|l| l.enabled)
    }

    /// The server to show/ping: only when it has a host (`pack.server?.host`).
    pub fn game_server(&self) -> Option<&GameServer> {
        self.server.as_ref().filter(|s| !s.host.is_empty())
    }

    /// Minecraft version for the server ping: `pack.modpack?.minecraft || pack.versionId`.
    pub fn minecraft_version(&self) -> Option<&str> {
        self.modpack
            .as_ref()
            .and_then(|m| m.minecraft.as_deref())
            .filter(|s| !s.is_empty())
            .or(self.version_id.as_deref())
    }

    /// Photo file names the launcher may show (main.js PHOTO_FILE: 16 hex chars + .jpg/.png/.webp).
    pub fn gallery_files(&self) -> Vec<String> {
        self.gallery.iter().filter(|p| is_photo_file(&p.file)).map(|p| p.file.clone()).collect()
    }
}

/// /^[0-9a-f]{16}\.(jpg|png|webp)$/
pub fn is_photo_file(file: &str) -> bool {
    let Some((id, ext)) = file.split_once('.') else { return false };
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) && matches!(ext, "jpg" | "png" | "webp")
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GameServer {
    #[serde(deserialize_with = "lenient")]
    pub host: String,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

impl GameServer {
    pub fn port_or_default(&self) -> u16 {
        self.port.filter(|p| *p != 0).unwrap_or(25565)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Maintenance {
    #[serde(deserialize_with = "truthy")]
    pub enabled: bool,
    #[serde(deserialize_with = "lenient")]
    pub message: String,
}

/// A staff member is streaming or recording: the launcher warns the players.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Live {
    #[serde(deserialize_with = "truthy")]
    pub enabled: bool,
    /// "live" or "record"
    #[serde(deserialize_with = "lenient")]
    pub kind: String,
    #[serde(deserialize_with = "lenient")]
    pub by: String,
    #[serde(deserialize_with = "lenient")]
    pub message: String,
    /// ISO date; a new value means the warning is shown again.
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct News {
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub title: String,
    #[serde(deserialize_with = "lenient")]
    pub date: String,
    #[serde(deserialize_with = "lenient")]
    pub body: String,
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Photo {
    #[serde(deserialize_with = "lenient")]
    pub id: String,
    #[serde(deserialize_with = "lenient")]
    pub file: String,
}

/// pack.modpack: what the admin website activated (admin-panel/server.js activateModpack).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ServerModpack {
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub minecraft: Option<String>,
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub neoforge: Option<String>,
    /// The modpack manifest (ModpackManifest). Missing: "Le modpack n'est pas encore publié".
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub manifest_url: Option<String>,
    /// Number of files.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub files: Option<u64>,
    /// Total download size in bytes.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One file of the admin website's files/ folder, served at `<serverUrl>/files/<path>`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ServerFile {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
    /// false: in keepPlayerChanges, only downloaded when the player doesn't have it yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite: Option<bool>,
}

// ---------------------------------------------------------------------------
// Modpack manifest (pack.modpack.manifestUrl)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ModpackManifest {
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub format: Option<u32>,
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Minecraft version, e.g. "1.21.1".
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub minecraft: Option<String>,
    /// NeoForge version, e.g. "21.1.172".
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub neoforge: Option<String>,
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
    /// "editor" when published from the admin website's modpack editor.
    #[serde(deserialize_with = "lenient_string", skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Mods and big files, one download each.
    pub files: Vec<ModpackFile>,
    /// All the small files (configs, scripts...) in one zip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle: Option<Bundle>,
    /// None means ["mods"] (modpack.js: `manifest.syncDirs || ['mods']`).
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub sync_dirs: Option<Vec<String>>,
    /// Files/folders of the bundle the player may change: only written when missing.
    #[serde(deserialize_with = "lenient")]
    pub keep_player_changes: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ModpackFile {
    pub path: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Bundle {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha1: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Paths (relative to the game folder) of the files inside the zip.
    #[serde(default)]
    pub files: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_manifest() {
        let json = r#"{
            "name": "All the Mod", "season": "Saison 4", "version": "1.0.7", "versionId": "1.21.1",
            "server": { "host": "play.example.net", "port": 25570 }, "autoConnect": true,
            "maintenance": { "enabled": true, "message": "Mise à jour" },
            "live": { "enabled": true, "kind": "record", "by": "Bob", "message": "", "since": "2026-01-01T00:00:00Z" },
            "news": [{ "id": "ab", "title": "Salut", "date": "2026-01-01", "body": "..." }, 42],
            "gallery": [{ "id": "x", "file": "0123456789abcdef.jpg" }, { "id": "y", "file": "../evil.jpg" }],
            "modpack": { "version": "3.2", "minecraft": "1.21.1", "neoforge": "21.1.172",
                         "manifestUrl": "https://github.com/o/r/releases/download/modpack/modpack-3.2.json", "files": 412, "size": 123456 },
            "syncDirs": ["resourcepacks"],
            "files": [{ "path": "resourcepacks/a.zip", "size": 3, "sha1": "abc" }, { "path": "options.txt", "size": 1, "sha1": "d", "overwrite": false }],
            "subtitle": "x", "somethingNew": { "a": 1 }
        }"#;
        let p: ServerManifest = serde_json::from_str(json).unwrap();
        assert_eq!(p.season_name(), "Saison 4");
        assert_eq!(p.game_server().unwrap().port_or_default(), 25570);
        assert!(p.auto_connect);
        assert_eq!(p.active_maintenance().unwrap().message, "Mise à jour");
        assert_eq!(p.active_live().unwrap().kind, "record");
        assert_eq!(p.news.len(), 1);
        assert_eq!(p.gallery_files(), vec!["0123456789abcdef.jpg".to_string()]);
        let mp = p.modpack.as_ref().unwrap();
        assert_eq!(mp.files, Some(412));
        assert!(mp.manifest_url.as_deref().unwrap().ends_with(".json"));
        assert_eq!(p.minecraft_version(), Some("1.21.1"));
        assert_eq!(p.files[1].overwrite, Some(false));
        assert!(p.extra.contains_key("somethingNew"));
    }

    #[test]
    fn server_manifest_loose() {
        // Wrong types fall back to defaults instead of failing.
        let p: ServerManifest = serde_json::from_str(r#"{ "season": "", "server": "nope", "maintenance": 1, "version": 2, "modpackHidden": 1 }"#).unwrap();
        assert_eq!(p.season_name(), "Saison 3");
        assert!(p.server.is_none());
        assert!(p.active_maintenance().is_none());
        assert_eq!(p.version.as_deref(), Some("2"));
        assert!(p.modpack_hidden);
        assert!(p.files.is_empty());
    }

    #[test]
    fn modpack_manifest() {
        let json = r#"{ "format": 1, "version": "3.2", "minecraft": "1.21.1", "neoforge": "21.1.172",
            "files": [{ "path": "mods/a.jar", "sha1": "aa", "size": 10, "url": "https://x/a.jar" }],
            "bundle": { "url": "https://x/b.zip", "sha1": "bb", "size": 5, "files": ["config/a.toml"] },
            "syncDirs": ["mods"], "keepPlayerChanges": ["options.txt"] }"#;
        let m: ModpackManifest = serde_json::from_str(json).unwrap();
        assert_eq!(m.files[0].path, "mods/a.jar");
        assert_eq!(m.bundle.as_ref().unwrap().files, vec!["config/a.toml".to_string()]);
        assert_eq!(m.sync_dirs.as_deref(), Some(&["mods".to_string()][..]));
        let none: ModpackManifest = serde_json::from_str(r#"{ "files": [] }"#).unwrap();
        assert!(none.sync_dirs.is_none() && none.bundle.is_none());
    }

    #[test]
    fn photo_names() {
        assert!(is_photo_file("0123456789abcdef.webp"));
        assert!(!is_photo_file("0123456789ABCDEF.jpg"));
        assert!(!is_photo_file("0123456789abcdef.jpg.exe"));
        assert!(!is_photo_file("abc.png"));
    }
}
