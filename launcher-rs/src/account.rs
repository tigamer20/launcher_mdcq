//! The saved Microsoft account of the Rust launcher.
//! It lives in <userData>/account-rs.json, not account.json: Electron encrypted that one with Chromium's
//! safeStorage, which Rust cannot read. The Electron bridge hands the account over once with
//! `atm-launcher --import-account` (see import_from_stdin).
//! Windows: the refresh token is encrypted with DPAPI (current user), "dpapi": true.
//! Linux: plain text in a file only the current user can read (0600), "plain": true, like Electron without a keyring.
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

/// Serializes every change to the account file: saves from different threads (startup refresh, Play, login)
/// and a logout must never interleave (the JS wrote it from its single thread).
static FILE_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    // A panic elsewhere while holding it does not make the file unusable.
    FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Default, PartialEq)]
pub struct Account {
    pub name: String,
    /// Minecraft profile id (32 hex digits, no dashes).
    pub uuid: String,
    /// Minecraft access token: never saved, a fresh one comes from auth::refresh.
    pub access_token: String,
    pub refresh_token: String,
    /// When the player logged in with Microsoft (ms since epoch); an admin can log them out after that.
    pub login_at: Option<u64>,
}

/// By hand so the tokens never end up in a log or an error message.
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let redact = |s: &str| if s.is_empty() { "" } else { "<redacted>" };
        f.debug_struct("Account")
            .field("name", &self.name)
            .field("uuid", &self.uuid)
            .field("access_token", &redact(&self.access_token))
            .field("refresh_token", &redact(&self.refresh_token))
            .field("login_at", &self.login_at)
            .finish()
    }
}

pub fn account_file() -> PathBuf {
    crate::paths::user_data().join("account-rs.json")
}

/// The Electron launcher's file (encrypted with safeStorage), removed on logout too.
pub fn electron_account_file() -> PathBuf {
    crate::paths::user_data().join("account.json")
}

pub fn load() -> Option<Account> {
    load_from(&account_file())
}

pub fn save(account: &Account) -> std::io::Result<()> {
    save_to(&account_file(), account)
}

/// After a refresh: saves `fresh` only if the file still holds `previous` (same uuid and refresh token).
/// Ok(false): the player was logged out meanwhile (an admin logout must stick, so nothing is written back).
/// Ok(true) without writing: another login or refresh saved a newer account meanwhile, keep that one.
pub fn save_if_unchanged(previous: &Account, fresh: &Account) -> std::io::Result<bool> {
    save_if_unchanged_to(&account_file(), previous, fresh)
}

/// Forgets the account in both launchers (an admin logout or the player's choice must stick).
pub fn logout() {
    let _guard = lock();
    let _ = fs::remove_file(account_file());
    let _ = fs::remove_file(electron_account_file());
}

pub fn save_if_unchanged_to(path: &Path, previous: &Account, fresh: &Account) -> std::io::Result<bool> {
    let _guard = lock();
    let Some(current) = load_from(path) else {
        return Ok(false);
    };
    if current.uuid == previous.uuid && current.refresh_token == previous.refresh_token {
        save_locked(path, fresh)?;
    }
    Ok(true)
}

pub fn load_from(path: &Path) -> Option<Account> {
    let text = fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    let mut account = parse_fields(&v).ok()?;
    if v.get("dpapi").and_then(Value::as_bool) == Some(true) {
        account.refresh_token = unprotect(&account.refresh_token)?;
    } else if v.get("plain").and_then(Value::as_bool) != Some(true) {
        // Unknown encryption (e.g. Electron's safeStorage): unusable here.
        return None;
    }
    Some(account)
}

pub fn save_to(path: &Path, account: &Account) -> std::io::Result<()> {
    let _guard = lock();
    save_locked(path, account)
}

fn save_locked(path: &Path, account: &Account) -> std::io::Result<()> {
    let mut data = json!({ "name": account.name, "uuid": account.uuid });
    if let Some(at) = account.login_at {
        data["loginAt"] = json!(at);
    }
    match protect(&account.refresh_token) {
        Some(sealed) => {
            data["refreshToken"] = json!(sealed);
            data["dpapi"] = json!(true);
        }
        None => {
            data["refreshToken"] = json!(account.refresh_token);
            data["plain"] = json!(true);
        }
    }
    write_private(path, data.to_string().as_bytes())
}

/// Writes to a temp file (0600 on Linux) then renames, so a crash never leaves half an account.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // A unique temp name: another process (--import-account) may be writing at the same time.
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}-{}.tmp", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    let tmp = PathBuf::from(tmp);
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let result = (|| {
        let mut f = opts.open(&tmp)?;
        // The temp file may predate us with wider permissions: mode() only applies on creation.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// {name, uuid, loginAt, refreshToken} with the checks the import needs (refreshToken as stored).
fn parse_fields(v: &Value) -> Result<Account, String> {
    let text = |key: &str| v.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty());
    let name = text("name").ok_or("name manquant")?;
    let uuid = text("uuid").ok_or("uuid manquant")?;
    // A Minecraft profile id: 32 hex digits, dashes allowed.
    let hex_digits = uuid.chars().filter(char::is_ascii_hexdigit).count();
    if hex_digits != 32 || !uuid.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err("uuid invalide".into());
    }
    let refresh_token = text("refreshToken").ok_or("refreshToken manquant")?;
    let login_at = match v.get("loginAt") {
        None | Some(Value::Null) => None,
        Some(n) => Some(n.as_u64().or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64)).ok_or("loginAt invalide")?),
    };
    Ok(Account {
        name: name.to_string(),
        uuid: uuid.to_string(),
        access_token: String::new(),
        refresh_token: refresh_token.to_string(),
        login_at,
    })
}

/// `atm-launcher --import-account`: the Electron bridge writes one JSON line {name, uuid, loginAt, refreshToken}
/// on stdin (the decrypted account). Returns the process exit code: 0 saved, 1 refused.
pub fn import_from_stdin() -> i32 {
    let stdin = std::io::stdin();
    match import_from(&mut stdin.lock(), &account_file()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("Import du compte impossible: {e}");
            1
        }
    }
}

pub fn import_from(input: &mut impl BufRead, path: &Path) -> Result<(), String> {
    let mut line = String::new();
    input.read_line(&mut line).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(line.trim()).map_err(|_| "JSON invalide".to_string())?;
    let account = parse_fields(&v)?;
    save_to(path, &account).map_err(|e| format!("écriture du compte impossible ({e})"))
}

// ---------------------------------------------------------------------------
// DPAPI (Windows): base64 of CryptProtectData for the current user
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn protect(plain: &str) -> Option<String> {
    use base64::Engine;
    let sealed = dpapi(plain.as_bytes(), true)?;
    Some(base64::engine::general_purpose::STANDARD.encode(sealed))
}

#[cfg(windows)]
fn unprotect(sealed: &str) -> Option<String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD.decode(sealed).ok()?;
    String::from_utf8(dpapi(&bytes, false)?).ok()
}

#[cfg(windows)]
fn dpapi(input: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    let data_in = CRYPT_INTEGER_BLOB { cbData: u32::try_from(input.len()).ok()?, pbData: input.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    // SAFETY: data_in points to `input` for the whole call; DPAPI allocates `out` with LocalAlloc, freed below.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(&data_in, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&data_in, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Some(bytes)
    }
}

#[cfg(not(windows))]
fn protect(_plain: &str) -> Option<String> {
    None
}

#[cfg(not(windows))]
fn unprotect(_sealed: &str) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("atm-account-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn sample() -> Account {
        Account {
            name: "Steve".into(),
            uuid: "0123456789abcdef0123456789abcdef".into(),
            access_token: "not-saved".into(),
            refresh_token: "M.R3_BAY.secret".into(),
            login_at: Some(1_765_000_000_000),
        }
    }

    #[test]
    fn roundtrip() {
        let dir = temp_dir("roundtrip");
        let file = dir.join("account-rs.json");
        save_to(&file, &sample()).unwrap();
        let loaded = load_from(&file).unwrap();
        assert_eq!(loaded, Account { access_token: String::new(), ..sample() });
        let raw: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert!(raw.get("accessToken").is_none() && raw.get("access_token").is_none());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(raw["plain"], json!(true));
            assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "temp file left behind");
        // No loginAt: still loads.
        save_to(&file, &Account { login_at: None, ..sample() }).unwrap();
        assert_eq!(load_from(&file).unwrap().login_at, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn electron_encrypted_file_is_ignored() {
        let dir = temp_dir("electron");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("account.json");
        fs::write(&file, r#"{"name":"Steve","uuid":"0123456789abcdef0123456789abcdef","loginAt":1,"refreshToken":"djEw..."}"#).unwrap();
        assert!(load_from(&file).is_none());
        assert!(load_from(&dir.join("missing.json")).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn import() {
        let dir = temp_dir("import");
        let file = dir.join("account-rs.json");
        let line = b"{\"name\":\"Alex\",\"uuid\":\"fedcba9876543210fedcba9876543210\",\"loginAt\":1765000000000,\"refreshToken\":\"tok\"}\n";
        import_from(&mut &line[..], &file).unwrap();
        let a = load_from(&file).unwrap();
        assert_eq!((a.name.as_str(), a.refresh_token.as_str(), a.login_at), ("Alex", "tok", Some(1_765_000_000_000)));

        // Dashed uuid accepted.
        let line = b"{\"name\":\"Alex\",\"uuid\":\"fedcba98-7654-3210-fedc-ba9876543210\",\"refreshToken\":\"tok\"}\n";
        import_from(&mut &line[..], &file).unwrap();

        const U: &str = "fedcba9876543210fedcba9876543210";
        let cases: Vec<(String, &str)> = vec![
            ("not json".into(), "JSON invalide"),
            (format!(r#"{{"name":"","uuid":"{U}","refreshToken":"t"}}"#), "name manquant"),
            (r#"{"name":"A","uuid":"zz","refreshToken":"t"}"#.into(), "uuid invalide"),
            (r#"{"name":"A","uuid":"-","refreshToken":"t"}"#.into(), "uuid invalide"),
            (r#"{"name":"A","uuid":"abcd","refreshToken":"t"}"#.into(), "uuid invalide"),
            (format!(r#"{{"name":"A","uuid":"{U}"}}"#), "refreshToken manquant"),
            (format!(r#"{{"name":"A","uuid":"{U}","refreshToken":"t","loginAt":"x"}}"#), "loginAt invalide"),
            (String::new(), "JSON invalide"),
        ];
        for (bad, why) in cases {
            assert_eq!(import_from(&mut bad.as_bytes(), &dir.join("bad.json")).unwrap_err(), why, "{bad}");
        }
        assert!(!dir.join("bad.json").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_saves_never_corrupt() {
        let dir = temp_dir("concurrent");
        let file = dir.join("account-rs.json");
        for round in 0..50 {
            let threads: Vec<_> = (0..4)
                .map(|i| {
                    let file = file.clone();
                    std::thread::spawn(move || {
                        let a = Account { refresh_token: "x".repeat(1 + i * 300 + round), ..sample() };
                        save_to(&file, &a)
                    })
                })
                .collect();
            for t in threads {
                t.join().unwrap().unwrap();
            }
            assert!(load_from(&file).is_some(), "round {round}");
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "temp files left behind");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_failure_is_reported() {
        let dir = temp_dir("savefail");
        fs::create_dir_all(&dir).unwrap();
        let not_a_dir = dir.join("file");
        fs::write(&not_a_dir, "x").unwrap();
        assert!(save_to(&not_a_dir.join("account-rs.json"), &sample()).is_err());
        let line = br#"{"name":"A","uuid":"fedcba9876543210fedcba9876543210","refreshToken":"t"}"#;
        assert!(import_from(&mut &line[..], &not_a_dir.join("a.json")).unwrap_err().starts_with("écriture du compte impossible"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_if_unchanged_respects_logout_and_newer_saves() {
        let dir = temp_dir("unchanged");
        let file = dir.join("account-rs.json");
        let old = sample();
        let fresh = Account { refresh_token: "NEW".into(), ..sample() };
        // Logged out during the refresh: nothing written back.
        assert!(!save_if_unchanged_to(&file, &old, &fresh).unwrap());
        assert!(!file.exists());
        // Normal case: replaced.
        save_to(&file, &old).unwrap();
        assert!(save_if_unchanged_to(&file, &old, &fresh).unwrap());
        assert_eq!(load_from(&file).unwrap().refresh_token, "NEW");
        // Someone saved a newer account meanwhile: kept.
        let other = Account { refresh_token: "OTHER".into(), ..sample() };
        assert!(save_if_unchanged_to(&file, &old, &other).unwrap());
        assert_eq!(load_from(&file).unwrap().refresh_token, "NEW");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn debug_hides_tokens() {
        let text = format!("{:?}", sample());
        assert!(text.contains("Steve") && text.contains("<redacted>"));
        assert!(!text.contains("secret") && !text.contains("not-saved"));
    }
}
