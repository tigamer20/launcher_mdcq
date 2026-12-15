//! Launcher self-update from GitHub Releases (port of updater.js and the update parts of main.js).
//!
//! From 2.0.0 every release carries the Rust launcher as one file per OS (see .github/workflows/release.yml):
//!   atm-launcher-windows.exe (+ .sha256)   atm-launcher-linux (+ .sha256)
//! ATM-Setup.exe and ATM-Launcher.AppImage are the same two binaries under the download-page names (the exe is its
//! own installer, see install.rs; the Linux one is the raw ELF binary, not a real AppImage).
//!
//! An update downloads the binary next to the running one, checks its SHA-256, then swaps the files:
//!   Windows: the running exe is renamed to "<exe>.old" (Windows allows it), the new file takes its name, the new
//!            exe is started with --updated and deletes "<exe>.old" (cleanup_old()).
//!   Linux:   the new file is renamed over the old one (atomic; the running process keeps its open copy).
//!
//! The interface's job (like main.js): startup_check() in the startup update window, then every 8 minutes
//! (first after 5) look_for_launcher_update() to show the "Redémarrer" button.
use crate::download::{self, Task};
use crate::http::{self, Result};
use crate::progress::{Progress, Tracker};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// While the launcher stays open: first look 5 minutes after opening, then every 8 minutes (main.js).
pub const FIRST_CHECK_AFTER: Duration = Duration::from_secs(5 * 60);
pub const CHECK_EVERY: Duration = Duration::from_secs(8 * 60);
/// The startup window gives GitHub 10 seconds (withTimeout in main.js).
pub const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);

const MANUAL_UPDATE: &str =
    "Cette mise à jour doit être installée à la main depuis la page de téléchargement du launcher ATM.";
const CORRUPTED: &str = "Mise à jour corrompue, réessaie plus tard.";

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Asset {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Release {
    #[serde(default)]
    pub tag_name: String,
    /// GitHub release title, e.g. "v1.0.0 - Sweet Minecraft Treat"
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub assets: Vec<Asset>,
}

/// Newer versions found: each a release or None (checkForUpdates' { official, beta }).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub official: Option<Release>,
    pub beta: Option<Release>,
}

/// "v1.2.0-dev" -> "1.2.0-dev"
pub fn version_of(release: &Release) -> &str {
    release.tag_name.strip_prefix('v').unwrap_or(&release.tag_name)
}

/// "v1.0.0 - Sweet Minecraft Treat" (the GitHub release title), or "v1.0.0" for older releases.
pub fn label_of(release: &Release) -> String {
    let title = release.name.as_deref().unwrap_or("");
    let title = title.strip_suffix(" (dev)").unwrap_or(title);
    if title.contains(" - ") { title.to_string() } else { format!("v{}", version_of(release)) }
}

/// ^v\d+\.\d+\.\d+(-dev)?$
pub fn is_release_tag(tag: &str) -> bool {
    let Some(rest) = tag.strip_prefix('v') else { return false };
    let rest = rest.strip_suffix("-dev").unwrap_or(rest);
    let parts: Vec<&str> = rest.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// The selection rules of checkForUpdates, on the release list GitHub returned (newest first).
/// force: also return the latest official version when it is not newer (leaving the beta).
pub fn select(releases: &[Release], current: &str, beta: bool, force: bool) -> Found {
    let list: Vec<&Release> = releases.iter().filter(|r| !r.draft && is_release_tag(&r.tag_name)).collect();
    let official = list.iter().find(|r| !r.prerelease).copied();
    let dev = list.iter().find(|r| r.prerelease).copied();
    let newer = crate::semver::is_newer;
    Found {
        official: official.filter(|o| force || newer(version_of(o), current)).cloned(),
        beta: dev
            .filter(|d| {
                beta && newer(version_of(d), current) && official.is_none_or(|o| newer(version_of(d), version_of(o)))
            })
            .cloned(),
    }
}

fn github_json<T: serde::de::DeserializeOwned>(url: &str, timeout: Option<Duration>) -> Result<T> {
    let mut req = http::api().get(url).header("Accept", "application/vnd.github+json").header("Cache-Control", "no-store");
    if let Some(t) = timeout {
        req = req.config().timeout_global(Some(t)).build();
    }
    let mut res = req.call().map_err(|e| -> http::Error {
        if matches!(e, ureq::Error::Timeout(_)) { "GitHub ne répond pas".into() } else { e.into() }
    })?;
    let status = res.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("GitHub HTTP {status}").into());
    }
    Ok(res.body_mut().with_config().limit(16 * 1024 * 1024).read_json()?)
}

/// Looks for newer versions of the launcher (checkForUpdates in updater.js).
/// beta is only filled when beta updates are on and the dev version is newer than everything else.
pub fn check_for_updates(repo: &str, current: &str, beta: bool, force: bool) -> Result<Found> {
    check_for_updates_within(repo, current, beta, force, None)
}

fn check_for_updates_within(repo: &str, current: &str, beta: bool, force: bool, timeout: Option<Duration>) -> Result<Found> {
    if repo.is_empty() {
        return Ok(Found::default());
    }
    let url = format!("{}/repos/{repo}/releases?per_page=30", crate::config::github_api());
    let releases: Vec<Release> = github_json(&url, timeout)?;
    Ok(select(&releases, current, beta, force))
}

// ---------------------------------------------------------------------------
// Assets and checksums
// ---------------------------------------------------------------------------

/// Name of the Rust launcher asset for an OS (std::env::consts::OS), None where there is none (macOS).
pub fn asset_name(os: &str) -> Option<&'static str> {
    match os {
        "windows" => Some("atm-launcher-windows.exe"),
        "linux" => Some("atm-launcher-linux"),
        _ => None,
    }
}

/// The binary for `os` and its .sha256 in `release`. Releases before 2.0.0 only have the Electron files: None.
pub fn pick_assets<'a>(release: &'a Release, os: &str) -> Option<(&'a Asset, &'a Asset)> {
    let name = asset_name(os)?;
    let checksum = format!("{name}.sha256");
    let binary = release.assets.iter().find(|a| a.name == name)?;
    let sum = release.assets.iter().find(|a| a.name == checksum)?;
    Some((binary, sum))
}

/// Reads "<hex>  <name>" (sha256sum format, also "<hex> *<name>" or just "<hex>"), like parseSha256 in bridge.js.
/// When the file names another file than `name`, it is refused.
pub fn parse_sha256(text: &str, name: Option<&str>) -> Result<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let (hex, rest) = match line.find(char::is_whitespace) {
        Some(i) => (&line[..i], line[i..].trim()),
        None => (line, ""),
    };
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Somme SHA-256 de la mise à jour illisible.".into());
    }
    let file = rest.strip_prefix('*').unwrap_or(rest).trim();
    if let Some(name) = name {
        if !file.is_empty() && file != name {
            return Err(format!("Somme SHA-256 pour un autre fichier ({file}).").into());
        }
    }
    Ok(hex.to_ascii_lowercase())
}

// ---------------------------------------------------------------------------
// Installing an update
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum Phase {
    Preparing,
    Downloading(Progress),
    /// Checking the file and putting it in place.
    Installing,
}

/// What the update window shows (the updater-state messages of main.js).
#[derive(Clone, Debug)]
pub struct UpdateState {
    pub version: String,
    /// "beta" or "official"
    pub channel: &'static str,
    pub label: String,
    pub phase: Phase,
}

pub type OnUpdate<'a> = &'a (dyn Fn(UpdateState) + Sync);

/// The file an update replaces: the AppImage when we run inside one, else the running exe.
/// Linux adds " (deleted)" to /proc/self/exe once the file was replaced: it is removed.
pub fn target_for(current_exe: &Path, appimage: Option<&Path>, appdir: Option<&Path>) -> PathBuf {
    if let Some(image) = appimage.filter(|p| !p.as_os_str().is_empty()) {
        // $APPIMAGE is inherited by child processes: only trust it when this exe runs from the AppImage mount.
        let inside = match appdir.filter(|p| !p.as_os_str().is_empty()) {
            Some(dir) => current_exe.starts_with(dir),
            None => current_exe.to_string_lossy().contains("/.mount_"),
        };
        if inside || current_exe == image {
            return image.to_path_buf();
        }
    }
    let s = current_exe.to_string_lossy();
    match s.strip_suffix(" (deleted)") {
        Some(clean) => PathBuf::from(clean),
        None => current_exe.to_path_buf(),
    }
}

/// The launcher file of this process (what an update replaces and what a restart starts).
pub fn current_target() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let env_path = |k: &str| std::env::var_os(k).map(PathBuf::from);
    Ok(target_for(&exe, env_path("APPIMAGE").as_deref(), env_path("APPDIR").as_deref()))
}

fn sibling(target: &Path, suffix: &str) -> PathBuf {
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "atm-launcher".into());
    let dir = target.parent().unwrap_or(Path::new("."));
    if cfg!(windows) { dir.join(format!("{name}{suffix}")) } else { dir.join(format!(".{name}{suffix}")) }
}

/// Downloads `binary` to `dest` and checks it against the SHA-256 in `checksum`. Removes `dest` when it is wrong.
pub fn download_verified(
    binary: &Asset,
    checksum: &Asset,
    dest: &Path,
    on_progress: &(dyn Fn(Progress) + Sync),
) -> Result<()> {
    let text = http::get_bytes(&checksum.browser_download_url, 64 * 1024)?;
    let expected = parse_sha256(&String::from_utf8_lossy(&text), Some(&binary.name))?;
    let _ = fs::remove_file(dest);
    let tracker = Mutex::new((Tracker::new(), 0i64));
    let total = binary.size;
    let on_bytes = |n: i64| {
        let mut g = tracker.lock().unwrap_or_else(|e| e.into_inner());
        g.1 = (g.1 + n).max(0);
        let done = g.1 as u64;
        let files_done = usize::from(total > 0 && done >= total);
        let p = g.0.update(done, total.max(done), files_done, 1);
        drop(g);
        on_progress(p);
    };
    let task = Task { url: binary.browser_download_url.clone(), dest: dest.to_path_buf(), sha1: None, size: Some(binary.size), executable: true };
    // A cancelled game installation must not block the update; an installation running now keeps its state.
    let own_control = !crate::control::state().active;
    if own_control {
        crate::control::begin();
    }
    let result = download::download_one(&task, &on_bytes);
    if own_control {
        crate::control::end();
    }
    result?;
    if !download::sha256_file(dest).is_ok_and(|h| h == expected) {
        let _ = fs::remove_file(dest);
        return Err(CORRUPTED.into());
    }
    Ok(())
}

/// Windows: rename the running exe to "<exe>.old", put the new file in its place. Everything is put back on failure.
pub fn swap_windows(exe: &Path, new_file: &Path) -> std::io::Result<()> {
    let mut old = old_path(exe);
    if fs::remove_file(&old).is_err() && old.exists() {
        // An older backup is still in use: use a process-specific name.
        old = PathBuf::from(format!("{}.{}.old", exe.display(), std::process::id()));
        let _ = fs::remove_file(&old);
    }
    rename_retry(exe, &old)?;
    if let Err(e) = rename_retry(new_file, exe) {
        if let Err(rollback) = rename_retry(&old, exe) {
            return Err(std::io::Error::new(
                rollback.kind(),
                format!("{e}; rollback failed, previous launcher remains at {}: {rollback}", old.display()),
            ));
        }
        return Err(e);
    }
    Ok(())
}

fn rename_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && Instant::now() < deadline => std::thread::sleep(Duration::from_millis(500)),
            Err(e) => return Err(e),
        }
    }
}

/// Linux: chmod 755 then rename over the target (atomic, same folder).
pub fn swap_unix(target: &Path, new_file: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(new_file, fs::Permissions::from_mode(0o755))?;
    }
    fs::rename(new_file, target)
}

fn old_path(exe: &Path) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(".old");
    PathBuf::from(s)
}

/// Installs `release` (installUpdate). Returns the launcher file to start: the caller shows "restarting", then
/// calls relaunch(&path, &["--updated"]) and exits (main.js waited 800 ms so the player sees it).
pub fn install_update(release: &Release, on_progress: OnUpdate) -> Result<PathBuf> {
    let state = |phase: Phase| UpdateState {
        version: version_of(release).to_string(),
        channel: if release.prerelease { "beta" } else { "official" },
        label: label_of(release),
        phase,
    };
    on_progress(state(Phase::Preparing));
    let Some((binary, checksum)) = pick_assets(release, std::env::consts::OS) else {
        return Err(MANUAL_UPDATE.into());
    };
    let target = current_target()?;
    let tmp = sibling(&target, ".update");
    download_verified(binary, checksum, &tmp, &|p| on_progress(state(Phase::Downloading(p))))?;
    on_progress(state(Phase::Installing));
    let swapped = if cfg!(windows) { swap_windows(&target, &tmp) } else { swap_unix(&target, &tmp) };
    if let Err(e) = swapped {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Impossible de remplacer le launcher ({e}).").into());
    }
    Ok(target)
}

/// Starts the launcher file `exe` (detached). The caller then exits.
pub fn relaunch(exe: &Path, args: &[&str]) -> std::io::Result<()> {
    let mut cmd = std::process::Command::new(exe);
    cmd.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd.spawn().map(|_| ())
}

/// app.relaunch(): starts this launcher again (the caller exits). Used by leave-beta and check-updates-now.
pub fn relaunch_self() -> Result<()> {
    Ok(relaunch(&current_target()?, &[])?)
}

/// Deletes what an update or the Electron bridge left next to the launcher: "<exe>.old" (locked until the previous
/// process exits, hence the retries) and unfinished downloads. Runs on a background thread; returns at once.
pub fn cleanup_old() {
    let Ok(target) = current_target() else { return };
    let Some(dir) = target.parent().map(Path::to_path_buf) else { return };
    std::thread::spawn(move || {
        for _ in 0..40 {
            if cleanup_old_in(&dir, &target) == 0 {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// One pass of cleanup_old in `dir`. Returns how many files could not be removed yet.
pub fn cleanup_old_in(dir: &Path, own: &Path) -> usize {
    // Never remove a rollback copy if a failed swap left the launcher name missing.
    if !own.exists() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else { return 0 };
    let name = own.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lower_name = name.to_ascii_lowercase();
    let old_prefix = format!("{lower_name}.");
    let update_tmp = sibling(own, ".update").file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let update_new = sibling(own, ".new").file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let migrating_prefix = format!(".{lower_name}.migrating-");
    let mut left = 0;
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let lower = file.to_ascii_lowercase();
        let own_old = lower == format!("{lower_name}.old")
            || lower.strip_prefix(&old_prefix).and_then(|tail| tail.strip_suffix(".old"))
                .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()));
        let migrating = lower.strip_prefix(&migrating_prefix)
            .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()));
        let ours = own_old
            || (!update_tmp.is_empty() && (file == update_tmp || file == format!("{update_tmp}.part")))
            || (!update_new.is_empty() && file.eq_ignore_ascii_case(&update_new))
            || migrating;
        if !ours || !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        if fs::remove_file(entry.path()).is_err() {
            left += 1;
        }
    }
    left
}

// ---------------------------------------------------------------------------
// Beta logic (main.js: beta-check-key, beta-set, leave-beta, startupUpdate, lookForLauncherUpdate)
// ---------------------------------------------------------------------------

/// "npm start" never updated itself: debug builds don't either, unless ATM_FORCE_UPDATER is set.
pub fn updates_enabled() -> bool {
    !cfg!(debug_assertions) || std::env::var_os("ATM_FORCE_UPDATER").is_some_and(|v| !v.is_empty())
}

fn beta_key(settings: &Value) -> &str {
    settings.pointer("/beta/key").and_then(Value::as_str).unwrap_or("")
}

/// Beta updates are on and a key is set.
pub fn beta_enabled(settings: &Value) -> bool {
    settings.pointer("/beta/enabled").and_then(Value::as_bool).unwrap_or(false) && !beta_key(settings).is_empty()
}

/// The beta version the player said no to (asked once per beta version).
pub fn declined_beta(settings: &Value) -> Option<&str> {
    settings.get("declinedBeta").and_then(Value::as_str)
}

/// The website says if a beta key is right (POST api/beta/check). Errors in French, like main.js.
pub fn check_beta_key(key: &str) -> Result<bool> {
    let (status, data) = http::post_json(&crate::config::server("api/beta/check"), &json!({ "key": key }))?;
    if !(200..300).contains(&status) {
        let msg = data.get("error").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("Erreur {status}"));
        return Err(msg.into());
    }
    Ok(data.get("valid").and_then(Value::as_bool).unwrap_or(false))
}

/// beta-check-key: (valid, error message). Never fails.
pub fn check_beta_key_for_ui(key: &str) -> (bool, Option<String>) {
    match check_beta_key(key.trim()) {
        Ok(valid) => (valid, None),
        Err(e) => (false, Some(format!("Vérification impossible: {e}"))),
    }
}

/// The settings changes of beta-set: turning the beta on asks again for the current beta.
pub fn beta_set_changes(enabled: bool, key: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("beta".into(), json!({ "enabled": enabled, "key": key.trim() }));
    if enabled {
        m.insert("declinedBeta".into(), Value::Null);
    }
    m
}

pub fn set_beta(enabled: bool, key: &str) -> std::io::Result<()> {
    crate::settings::save(&beta_set_changes(enabled, key))
}

/// "Plus tard" on the beta offer: not asked again for this version.
pub fn decline_beta(version: &str) -> std::io::Result<()> {
    let mut m = Map::new();
    m.insert("declinedBeta".into(), json!(version));
    crate::settings::save(&m)
}

/// The settings changes of leave-beta: beta updates off, and the next start reinstalls the latest official version
/// even though it is older than this beta.
pub fn leave_beta_changes(settings: &Value) -> Map<String, Value> {
    let mut beta = settings.get("beta").cloned().filter(Value::is_object).unwrap_or_else(|| json!({ "key": "" }));
    if let Some(b) = beta.as_object_mut() {
        b.insert("enabled".into(), json!(false));
    }
    let mut m = Map::new();
    m.insert("beta".into(), beta);
    m.insert("reinstallOfficial".into(), json!(true));
    m
}

/// "Revenir à la version publique". The interface refuses while the game or an installation runs (main.js returned
/// false then), and calls relaunch_self() + exits on success.
pub fn leave_beta() -> std::io::Result<()> {
    crate::settings::save(&leave_beta_changes(&crate::settings::load()))
}

/// What the startup check looks for: (beta, leaving). check_key asks the website; when it fails (website down) the
/// player's choice is kept.
pub fn startup_inputs(settings: &Value, check_key: impl FnOnce(&str) -> Result<bool>) -> (bool, bool) {
    let mut beta = beta_enabled(settings);
    if beta {
        beta = check_key(beta_key(settings)).unwrap_or(true);
    }
    let leaving = settings.get("reinstallOfficial").and_then(Value::as_bool).unwrap_or(false);
    (beta && !leaving, leaving)
}

/// Result of the startup check. When beta_offer is set, the window asks "beta or not" first: accept -> install it,
/// refuse -> decline_beta(version) then install `official` if any.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StartupCheck {
    pub official: Option<Release>,
    pub beta_offer: Option<Release>,
}

impl StartupCheck {
    /// The release to install once the player answered (accepted_beta is ignored without a beta offer).
    pub fn target(&self, accepted_beta: bool) -> Option<&Release> {
        match &self.beta_offer {
            Some(b) if accepted_beta => Some(b),
            _ => self.official.as_ref(),
        }
    }
}

/// Filters a check result by declinedBeta (the part of startupUpdate after checkForUpdates).
pub fn startup_choice(found: Found, declined: Option<&str>) -> StartupCheck {
    let beta_offer = found.beta.filter(|b| Some(version_of(b)) != declined);
    StartupCheck { official: found.official, beta_offer }
}

/// The check of the startup update window (startupUpdate up to the beta question). Blocking: run it on a thread.
pub fn startup_check() -> Result<StartupCheck> {
    if !updates_enabled() {
        return Ok(StartupCheck::default());
    }
    let settings = crate::settings::load();
    let (beta, leaving) = startup_inputs(&settings, check_beta_key);
    if leaving {
        let mut m = Map::new();
        m.insert("reinstallOfficial".into(), json!(false)); // asked once
        let _ = crate::settings::save(&m);
    }
    let mut found = check_for_updates_within(
        &crate::config::get().update_repo,
        crate::config::VERSION,
        beta,
        leaving,
        Some(STARTUP_TIMEOUT),
    )?;
    if !leaving {
        found.official = found.official.filter(|r| pick_assets(r, std::env::consts::OS).is_some());
        found.beta = found.beta.filter(|r| pick_assets(r, std::env::consts::OS).is_some());
    }
    Ok(startup_choice(found, declined_beta(&settings)))
}

/// lookForLauncherUpdate's choice: the beta unless declined, else the official version.
pub fn announced_target<'a>(found: &'a Found, declined: Option<&str>) -> Option<&'a Release> {
    match &found.beta {
        Some(b) if Some(version_of(b)) != declined => Some(b),
        _ => found.official.as_ref(),
    }
}

/// A version to announce with the "Redémarrer" button: (version, label).
#[derive(Clone, Debug, PartialEq)]
pub struct Announcement {
    pub version: String,
    pub label: String,
}

/// lookForLauncherUpdate: Some once per new version found (`announced` remembers it), None otherwise
/// (nothing new, GitHub unreachable, or updates disabled in a debug build).
pub fn look_for_launcher_update(announced: &mut Option<String>) -> Option<Announcement> {
    if !updates_enabled() {
        return None;
    }
    let settings = crate::settings::load();
    let mut found = check_for_updates(&crate::config::get().update_repo, crate::config::VERSION, beta_enabled(&settings), false).ok()?;
    found.official = found.official.filter(|r| pick_assets(r, std::env::consts::OS).is_some());
    found.beta = found.beta.filter(|r| pick_assets(r, std::env::consts::OS).is_some());
    next_announcement(&found, declined_beta(&settings), announced)
}

pub fn next_announcement(found: &Found, declined: Option<&str>, announced: &mut Option<String>) -> Option<Announcement> {
    let target = announced_target(found, declined)?;
    let version = version_of(target).to_string();
    if announced.as_deref() == Some(version.as_str()) {
        return None;
    }
    *announced = Some(version.clone());
    Some(Announcement { version, label: label_of(target) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<Release> {
        // Same shape as GET /repos/{repo}/releases (newest first), extra fields ignored.
        serde_json::from_str(
            r#"[
            {"tag_name":"v2.1.0-dev","name":"v2.1.0 - Test (dev)","draft":false,"prerelease":true,"id":9,
             "assets":[{"name":"atm-launcher-windows.exe","browser_download_url":"https://x/w","size":10},
                       {"name":"atm-launcher-windows.exe.sha256","browser_download_url":"https://x/ws","size":1}]},
            {"tag_name":"v3.0.0","draft":true,"prerelease":false,"assets":[]},
            {"tag_name":"nightly","draft":false,"prerelease":false,"assets":[]},
            {"tag_name":"v2.0.0","name":"v2.0.0 - Renaissance","draft":false,"prerelease":false,
             "assets":[{"name":"atm-launcher-linux","browser_download_url":"https://x/l","size":20},
                       {"name":"atm-launcher-linux.sha256","browser_download_url":"https://x/ls","size":1},
                       {"name":"atm-launcher-windows.exe","browser_download_url":"https://x/w2","size":30},
                       {"name":"atm-launcher-windows.exe.sha256","browser_download_url":"https://x/w2s","size":1},
                       {"name":"ATM-Setup.exe","browser_download_url":"https://x/s","size":30}]},
            {"tag_name":"v1.5.0","name":"v1.5.0","draft":false,"prerelease":false,
             "assets":[{"name":"ATM-Setup.exe","browser_download_url":"https://x/old","size":90000000}]}
        ]"#,
        )
        .unwrap()
    }

    #[test]
    fn tags() {
        assert!(is_release_tag("v1.2.3"));
        assert!(is_release_tag("v10.0.12-dev"));
        assert!(!is_release_tag("1.2.3"));
        assert!(!is_release_tag("v1.2"));
        assert!(!is_release_tag("v1.2.3-beta"));
        assert!(!is_release_tag("v1.2.x"));
        assert!(!is_release_tag("v1..3"));
    }

    #[test]
    fn selection() {
        let r = fixture();
        let tag = |o: &Option<Release>| o.as_ref().map(|r| r.tag_name.clone());
        // Drafts and odd tags are ignored; official = newest non-prerelease.
        let f = select(&r, "1.5.0", false, false);
        assert_eq!(tag(&f.official).as_deref(), Some("v2.0.0"));
        assert_eq!(f.beta, None);
        // Beta only when asked and newer than both the current and the official versions.
        let f = select(&r, "1.5.0", true, false);
        assert_eq!(tag(&f.beta).as_deref(), Some("v2.1.0-dev"));
        // Up to date: nothing, unless forced (leaving the beta).
        let f = select(&r, "2.0.0", false, false);
        assert_eq!(f, Found::default());
        let f = select(&r, "2.1.0-dev", false, true);
        assert_eq!(tag(&f.official).as_deref(), Some("v2.0.0"));
        // Running the beta itself: no beta offer.
        assert_eq!(select(&r, "2.1.0-dev", true, false).beta, None);
        // The official 2.1.0 beats 2.1.0-dev.
        let mut r2 = r.clone();
        r2.insert(0, Release { tag_name: "v2.1.0".into(), ..Default::default() });
        let f = select(&r2, "2.0.0", true, false);
        assert_eq!(tag(&f.official).as_deref(), Some("v2.1.0"));
        assert_eq!(f.beta, None);
        assert_eq!(select(&[], "1.0.0", true, true), Found::default());
    }

    #[test]
    fn labels() {
        let r = fixture();
        assert_eq!(label_of(&r[0]), "v2.1.0 - Test");
        assert_eq!(label_of(&r[3]), "v2.0.0 - Renaissance");
        assert_eq!(label_of(&r[4]), "v1.5.0");
        assert_eq!(version_of(&r[0]), "2.1.0-dev");
    }

    #[test]
    fn assets_per_platform() {
        let r = fixture();
        let (bin, sum) = pick_assets(&r[3], "linux").unwrap();
        assert_eq!((bin.browser_download_url.as_str(), sum.browser_download_url.as_str()), ("https://x/l", "https://x/ls"));
        let (bin, _) = pick_assets(&r[3], "windows").unwrap();
        assert_eq!(bin.size, 30);
        assert!(pick_assets(&r[3], "macos").is_none());
        assert!(pick_assets(&r[0], "linux").is_none()); // no Linux binary in that release
        assert!(pick_assets(&r[4], "windows").is_none()); // Electron release: manual install
    }

    #[test]
    fn sha256_files() {
        let h = "A".repeat(64);
        let l = "a".repeat(64);
        assert_eq!(parse_sha256(&format!("{h}  atm-launcher-linux\n"), Some("atm-launcher-linux")).unwrap(), l);
        assert_eq!(parse_sha256(&format!("\r\n{h} *atm-launcher-windows.exe\r\n"), Some("atm-launcher-windows.exe")).unwrap(), l);
        assert_eq!(parse_sha256(&h, Some("x")).unwrap(), l);
        assert!(parse_sha256(&format!("{h}  other-file"), Some("atm-launcher-linux")).is_err());
        assert!(parse_sha256("abc  atm-launcher-linux", None).is_err());
        assert!(parse_sha256(&format!("{}  f", "g".repeat(64)), None).is_err());
        assert!(parse_sha256("", None).is_err());
    }

    #[test]
    fn targets() {
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(target_for(&p("/home/a/atm"), None, None), p("/home/a/atm"));
        assert_eq!(target_for(&p("/home/a/atm (deleted)"), None, None), p("/home/a/atm"));
        let img = p("/home/a/ATM-Launcher.AppImage");
        assert_eq!(target_for(&p("/tmp/.mount_ATMxyz/atm-launcher"), Some(&img), Some(&p("/tmp/.mount_ATMxyz"))), img);
        assert_eq!(target_for(&p("/tmp/.mount_ATMxyz/atm-launcher"), Some(&img), None), img);
        // Inherited $APPIMAGE (started by another AppImage): the running binary is replaced, not that file.
        assert_eq!(target_for(&p("/opt/atm"), Some(&img), Some(&p("/tmp/.mount_Other"))), p("/opt/atm"));
        assert_eq!(target_for(&img, Some(&img), None), img);
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("atm-updater-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn swaps_and_cleanup() {
        let d = temp("swap");
        let exe = d.join("ATM Launcher.exe");
        fs::write(&exe, "old").unwrap();
        fs::write(d.join("new"), "new").unwrap();
        swap_windows(&exe, &d.join("new")).unwrap();
        assert_eq!(fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(fs::read_to_string(d.join("ATM Launcher.exe.old")).unwrap(), "old");
        // A missing new file: everything is put back.
        assert!(swap_windows(&exe, &d.join("missing")).is_err());
        assert_eq!(fs::read_to_string(&exe).unwrap(), "new");

        fs::write(d.join("x.update"), "n2").unwrap();
        swap_unix(&d.join("x"), &d.join("x.update")).unwrap();
        assert_eq!(fs::read_to_string(d.join("x")).unwrap(), "n2");

        fs::write(d.join("keep.txt"), "").unwrap();
        fs::write(d.join("ATM Launcher.exe.123.old"), "").unwrap();
        fs::write(d.join("Other.exe.old"), "").unwrap();
        fs::write(sibling(&exe, ".update"), "").unwrap();
        assert_eq!(cleanup_old_in(&d, &exe), 0);
        let mut left: Vec<String> = fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, vec!["ATM Launcher.exe", "Other.exe.old", "keep.txt", "x"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn cleanup_keeps_rollback_when_launcher_is_missing() {
        let d = temp("missing-own");
        let exe = d.join("ATM Launcher.exe");
        fs::write(d.join("ATM Launcher.exe.old"), "previous").unwrap();
        assert_eq!(cleanup_old_in(&d, &exe), 0);
        assert!(d.join("ATM Launcher.exe.old").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn beta_rules() {
        let s = json!({ "beta": { "enabled": true, "key": "k" }, "declinedBeta": "2.1.0-dev" });
        assert!(beta_enabled(&s));
        assert!(!beta_enabled(&json!({ "beta": { "enabled": true, "key": "" } })));
        assert!(!beta_enabled(&json!({})));
        assert_eq!(startup_inputs(&s, |_| Ok(false)), (false, false));
        assert_eq!(startup_inputs(&s, |_| Err("down".into())), (true, false)); // website down: keep the choice
        let leaving = json!({ "beta": { "enabled": true, "key": "k" }, "reinstallOfficial": true });
        assert_eq!(startup_inputs(&leaving, |_| Ok(true)), (false, true));

        let r = fixture();
        let found = select(&r, "1.5.0", true, false);
        // Declined beta: not offered again, the official version is installed.
        let c = startup_choice(found.clone(), declined_beta(&s));
        assert_eq!(c.beta_offer, None);
        assert_eq!(c.target(true).map(|r| r.tag_name.as_str()), Some("v2.0.0"));
        let c = startup_choice(found.clone(), None);
        assert_eq!(c.target(true).map(|r| r.tag_name.as_str()), Some("v2.1.0-dev"));
        assert_eq!(c.target(false).map(|r| r.tag_name.as_str()), Some("v2.0.0"));

        let mut announced = None;
        let a = next_announcement(&found, None, &mut announced).unwrap();
        assert_eq!(a.version, "2.1.0-dev");
        assert_eq!(next_announcement(&found, None, &mut announced), None); // once per version
        assert_eq!(next_announcement(&found, Some("2.1.0-dev"), &mut announced).unwrap().version, "2.0.0");

        let m = beta_set_changes(true, " key ");
        assert_eq!(m["beta"], json!({ "enabled": true, "key": "key" }));
        assert_eq!(m["declinedBeta"], Value::Null);
        assert!(!beta_set_changes(false, "k").contains_key("declinedBeta"));
        let m = leave_beta_changes(&s);
        assert_eq!(m["beta"], json!({ "enabled": false, "key": "k" }));
        assert_eq!(m["reinstallOfficial"], json!(true));
    }

    /// A one-file HTTP server on 127.0.0.1 for the download test (serves each path in `files`, any number of times).
    fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                let _ = reader.read_line(&mut first);
                loop {
                    let mut l = String::new();
                    if reader.read_line(&mut l).unwrap_or(0) == 0 || l == "\r\n" {
                        break;
                    }
                }
                let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
                let mut s = stream;
                match files.iter().find(|(p, _)| *p == path) {
                    Some((_, body)) => {
                        let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                        let _ = s.write_all(body);
                    }
                    None => {
                        let _ = write!(s, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    }
                }
            }
        });
        format!("http://{addr}")
    }

    #[test]
    fn download_and_verify_with_fake_server() {
        use sha2::Digest;
        let body = b"new launcher binary".to_vec();
        let hex: String = sha2::Sha256::digest(&body).iter().map(|b| format!("{b:02x}")).collect();
        let base = serve(vec![
            ("/bin", body.clone()),
            ("/ok.sha256", format!("{hex}  atm-launcher-linux\n").into_bytes()),
            ("/bad.sha256", format!("{}  atm-launcher-linux\n", "0".repeat(64)).into_bytes()),
        ]);
        let d = temp("dl");
        let dest = d.join(".atm.update");
        let bin = Asset { name: "atm-launcher-linux".into(), browser_download_url: format!("{base}/bin"), size: body.len() as u64 };
        let ok = Asset { name: "atm-launcher-linux.sha256".into(), browser_download_url: format!("{base}/ok.sha256"), size: 0 };
        let bad = Asset { browser_download_url: format!("{base}/bad.sha256"), ..ok.clone() };
        let last = Mutex::new(0u64);
        download_verified(&bin, &ok, &dest, &|p| *last.lock().unwrap() = p.bytes_done).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body);
        assert_eq!(*last.lock().unwrap(), body.len() as u64);
        let err = download_verified(&bin, &bad, &dest, &|_| {}).unwrap_err().to_string();
        assert_eq!(err, CORRUPTED);
        assert!(!dest.exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    #[ignore] // needs the network: cargo test -- --ignored
    fn real_github() {
        let f = check_for_updates(&crate::config::get().update_repo, "0.0.1", true, false).unwrap();
        assert!(f.official.is_some());
    }
}
