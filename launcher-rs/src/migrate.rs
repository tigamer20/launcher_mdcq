//! Command-line switches and the clean-up after the switch from the Electron launcher (see src/main/bridge.js).
//!
//!   --import-account   bridge.js hands the Microsoft account on stdin (account.rs), then we exit. No window.
//!   --uninstall        Windows uninstaller (install.rs). [/S or --silent: no questions]
//!   --migrated         first start after bridge.js put this binary in place of the Electron one: remove what is
//!                      left of Electron, then the interface plays the rebirth animation (settings "rebirthPending").
//!   --updated          started by an update: only "<exe>.old" to delete (updater::cleanup_old, done on every start).
//! Started on Windows from outside the install folder (ATM-Setup.exe in Downloads) or with the old installer's
//! "/S --force-run": install.rs installs the launcher, starts the installed copy and this process exits.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What main() does after handle_args.
#[derive(Debug)]
pub enum Startup {
    /// Exit at once with this code (no window).
    Exit(i32),
    /// Open the launcher.
    Run(StartInfo),
}

#[derive(Debug, Default)]
pub struct StartInfo {
    /// Set on the first start after the Electron -> Rust switch (--migrated).
    pub migrated: Option<MigrationReport>,
    /// Started by an update (--updated).
    pub updated: bool,
}

/// What the --migrated clean-up did.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct MigrationReport {
    pub removed: Vec<PathBuf>,
    /// Paths that could not be removed (still in use, permissions...), with the reason.
    pub failed: Vec<(PathBuf, String)>,
    /// Windows: our own entry replaced Electron's in "Applications et fonctionnalités".
    pub uninstall_entry: bool,
    pub rebirth_pending: bool,
}

fn has(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a.eq_ignore_ascii_case(flag))
}

/// handle_args(&std::env::args().skip(1).collect::<Vec<_>>())
pub fn handle_env_args() -> Startup {
    let args: Vec<String> = std::env::args_os().skip(1).filter_map(|arg| arg.into_string().ok()).collect();
    handle_args(&args)
}

/// Reads the switches (without the program name). Call it first in main().
pub fn handle_args(args: &[String]) -> Startup {
    if has(args, "--version") {
        println!("{}", crate::config::VERSION);
        return Startup::Exit(0);
    }
    if has(args, "--import-account") {
        return Startup::Exit(crate::account::import_from_stdin());
    }
    // "Revenir à Electron": Electron's NSIS installer first runs the registered uninstaller (this exe, copied to
    // its temp folder) as "/S /KEEP_APP_DATA /currentuser --updated _?=<dir>". Without this check the "/S" made
    // the exe reinstall itself over Electron and start again, so the player landed back on Rust. Exit 0 so the
    // installer goes on and overwrites the files itself (settings, account and game files are kept).
    if crate::install::is_electron_installer_uninstall(args) {
        return Startup::Exit(0);
    }
    if has(args, "--uninstall") {
        return Startup::Exit(crate::install::uninstall(args));
    }
    if let Some(code) = crate::install::maybe_install(args) {
        return Startup::Exit(code);
    }
    let migrated_flag = has(args, "--migrated");
    if !migrated_flag {
        crate::updater::cleanup_old();
    }
    crate::install::refresh_uninstall_entry_if_present();
    crate::install::remove_old_moddedqc_app();
    let migrated = migrated_flag.then(handle_migrated);
    Startup::Run(StartInfo { migrated, updated: has(args, "--updated") })
}

/// --migrated: rebirth animation flag first (so it plays even if the clean-up fails), then the clean-up. Electron
/// may still be closing (its DLLs are locked until then): failed deletes are retried for a few seconds.
pub fn handle_migrated() -> MigrationReport {
    let mut changes = serde_json::Map::new();
    changes.insert("rebirthPending".into(), serde_json::Value::Bool(true));
    let rebirth_pending = crate::settings::save(&changes).is_ok();

    let exe = crate::updater::current_target().ok();
    let install_dir = if cfg!(windows) { exe.as_deref().and_then(Path::parent).map(Path::to_path_buf) } else { None };
    let uninstall_entry = match (&exe, cfg!(windows)) {
        (Some(exe), true) => crate::install::write_uninstall_entry(exe).is_ok(),
        _ => false,
    };
    let own = exe.unwrap_or_default();
    let user_data = crate::paths::user_data();
    let report = MigrationReport { uninstall_entry, rebirth_pending, ..Default::default() };

    // The Electron bridge keeps a rollback copy until its startup watch ends and its process exits.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(10));
        for _ in 0..16 {
            let pass = clean_electron_leftovers(install_dir.as_deref(), Some(&user_data), &own, uninstall_entry);
            if pass.failed.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        crate::updater::cleanup_old();
    });
    report
}

// ---------------------------------------------------------------------------
// Electron leftovers
// ---------------------------------------------------------------------------

/// Never removed, whatever the lists below say (checked by a test).
pub const KEEP: &[&str] = &["settings.json", "account.json", "account-rs.json", "photos"];

/// Chromium/Electron files in <userData> (exact names). Anything not listed stays.
const USER_DATA_LEFTOVERS: &[&str] = &[
    "app", // Electron file updates (bootstrap.js), including bridge.js itself
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "blob_storage",
    "Local Storage",
    "Session Storage",
    "IndexedDB",
    "databases",
    "Service Worker",
    "WebStorage",
    "Shared Dictionary",
    "SharedStorage",
    "SharedStorage-wal",
    "Network",
    "Partitions",
    "Crashpad",
    "VideoDecodeStats",
    "Dictionaries",
    "shared_proto_db",
    "Preferences",
    "Local State",
    "Cookies",
    "Cookies-journal",
    "Network Persistent State",
    "TransportSecurity",
    "Trust Tokens",
    "Trust Tokens-journal",
    "DIPS",
    "DIPS-journal",
    "DIPS-wal",
    "lockfile",
    "SingletonLock",
    "SingletonCookie",
    "SingletonSocket",
];

/// Files bridge.js downloaded into <userData>/rust-migration/ (its bridge.log stays, for support).
const MIGRATION_DIR: &str = "rust-migration";
const MIGRATION_LEFTOVERS: &[&str] =
    &["atm-launcher-windows.exe", "atm-launcher-windows.exe.part", "atm-launcher-windows.exe.new", "atm-launcher-linux", "atm-launcher-linux.part", "atm-launcher-linux.new", "bridge.lock"];

/// Electron-builder's own uninstaller, removed only once our own entry replaced its registry entry.
pub const ELECTRON_UNINSTALLER: &str = "Uninstall ATM Launcher.exe";

/// True when `dir` holds an Electron app: the install folder is only cleaned then (never a Downloads folder).
pub fn looks_like_electron_install(dir: &Path) -> bool {
    dir.join("resources/app.asar").is_file() || dir.join(ELECTRON_UNINSTALLER).is_file()
}

/// Whether a file or folder directly in the Electron install folder is Electron's.
pub fn is_install_leftover(name: &str, is_dir: bool, remove_uninstaller: bool) -> bool {
    if is_dir {
        return false;
    }
    if name.eq_ignore_ascii_case(ELECTRON_UNINSTALLER) {
        return remove_uninstaller;
    }
    [
        "ATM Launcher.exe.old",
        "ffmpeg.dll", "d3dcompiler_47.dll", "libEGL.dll", "libGLESv2.dll", "vulkan-1.dll", "vk_swiftshader.dll",
        "vk_swiftshader_icd.json", "chrome_100_percent.pak", "chrome_200_percent.pak", "resources.pak", "icudtl.dat",
        "snapshot_blob.bin", "v8_context_snapshot.bin", "LICENSE.electron.txt", "LICENSES.chromium.html",
    ].iter().any(|known| name.eq_ignore_ascii_case(known))
}

fn is_install_leftover_path(path: &Path, remove_uninstaller: bool) -> bool {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { return false };
    if path.is_dir() {
        if name.eq_ignore_ascii_case("resources") {
            return path.join("app.asar").is_file();
        }
        if name.eq_ignore_ascii_case("locales") {
            return fs::read_dir(path).ok().is_some_and(|mut entries| {
                let mut any = false;
                entries.all(|entry| entry.ok().is_some_and(|entry| {
                    any = true;
                    entry.file_type().is_ok_and(|kind| kind.is_file())
                        && entry.path().extension().is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("pak"))
                })) && any
            });
        }
        return false;
    }
    is_install_leftover(&name, false, remove_uninstaller)
}

fn is_own_old(name: &str, own_exe: &Path) -> bool {
    let Some(own_name) = own_exe.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()) else { return false };
    let lower = name.to_ascii_lowercase();
    let prefix = format!("{own_name}.");
    lower == format!("{own_name}.old")
        || lower.strip_prefix(&prefix).and_then(|tail| tail.strip_suffix(".old"))
            .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
}

fn same_file(a: &Path, b: &Path) -> bool {
    if a.as_os_str().is_empty() || b.as_os_str().is_empty() {
        return false;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Removes one entry directly inside `dir` (never follows a link: a link is removed, not what it points to).
fn remove_entry(path: &Path, report: &mut MigrationReport) {
    let Ok(meta) = fs::symlink_metadata(path) else { return };
    let result = if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path).or_else(|e| if meta.file_type().is_symlink() { fs::remove_dir(path) } else { Err(e) })
    };
    match result {
        Ok(()) => report.removed.push(path.to_path_buf()),
        Err(e) => report.failed.push((path.to_path_buf(), e.to_string())),
    }
}

/// Removes Electron's files from the install folder (Windows; None elsewhere) and from <userData>.
/// Only names directly inside these two folders are touched; KEEP, unknown names and `own_exe` always stay.
/// Best effort: what can't be removed is listed in `failed`.
pub fn clean_electron_leftovers(install_dir: Option<&Path>, user_data: Option<&Path>, own_exe: &Path, remove_uninstaller: bool) -> MigrationReport {
    let mut report = MigrationReport::default();
    // Relative paths would mean "somewhere in the current folder": refused.
    let install_dir = install_dir.filter(|d| d.is_absolute());
    let user_data = user_data.filter(|d| d.is_absolute());
    let kept = |name: &str| KEEP.iter().any(|k| k.eq_ignore_ascii_case(name));

    if let Some(dir) = install_dir.filter(|d| looks_like_electron_install(d) || has_old_exe(d)) {
        let electron = looks_like_electron_install(dir);
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let path = entry.path();
                let is_dir = fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir());
                // Outside an Electron install only the ".exe.old" files are ours to delete.
                let wanted = if electron { is_install_leftover_path(&path, remove_uninstaller) } else { !is_dir && is_own_old(&name, own_exe) };
                if wanted && !kept(&name) && !same_file(&path, own_exe) {
                    remove_entry(&path, &mut report);
                }
            }
        }
    }

    let Some(user_data) = user_data else { return report };
    for name in USER_DATA_LEFTOVERS {
        let path = user_data.join(name);
        if !kept(name) && !same_file(&path, own_exe) && fs::symlink_metadata(&path).is_ok() {
            remove_entry(&path, &mut report);
        }
    }
    let migration = user_data.join(MIGRATION_DIR);
    if fs::symlink_metadata(&migration).is_ok_and(|m| m.is_dir()) {
        for name in MIGRATION_LEFTOVERS {
            let path = migration.join(name);
            if fs::symlink_metadata(&path).is_ok() && !same_file(&path, own_exe) {
                remove_entry(&path, &mut report);
            }
        }
    }
    report
}

fn has_old_exe(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|mut it| it.any(|e| e.is_ok_and(|e| e.file_name().to_string_lossy().to_ascii_lowercase().ends_with(".exe.old"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_exits_before_install_or_migration() {
        let args = vec!["--version".to_string()];
        assert!(matches!(handle_args(&args), Startup::Exit(0)));
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("atm-migrate-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(p: &Path) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, "x").unwrap();
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    /// An Electron NSIS install + its userData, after bridge.js swapped the exe.
    fn electron_layout(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
        let install = root.join("atm-launcher");
        let data = root.join("ATM Launcher");
        for f in [
            "ATM Launcher.exe.old", "Uninstall ATM Launcher.exe", "ffmpeg.dll", "libEGL.dll", "libGLESv2.dll", "d3dcompiler_47.dll",
            "vulkan-1.dll", "vk_swiftshader.dll", "vk_swiftshader_icd.json", "chrome_100_percent.pak", "chrome_200_percent.pak",
            "resources.pak", "snapshot_blob.bin", "v8_context_snapshot.bin", "icudtl.dat", "LICENSES.chromium.html",
            "LICENSE.electron.txt", "resources/app.asar", "resources/elevate.exe", "locales/fr.pak", "locales/en-US.pak",
            "notes.txt", "custom.dll", "locales/readme.txt",
        ] {
            touch(&install.join(f));
        }
        let exe = install.join("ATM Launcher.exe");
        touch(&exe);
        for f in [
            "settings.json", "account.json", "account-rs.json", "photos/a.jpg", "app/current.json", "app/1.5.0/src/main/main.js",
            "Cache/Cache_Data/data_0", "Code Cache/js/index", "GPUCache/index", "blob_storage/x/y", "Local Storage/leveldb/LOG",
            "Session Storage/LOG", "Network/Cookies", "Partitions/p/x", "Crashpad/settings.dat", "DawnCache/data_0",
            "Preferences", "Local State", "rust-migration/atm-launcher-windows.exe", "rust-migration/bridge.log", "mystery/keep.me",
            "worlds-backup.zip",
        ] {
            touch(&data.join(f));
        }
        (install, data, exe)
    }

    #[test]
    fn cleans_an_electron_install() {
        let root = temp("full");
        let (install, data, exe) = electron_layout(&root);
        let r = clean_electron_leftovers(Some(&install), Some(&data), &exe, true);
        assert!(r.failed.is_empty(), "{:?}", r.failed);
        assert_eq!(names(&install), vec!["ATM Launcher.exe", "custom.dll", "locales", "notes.txt"]);
        assert_eq!(names(&install.join("locales")), vec!["en-US.pak", "fr.pak", "readme.txt"]);
        assert_eq!(
            names(&data),
            vec!["account-rs.json", "account.json", "mystery", "photos", "rust-migration", "settings.json", "worlds-backup.zip"]
        );
        assert_eq!(names(&data.join("rust-migration")), vec!["bridge.log"]);
        assert!(data.join("photos/a.jpg").exists());
        // Second run: nothing left to do.
        assert!(clean_electron_leftovers(Some(&install), Some(&data), &exe, true).removed.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn keeps_electron_uninstaller_without_our_entry() {
        let root = temp("keep-uninst");
        let (install, data, exe) = electron_layout(&root);
        clean_electron_leftovers(Some(&install), Some(&data), &exe, false);
        assert_eq!(names(&install), vec!["ATM Launcher.exe", ELECTRON_UNINSTALLER, "custom.dll", "locales", "notes.txt"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn never_touches_a_folder_that_is_not_electron() {
        let root = temp("downloads");
        let dl = root.join("Downloads");
        for f in ["ATM-Setup.exe", "ATM-Setup.exe.old", "Other.exe.old", "game.dll", "save.dat", "chrome_installer.exe", "resources/x"] {
            touch(&dl.join(f));
        }
        let data = root.join("data");
        touch(&data.join("settings.json"));
        let r = clean_electron_leftovers(Some(&dl), Some(&data), &dl.join("ATM-Setup.exe"), true);
        // Only the ".exe.old" left by an update goes.
        assert_eq!(names(&dl), vec!["ATM-Setup.exe", "Other.exe.old", "chrome_installer.exe", "game.dll", "resources", "save.dat"]);
        assert_eq!(r.removed.len(), 1);
        assert_eq!(names(&data), vec!["settings.json"]);
        // No install folder (Linux) and a missing userData: nothing happens, no error.
        let r = clean_electron_leftovers(None, Some(&root.join("missing")), Path::new(""), true);
        assert_eq!(r, MigrationReport::default());
        // Relative folders are refused (they would resolve in the current folder).
        let r = clean_electron_leftovers(Some(Path::new("Downloads")), Some(Path::new("")), Path::new(""), true);
        assert_eq!(r, MigrationReport::default());
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_removed_not_followed() {
        let root = temp("links");
        let outside = root.join("outside");
        touch(&outside.join("precious.txt"));
        let data = root.join("data");
        fs::create_dir_all(&data).unwrap();
        std::os::unix::fs::symlink(&outside, data.join("Cache")).unwrap();
        let r = clean_electron_leftovers(None, Some(&data), Path::new(""), false);
        assert_eq!(r.removed, vec![data.join("Cache")]);
        assert!(outside.join("precious.txt").exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn lists_never_include_kept_names() {
        for k in KEEP {
            assert!(!USER_DATA_LEFTOVERS.iter().any(|n| n.eq_ignore_ascii_case(k)));
            assert!(!is_install_leftover(k, false, true) && !is_install_leftover(k, true, true));
        }
        assert!(!is_install_leftover("ATM Launcher.exe", false, true));
        assert!(is_install_leftover("ATM Launcher.exe.old", false, true));
    }
}
