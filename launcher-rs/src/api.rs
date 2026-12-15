//! The other calls main.js makes to the admin website: carousel photos (download, local cache, cleanup, sending
//! a photo), the beta key check and the beta settings. Presence and stats calls are in presence.rs; the
//! manifest (news, gallery list, live, maintenance) is read by sync.rs/pack.rs.
//! Every call is blocking: run it on a thread.
use crate::http::{self, Result};
use crate::presence::{self, Player};
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Shown when an admin logged the account out from the website (✕ in the "Joueurs" tab).
pub const LOGGED_OUT_MESSAGE: &str = "Ton compte a été déconnecté par un administrateur. Reconnecte-toi pour jouer.";

/// Photos bigger than this can't be sent (gallery-submit in main.js).
pub const MAX_PHOTO_BYTES: usize = 10 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Background carousel: photos chosen on the admin website (pack.gallery), kept on disk so they show at once
// ---------------------------------------------------------------------------

/// PHOTO_FILE: `^[0-9a-f]{16}\.(jpg|png|webp)$`. Also keeps "../" and other paths out of the cache folder.
pub fn is_photo_file(file: &str) -> bool {
    let Some((stem, ext)) = file.split_once('.') else { return false };
    stem.len() == 16
        && stem.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        && matches!(ext, "jpg" | "png" | "webp")
}

/// PHOTO_TYPES
pub fn photo_mime(file: &str) -> Option<&'static str> {
    match file.rsplit('.').next()? {
        "jpg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// userData/photos, the same folder as the Electron launcher.
pub fn photo_cache() -> PathBuf {
    crate::paths::user_data().join("photos")
}

/// The photo's bytes, downloaded once from `<server>/gallery/<file>` then read from the cache.
/// None when the name isn't a photo name, or the website doesn't have it (like main.js returning null).
pub fn gallery_image(server_url: &str, file: &str) -> Option<Vec<u8>> {
    gallery_image_in(&photo_cache(), server_url, file)
}

/// Same as main.js 'gallery-image': a data: URL (for a web view / the Electron bridge).
pub fn gallery_image_data_url(server_url: &str, file: &str) -> Option<String> {
    let bytes = gallery_image(server_url, file)?;
    data_url(file, &bytes)
}

fn data_url(file: &str, bytes: &[u8]) -> Option<String> {
    Some(format!("data:{};base64,{}", photo_mime(file)?, base64::engine::general_purpose::STANDARD.encode(bytes)))
}

pub fn gallery_image_in(cache: &Path, server_url: &str, file: &str) -> Option<Vec<u8>> {
    if !is_photo_file(file) {
        return None;
    }
    let local = cache.join(file);
    if !local.exists() {
        let res = http::api()
            .get(&presence::resolve(server_url, &format!("gallery/{file}")))
            .config()
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .call();
        let mut res = res.ok()?;
        if !(200..300).contains(&res.status().as_u16()) {
            return None;
        }
        let bytes = res.body_mut().with_config().limit(64 * 1024 * 1024).read_to_vec().ok()?;
        fs::create_dir_all(cache).ok()?;
        // Written next to it then renamed: a launcher closed mid-write never leaves half a photo. Each download
        // has its own temp name, so two downloads of the same photo never write into the same file.
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).ok()?;
        let nonce: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
        let tmp = cache.join(format!("{file}.{nonce}.part"));
        fs::write(&tmp, &bytes).ok()?;
        if fs::rename(&tmp, &local).is_err() {
            let _ = fs::remove_file(&tmp);
            // Another download of the same photo may have won the race (Windows refuses to replace it).
            if !local.exists() {
                return None;
            }
        }
        return Some(bytes);
    }
    fs::read(local).ok()
}

/// Photos removed on the website are removed from the disk too (main.js 'gallery-clean').
pub fn gallery_clean(keep: &[String]) {
    gallery_clean_in(&photo_cache(), keep);
}

pub fn gallery_clean_in(cache: &Path, keep: &[String]) {
    let Ok(entries) = fs::read_dir(cache) else { return }; // no photos yet
    for entry in entries.flatten() {
        let name = entry.file_name();
        if keep.iter().any(|k| name.to_str() == Some(k.as_str())) {
            continue;
        }
        let path = entry.path();
        // fs.rmSync(..., { force: true }) only removes files without recursive: folders stay.
        if path.is_dir() {
            continue;
        }
        // A download in progress (gallery_image_in): left alone, unless it is old (launcher closed mid-write).
        if name.to_str().is_some_and(|n| n.ends_with(".part")) && is_recent(&path) {
            continue;
        }
        let _ = fs::remove_file(path);
    }
}

/// Modified less than 5 minutes ago (downloads time out after 60 s).
fn is_recent(path: &Path) -> bool {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_none_or(|age| age < Duration::from_secs(5 * 60))
}

/// "Proposer une photo" (main.js 'gallery-submit'): sent to the website, an admin approves or refuses it there.
/// `player` must come from a fresh auth refresh, like the JS.
pub fn gallery_submit(server_url: &str, player: &Player, name: &str, bytes: &[u8]) -> Result<()> {
    if bytes.is_empty() || bytes.len() > MAX_PHOTO_BYTES {
        return Err("Photo trop grosse (10 Mo maximum)".into());
    }
    presence::submit_photo(server_url, player, &photo_title(name), bytes)
}

/// `String(name || 'Photo').slice(0, 80)`
pub fn photo_title(name: &str) -> String {
    let name = if name.is_empty() { "Photo" } else { name };
    crate::gamestats::slice_utf16(name, 80)
}

// ---------------------------------------------------------------------------
// Admin log-out (✕ in the "Joueurs" tab), checked at most once a minute when the pack is refreshed
// ---------------------------------------------------------------------------

/// True at most once a minute: the 'pack' handler only asks the website then (lastKickCheck in main.js).
pub fn kick_check_due() -> bool {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed() <= Duration::from_secs(60)) {
        return false;
    }
    *last = Some(Instant::now());
    true
}

// ---------------------------------------------------------------------------
// Beta updates (hidden dev section)
// ---------------------------------------------------------------------------

/// POST /api/beta/check answer: `{ valid }`, or `{ error }` with an error status.
#[derive(Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct BetaCheckResponse {
    #[serde(deserialize_with = "truthy")]
    pub valid: bool,
    pub error: Option<Value>,
}

/// JS truthiness: `Boolean(data.valid)`.
fn truthy<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<bool, D::Error> {
    Ok(is_truthy(&Value::deserialize(d)?))
}

fn is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// The answer of the website, as checkBetaKey() reads it: an error message, or whether the key is right.
pub fn parse_beta_check(status: u16, body: &Value) -> std::result::Result<bool, String> {
    if !(200..300).contains(&status) {
        return Err(presence::error_message(body, status));
    }
    // `await res.json().catch(() => ({}))`: anything unreadable means "not valid".
    Ok(serde_json::from_value::<BetaCheckResponse>(body.clone()).map(|r| r.valid).unwrap_or(false))
}

/// The beta key is set by the admins on the website; the website says if a key is right.
pub fn check_beta_key(server_url: &str, key: &str) -> Result<bool> {
    let (status, body) = http::post_json(&presence::resolve(server_url, "api/beta/check"), &json!({ "key": key }))?;
    Ok(parse_beta_check(status, &body)?)
}

/// What the dev section shows after "Vérifier" (main.js 'beta-check-key').
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BetaCheck {
    pub valid: bool,
    pub error: Option<String>,
}

pub fn beta_check_key(server_url: &str, key: &str) -> BetaCheck {
    match check_beta_key(server_url, key.trim()) {
        Ok(valid) => BetaCheck { valid, error: None },
        Err(err) => BetaCheck { valid: false, error: Some(format!("Vérification impossible: {err}")) },
    }
}

/// Settings changes for 'beta-set': the key is trimmed; turning the beta on asks again for the current beta.
pub fn beta_set_changes(enabled: bool, key: &str) -> Map<String, Value> {
    let mut changes = Map::new();
    changes.insert("beta".into(), json!({ "enabled": enabled, "key": key.trim() }));
    if enabled {
        changes.insert("declinedBeta".into(), Value::Null);
    }
    changes
}

pub fn beta_set(enabled: bool, key: &str) -> std::io::Result<()> {
    crate::settings::save(&beta_set_changes(enabled, key))
}

/// Settings changes for 'leave-beta' ("Revenir à la version publique"): beta updates off, then the update window
/// reinstalls the latest official version at the restart, even though it is older than the beta.
pub fn leave_beta_changes(settings: &Value) -> Map<String, Value> {
    let mut beta = match settings.get("beta") {
        Some(Value::Object(b)) => b.clone(),
        _ => Map::new(),
    };
    beta.insert("enabled".into(), Value::Bool(false));
    let mut changes = Map::new();
    changes.insert("beta".into(), Value::Object(beta));
    changes.insert("reinstallOfficial".into(), Value::Bool(true));
    changes
}

/// Saves the leave-beta settings. The caller then restarts the launcher (and refuses while the game runs).
pub fn leave_beta() -> std::io::Result<()> {
    crate::settings::save(&leave_beta_changes(&crate::settings::load()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presence::fake::serve;

    #[test]
    fn photo_file() {
        for ok in ["0123456789abcdef.jpg", "ffffffffffffffff.png", "0000000000000000.webp"] {
            assert!(is_photo_file(ok), "{ok}");
        }
        for bad in [
            "0123456789ABCDEF.jpg",
            "0123456789abcde.jpg",
            "0123456789abcdef0.jpg",
            "0123456789abcdeg.jpg",
            "0123456789abcdef.jpeg",
            "0123456789abcdef.JPG",
            "0123456789abcdef.gif",
            "0123456789abcdef.jpg.png",
            "0123456789abcdef.jpg\n",
            "../456789abcdef.jpg",
            "0123456789abcdef",
            ".jpg",
            "",
            "0123456789abcdéf.jpg",
        ] {
            assert!(!is_photo_file(bad), "{bad:?}");
        }
        assert_eq!(photo_mime("0123456789abcdef.webp"), Some("image/webp"));
        assert_eq!(photo_mime("0123456789abcdef.jpg"), Some("image/jpeg"));
        assert_eq!(data_url("a.png", b"hi").unwrap(), "data:image/png;base64,aGk=");
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("atm-api-test-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn gallery_download_cache_and_clean() {
        let (site, log) = serve(|r| if r.path == "/gallery/0123456789abcdef.jpg" { (200, b"JPEG".to_vec()) } else { (404, vec![]) });
        let cache = temp_dir("gallery");
        assert_eq!(gallery_image_in(&cache, &site, "0123456789abcdef.jpg"), Some(b"JPEG".to_vec()));
        assert_eq!(fs::read(cache.join("0123456789abcdef.jpg")).unwrap(), b"JPEG");
        // Second time: from the disk.
        assert_eq!(gallery_image_in(&cache, &site, "0123456789abcdef.jpg"), Some(b"JPEG".to_vec()));
        assert_eq!(log.lock().unwrap().len(), 1);
        // Missing on the website, or not a photo name: nothing, and nothing asked.
        assert_eq!(gallery_image_in(&cache, &site, "1111111111111111.png"), None);
        assert!(!cache.join("1111111111111111.png").exists());
        assert_eq!(gallery_image_in(&cache, &site, "../../etc/passwd"), None);
        assert_eq!(log.lock().unwrap().len(), 2);

        fs::write(cache.join("2222222222222222.webp"), b"old").unwrap();
        fs::create_dir_all(cache.join("folder")).unwrap();
        fs::write(cache.join("3333333333333333.jpg.0011223344556677.part"), b"half").unwrap();
        gallery_clean_in(&cache, &["0123456789abcdef.jpg".to_string()]);
        assert!(cache.join("0123456789abcdef.jpg").exists());
        assert!(cache.join("3333333333333333.jpg.0011223344556677.part").exists()); // download in progress
        assert!(!fs::read_dir(&cache).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("0123456789abcdef.jpg.")));
        assert!(!cache.join("2222222222222222.webp").exists());
        gallery_clean_in(&cache.join("missing"), &[]); // no photos yet: fine
        let _ = fs::remove_dir_all(&cache);
    }

    #[test]
    fn submit_checks() {
        let p = Player::default();
        let big = vec![0u8; MAX_PHOTO_BYTES + 1];
        assert_eq!(gallery_submit("http://127.0.0.1:1/", &p, "x", &big).unwrap_err().to_string(), "Photo trop grosse (10 Mo maximum)");
        assert_eq!(gallery_submit("http://127.0.0.1:1/", &p, "x", &[]).unwrap_err().to_string(), "Photo trop grosse (10 Mo maximum)");
        assert_eq!(photo_title(""), "Photo");
        assert_eq!(photo_title(&"é".repeat(100)).chars().count(), 80);
    }

    #[test]
    fn beta_response_fixtures() {
        assert_eq!(parse_beta_check(200, &json!({ "valid": true })), Ok(true));
        assert_eq!(parse_beta_check(200, &json!({ "valid": false })), Ok(false));
        assert_eq!(parse_beta_check(200, &json!({ "valid": 1 })), Ok(true));
        assert_eq!(parse_beta_check(200, &json!({})), Ok(false));
        assert_eq!(parse_beta_check(200, &Value::Null), Ok(false));
        assert_eq!(
            parse_beta_check(429, &json!({ "error": "Trop d'essais. Réessaie dans quelques minutes." })),
            Err("Trop d'essais. Réessaie dans quelques minutes.".into())
        );
        assert_eq!(parse_beta_check(502, &Value::Null), Err("Erreur 502".into()));
    }

    #[test]
    fn beta_check_against_fake_site() {
        let (site, log) = serve(|r| {
            let ok = r.json()["key"] == "secret";
            (200, json!({ "valid": ok }).to_string().into_bytes())
        });
        assert_eq!(beta_check_key(&site, "  secret "), BetaCheck { valid: true, error: None });
        assert_eq!(beta_check_key(&site, "nope"), BetaCheck { valid: false, error: None });
        let r = log.lock().unwrap()[0].clone();
        assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", "/api/beta/check"));
        assert_eq!(r.json(), json!({ "key": "secret" }));

        let (site, _) = serve(|_| (429, json!({ "error": "Trop d'essais." }).to_string().into_bytes()));
        assert_eq!(beta_check_key(&site, "x").error.as_deref(), Some("Vérification impossible: Trop d'essais."));
        let offline = beta_check_key("http://127.0.0.1:1/", "x");
        assert!(!offline.valid && offline.error.unwrap().starts_with("Vérification impossible: "));
    }

    #[test]
    fn beta_settings() {
        assert_eq!(Value::Object(beta_set_changes(true, " k ")), json!({ "beta": { "enabled": true, "key": "k" }, "declinedBeta": null }));
        assert_eq!(Value::Object(beta_set_changes(false, "k")), json!({ "beta": { "enabled": false, "key": "k" } }));
        let settings = json!({ "beta": { "enabled": true, "key": "abc" }, "ramMb": 8192 });
        assert_eq!(
            Value::Object(leave_beta_changes(&settings)),
            json!({ "beta": { "enabled": false, "key": "abc" }, "reinstallOfficial": true })
        );
        assert_eq!(Value::Object(leave_beta_changes(&json!({}))), json!({ "beta": { "enabled": false }, "reinstallOfficial": true }));
    }

    #[test]
    fn kick_throttle() {
        assert!(kick_check_due());
        assert!(!kick_check_due());
    }
}
