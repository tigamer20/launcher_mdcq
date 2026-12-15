//! Windows installer and uninstaller: the launcher exe installs itself (ATM-Setup.exe is the same file).
//!
//! Same place, names and registry entry as the Electron NSIS installer (package.json "build"), so a Rust install
//! replaces an Electron one in place and Windows shows a single "ATM Launcher" in "Applications et fonctionnalités":
//!   %LOCALAPPDATA%\Programs\atm-launcher\ATM Launcher.exe   (or the folder the player chose for Electron)
//!   Desktop and Start Menu shortcuts "ATM.lnk"
//!   HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\<APP_GUID>   (electron-builder: UUID v5 of the appId)
//!   HKCU\Software\<APP_GUID> InstallLocation                              (electron-builder reads it back too)
//! User data (%APPDATA%\ATM Launcher, %APPDATA%\.atm) is never touched. Linux: everything here is a no-op.
use std::path::{Path, PathBuf};

pub const APP_ID: &str = "qc.atm.launcher";
pub const EXE_NAME: &str = "ATM Launcher.exe";
pub const INSTALL_DIR_NAME: &str = "atm-launcher";
pub const SHORTCUT: &str = "ATM.lnk";
pub const DISPLAY_NAME: &str = "ATM Launcher";
pub const PUBLISHER: &str = "ATM";

/// electron-builder's ELECTRON_BUILDER_NS_UUID (app-builder-lib, nsis/progId.ts).
const ELECTRON_BUILDER_NS: [u8; 16] =
    [0x50, 0xe0, 0x65, 0xbc, 0x31, 0x34, 0x11, 0xe6, 0x9b, 0xab, 0x38, 0xc9, 0x86, 0x2b, 0xda, 0xf3];

/// RFC 4122 name-based UUID (SHA-1), lowercase with dashes: what electron-builder's UUID.v5 returns.
pub fn uuid_v5(namespace: &[u8; 16], name: &str) -> String {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    h.update(namespace);
    h.update(name.as_bytes());
    let d = h.finalize();
    let mut b = [0u8; 16];
    b.copy_from_slice(&d[..16]);
    b[6] = (b[6] & 0x0f) | 0x50;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

/// The key name electron-builder used for this app (nsis.guid not set in package.json).
pub fn app_guid() -> String {
    uuid_v5(&ELECTRON_BUILDER_NS, APP_ID)
}

pub fn uninstall_key() -> String {
    format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{}", app_guid())
}

pub fn install_key() -> String {
    format!("Software\\{}", app_guid())
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    norm(a) == norm(b)
}

/// Whether this exe must install itself before running (Windows rules, testable anywhere):
/// not when it already runs from the install folder, nor as "ATM Launcher.exe" anywhere (an Electron install in a
/// folder the player chose, swapped in place by bridge.js), except with the old Electron installer's switches.
/// True when Electron's NSIS installer runs this exe as "the old uninstaller" before installing over it
/// (`/S /KEEP_APP_DATA /currentuser --updated _?=<dir>`, electron-builder installUtil.nsh uninstallOldVersion).
pub fn is_electron_installer_uninstall(args: &[String]) -> bool {
    args.iter().any(|a| a.eq_ignore_ascii_case("/KEEP_APP_DATA") || a.starts_with("_?="))
}

pub fn needs_install(exe: &Path, install_dir: &Path, args: &[String]) -> bool {
    if is_electron_installer_uninstall(args) {
        return false;
    }
    // Split by hand on both separators so the rule is the same (and testable) on every OS.
    let full = exe.to_string_lossy();
    let (dir, file) = full.rsplit_once(['\\', '/']).unwrap_or(("", &full));
    if same_dir(Path::new(dir), install_dir) {
        return false;
    }
    let installer_args = args.iter().any(|a| a == "/S" || a == "--force-run");
    installer_args || !file.eq_ignore_ascii_case(EXE_NAME)
}

/// PowerShell single-quoted string.
pub fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// powershell -EncodedCommand takes base64 of UTF-16LE: no quoting problem with any path.
pub fn ps_encode(script: &str) -> String {
    use base64::Engine;
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// WScript.Shell shortcuts to `exe` at each path in `links`.
pub fn shortcut_script(exe: &Path, links: &[PathBuf]) -> String {
    let dir = exe.parent().unwrap_or(Path::new("."));
    let list = links.iter().map(|l| ps_quote(&l.to_string_lossy())).collect::<Vec<_>>().join(",");
    format!(
        "$ErrorActionPreference='Stop';$s=New-Object -ComObject WScript.Shell;foreach($p in @({list})){{\
         $l=$s.CreateShortcut($p);$l.TargetPath={exe};$l.WorkingDirectory={dir};$l.IconLocation={icon};\
         $l.Description={desc};$l.Save()}}",
        exe = ps_quote(&exe.to_string_lossy()),
        dir = ps_quote(&dir.to_string_lossy()),
        icon = ps_quote(&format!("{},0", exe.to_string_lossy())),
        desc = ps_quote(DISPLAY_NAME),
    )
}

/// Waits for "<exe>" to exit, deletes it, then the folder if it is empty (the uninstaller can't delete itself).
pub fn self_delete_script(exe: &Path, dir: Option<&Path>) -> String {
    let mut s = format!(
        "for($i=0;$i -lt 60;$i++){{try{{Remove-Item -LiteralPath {} -Force -ErrorAction Stop;break}}catch{{\
         if(-not(Test-Path -LiteralPath {0})){{break}};Start-Sleep -Milliseconds 500}}}}",
        ps_quote(&exe.to_string_lossy())
    );
    if let Some(dir) = dir {
        s.push_str(&format!(";try{{[IO.Directory]::Delete({})}}catch{{}}", ps_quote(&dir.to_string_lossy())));
    }
    s
}

/// The old ModdedQC app's uninstaller in `reg query ... /s /v QuietUninstallString` output (legacy.js).
pub fn find_old_uninstaller(reg_output: &str) -> Option<String> {
    let needle = "\\uninstall moddedqc launcher.exe";
    reg_output.split('"').find(|part| part.to_lowercase().ends_with(needle) && !part.contains('\n')).map(str::to_string)
}

// ---------------------------------------------------------------------------
// Windows
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod win {
    use super::*;
    use std::fs;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::Registry::*;

    pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn reg_get(key: &str, value: &str) -> Option<String> {
        let (k, v) = (wide(key), wide(value));
        let mut buf = vec![0u16; 2048];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: buffer and size describe the same allocation; strings are NUL-terminated.
        let rc = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr().cast(), &mut size)
        };
        if rc != 0 {
            return None;
        }
        let len = (size as usize / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..len]);
        Some(s.trim_end_matches('\0').to_string())
    }

    pub fn reg_delete_tree(key: &str) {
        let k = wide(key);
        // SAFETY: NUL-terminated key name under HKCU.
        unsafe {
            RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr());
            RegDeleteKeyW(HKEY_CURRENT_USER, k.as_ptr());
        }
    }

    pub enum RegValue<'a> {
        Str(&'a str),
        Dword(u32),
    }

    pub fn reg_write(key: &str, values: &[(&str, RegValue)]) -> std::io::Result<()> {
        let k = wide(key);
        let mut hkey: HKEY = std::ptr::null_mut();
        // SAFETY: out pointer to a local HKEY, closed below.
        let rc = unsafe {
            RegCreateKeyExW(HKEY_CURRENT_USER, k.as_ptr(), 0, std::ptr::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, std::ptr::null(), &mut hkey, std::ptr::null_mut())
        };
        if rc != 0 {
            return Err(std::io::Error::from_raw_os_error(rc as i32));
        }
        let mut result = Ok(());
        for (name, value) in values {
            let n = wide(name);
            // SAFETY: data pointers and byte lengths match the buffers they come from.
            let rc = unsafe {
                match value {
                    RegValue::Str(s) => {
                        let data = wide(s);
                        RegSetValueExW(hkey, n.as_ptr(), 0, REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32)
                    }
                    RegValue::Dword(d) => RegSetValueExW(hkey, n.as_ptr(), 0, REG_DWORD, (d as *const u32).cast(), 4),
                }
            };
            if rc != 0 && result.is_ok() {
                result = Err(std::io::Error::from_raw_os_error(rc as i32));
            }
        }
        // SAFETY: hkey was opened above.
        unsafe { RegCloseKey(hkey) };
        result
    }

    pub fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
        use windows_sys::Win32::System::Com::CoTaskMemFree;
        use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
        let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
        // SAFETY: p receives a CoTaskMemAlloc'd NUL-terminated string, freed below.
        unsafe {
            let hr = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p);
            let out = if hr >= 0 && !p.is_null() {
                let mut len = 0;
                while *p.add(len) != 0 {
                    len += 1;
                }
                Some(PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, len))))
            } else {
                None
            };
            if !p.is_null() {
                CoTaskMemFree(p as *const _);
            }
            out
        }
    }

    pub fn shortcut_paths() -> Vec<PathBuf> {
        use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Programs};
        [&FOLDERID_Desktop, &FOLDERID_Programs].into_iter().filter_map(known_folder).map(|d| d.join(SHORTCUT)).collect()
    }

    /// Runs a PowerShell script without a window; waits up to `timeout`.
    pub fn powershell(script: &str, wait: Option<Duration>) -> std::io::Result<bool> {
        let mut child = Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", &ps_encode(script)])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .current_dir(std::env::temp_dir())
            .spawn()?;
        let Some(timeout) = wait else { return Ok(true) };
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            if let Some(status) = child.try_wait()? {
                return Ok(status.success());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        Ok(false)
    }

    pub fn default_install_dir() -> PathBuf {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| crate::paths::home().join("AppData").join("Local"));
        local.join("Programs").join(INSTALL_DIR_NAME)
    }

    /// Where the launcher is (or goes): the folder of an existing install (Electron's, maybe chosen by the player),
    /// else %LOCALAPPDATA%\Programs\atm-launcher.
    pub fn install_dir() -> PathBuf {
        [reg_get(&install_key(), "InstallLocation"), reg_get(&uninstall_key(), "InstallLocation")]
            .into_iter()
            .flatten()
            .map(|s| PathBuf::from(s.trim().trim_matches('"')))
            .find(|p| p.is_absolute() && p.is_dir())
            .unwrap_or_else(default_install_dir)
    }

    /// Copies `src` to `target`. The target may still be running (the Electron launcher that started this
    /// installer is closing): it is moved aside to "<target>.old" (allowed while running), retried for 15 s.
    fn put_in_place(src: &Path, target: &Path) -> std::io::Result<()> {
        let tmp = PathBuf::from(format!("{}.update", target.display()));
        fs::copy(src, &tmp)?;
        let old = PathBuf::from(format!("{}.old", target.display()));
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            if target.exists() && fs::remove_file(target).is_err() {
                let _ = fs::remove_file(&old);
                let _ = fs::rename(target, &old);
            }
            match fs::rename(&tmp, target) {
                Ok(()) => return Ok(()),
                Err(e) if Instant::now() >= end => {
                    let _ = fs::remove_file(&tmp);
                    return Err(e);
                }
                Err(_) => std::thread::sleep(Duration::from_millis(500)),
            }
        }
    }

    pub fn install(args: &[String]) -> crate::http::Result<PathBuf> {
        let me = std::env::current_exe()?;
        let dir = install_dir();
        fs::create_dir_all(&dir)?;
        let target = dir.join(EXE_NAME);
        put_in_place(&me, &target).map_err(|e| format!("Installation impossible dans {} ({e}).", dir.display()))?;
        // "--updated" (old Electron installer update): the player's shortcuts stay as they are, like NSIS did.
        if !args.iter().any(|a| a == "--updated") {
            let links = shortcut_paths();
            if !links.is_empty() {
                let _ = powershell(&shortcut_script(&target, &links), Some(Duration::from_secs(30)));
            }
        }
        let _ = write_uninstall_entry(&target);
        Ok(target)
    }

    pub fn write_uninstall_entry(exe: &Path) -> std::io::Result<()> {
        let dir = exe.parent().unwrap_or(Path::new("."));
        let exe_s = exe.to_string_lossy().into_owned();
        let dir_s = dir.to_string_lossy().into_owned();
        let uninstall = format!("\"{exe_s}\" --uninstall");
        let quiet = format!("{uninstall} /S");
        let icon = format!("{exe_s},0");
        let size_kb = fs::metadata(exe).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
        // Electron's entry pointed at its own uninstaller: replace the whole key, not just some values.
        reg_delete_tree(&uninstall_key());
        reg_write(
            &uninstall_key(),
            &[
                ("DisplayName", RegValue::Str(DISPLAY_NAME)),
                ("DisplayVersion", RegValue::Str(crate::config::VERSION)),
                ("UninstallString", RegValue::Str(&uninstall)),
                ("QuietUninstallString", RegValue::Str(&quiet)),
                ("InstallLocation", RegValue::Str(&dir_s)),
                ("DisplayIcon", RegValue::Str(&icon)),
                ("Publisher", RegValue::Str(PUBLISHER)),
                ("NoModify", RegValue::Dword(1)),
                ("NoRepair", RegValue::Dword(1)),
                ("EstimatedSize", RegValue::Dword(size_kb)),
            ],
        )?;
        reg_write(&install_key(), &[("InstallLocation", RegValue::Str(&dir_s)), ("ShortcutName", RegValue::Str("ATM"))])
    }

    pub fn start(exe: &Path, args: &[&str]) -> std::io::Result<()> {
        let mut cmd = Command::new(exe);
        cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if let Some(d) = exe.parent() {
            cmd.current_dir(d);
        }
        cmd.spawn().map(|_| ())
    }

    pub fn ask(title: &str, text: &str) -> bool {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title(title)
            .set_description(text)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes
    }

    pub fn tell(title: &str, text: &str, error: bool) {
        let level = if error { rfd::MessageLevel::Error } else { rfd::MessageLevel::Info };
        let _ = rfd::MessageDialog::new().set_level(level).set_title(title).set_description(text).show();
    }

    pub fn remove_old_moddedqc_app() {
        let out = Command::new("reg")
            .args(["query", "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall", "/s", "/v", "QuietUninstallString"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let Ok(out) = out else { return };
        if let Some(uninstaller) = find_old_uninstaller(&String::from_utf8_lossy(&out.stdout)) {
            let _ = Command::new(uninstaller).args(["/currentuser", "/S"]).creation_flags(CREATE_NO_WINDOW).spawn();
        }
    }
}

/// Windows: installs the launcher when needed (see needs_install), starts the installed copy and returns
/// Some(0) so this process exits. None: go on and open the launcher here (already installed, Linux, debug build,
/// or the installation failed: the launcher then still runs from where it is).
pub fn maybe_install(args: &[String]) -> Option<i32> {
    #[cfg(windows)]
    {
        if cfg!(debug_assertions) && std::env::var_os("ATM_FORCE_INSTALL").is_none() {
            return None; // cargo run: never install target\debug
        }
        let me = std::env::current_exe().ok()?;
        if !needs_install(&me, &win::install_dir(), args) {
            return None;
        }
        match win::install(args) {
            Ok(target) => {
                let leftovers = target.parent().is_some_and(crate::migrate::looks_like_electron_install);
                let run_args: &[&str] = if leftovers { &["--migrated"] } else { &[] };
                match win::start(&target, run_args) {
                    Ok(()) => Some(0),
                    Err(e) => {
                        eprintln!("Lancement de {} impossible: {e}", target.display());
                        None
                    }
                }
            }
            Err(e) => {
                eprintln!("{e}");
                if !args.iter().any(|a| a == "/S") {
                    win::tell(DISPLAY_NAME, &format!("{e}\nLe launcher va s'ouvrir sans être installé."), true);
                }
                None
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        None
    }
}

/// Writes (or replaces Electron's) "Applications et fonctionnalités" entry for `exe`. Linux: Ok, nothing to do.
pub fn write_uninstall_entry(exe: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        win::write_uninstall_entry(exe)
    }
    #[cfg(not(windows))]
    {
        let _ = exe;
        Ok(())
    }
}

/// Refreshes the Windows uninstall metadata after a self-update, but only for the registered installed copy.
pub fn refresh_uninstall_entry_if_present() {
    #[cfg(windows)]
    {
        let Ok(exe) = std::env::current_exe() else { return };
        let Some(dir) = exe.parent() else { return };
        if !exe.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(EXE_NAME)) {
            return;
        }
        let registered = [win::reg_get(&install_key(), "InstallLocation"), win::reg_get(&uninstall_key(), "InstallLocation")]
            .into_iter()
            .flatten()
            .any(|path| same_dir(Path::new(path.trim().trim_matches('"')), dir));
        if registered {
            let _ = write_uninstall_entry(&exe);
        }
    }
}
/// --uninstall [/S]: removes the shortcuts, registry entry and program files only for this registered install.
/// Player data (settings, account, game files) is kept. Returns the exit code.
pub fn uninstall(args: &[String]) -> i32 {
    #[cfg(windows)]
    {
        let Ok(me) = std::env::current_exe() else { return 1 };
        let Some(dir) = me.parent() else { return 1 };
        let registered = [win::reg_get(&install_key(), "InstallLocation"), win::reg_get(&uninstall_key(), "InstallLocation")]
            .into_iter()
            .flatten()
            .any(|path| same_dir(Path::new(path.trim().trim_matches('"')), dir));
        if !registered {
            return 1;
        }
        let silent = args.iter().any(|a| a == "/S" || a == "--silent");
        if !silent
            && !win::ask(
                "Désinstaller ATM Launcher",
                "Désinstaller ATM Launcher ?\n\nTes réglages, ton compte et les fichiers du jeu sont gardés.",
            )
        {
            return 1;
        }
        for link in win::shortcut_paths() {
            let _ = std::fs::remove_file(link);
        }
        win::reg_delete_tree(&uninstall_key());
        win::reg_delete_tree(&install_key());
        crate::migrate::clean_electron_leftovers(Some(dir), None, &me, true);
        let _ = win::powershell(&self_delete_script(&me, Some(dir)), None);
        if !silent {
            win::tell(DISPLAY_NAME, "ATM Launcher a été désinstallé.", false);
        }
        0
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        eprintln!("Rien à désinstaller sur ce système: supprime simplement le fichier du launcher.");
        0
    }
}

/// The old ModdedQC Windows app, replaced by ATM Launcher: its silent uninstaller runs if it is still installed
/// (legacy.js removeOldApp, every start). Background thread, never fails.
pub fn remove_old_moddedqc_app() {
    #[cfg(windows)]
    {
        if !cfg!(debug_assertions) {
            std::thread::spawn(win::remove_old_moddedqc_app);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn electron_installer_uninstall_call_never_installs() {
        let args: Vec<String> = ["/S", "/KEEP_APP_DATA", "/currentuser", "--updated", "_?=C:\\Users\\a\\AppData\\Local\\Programs\\atm-launcher"]
            .iter().map(|s| s.to_string()).collect();
        assert!(is_electron_installer_uninstall(&args));
        assert!(!needs_install(Path::new("C:\\Temp\\nsx1.tmp\\old-uninstaller.exe"), Path::new("C:\\Programs\\atm-launcher"), &args));
        let installer: Vec<String> = ["/S", "--force-run"].iter().map(|s| s.to_string()).collect();
        assert!(!is_electron_installer_uninstall(&installer));
        assert!(needs_install(Path::new("C:\\Downloads\\ATM-Setup.exe"), Path::new("C:\\Programs\\atm-launcher"), &installer));
    }

    #[test]
    fn electron_builder_guid() {
        // Computed with Python's uuid.uuid5(UUID('50e065bc-3134-11e6-9bab-38c9862bdaf3'), 'qc.atm.launcher').
        assert_eq!(app_guid(), "69ece76d-dc55-5cff-bcb1-b0034cb9963d");
        assert_eq!(
            uninstall_key(),
            "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\69ece76d-dc55-5cff-bcb1-b0034cb9963d"
        );
    }

    #[test]
    fn install_decision() {
        let dir = PathBuf::from(r"C:\Users\a\AppData\Local\Programs\atm-launcher");
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let installed = PathBuf::from(r"c:\users\a\appdata\local\programs\atm-launcher\ATM Launcher.exe");
        assert!(!needs_install(&installed, &dir, &[]));
        assert!(!needs_install(&installed, &dir, &s(&["/S", "--force-run"])));
        assert!(needs_install(&PathBuf::from(r"C:\Users\a\Downloads\ATM-Setup.exe"), &dir, &[]));
        assert!(needs_install(&PathBuf::from(r"C:\Users\a\Downloads\atm-launcher-windows.exe"), &dir, &[]));
        // Electron install in a folder the player chose, swapped in place: stays there.
        assert!(!needs_install(&PathBuf::from(r"D:\Jeux\ATM\ATM Launcher.exe"), &dir, &s(&["--migrated"])));
        // Old Electron installer update: %TEMP%\ATM-Setup-2.0.0.exe /S --updated --force-run
        assert!(needs_install(&PathBuf::from(r"C:\Temp\ATM-Setup-2.0.0.exe"), &dir, &s(&["--updated", "/S", "--force-run"])));
    }

    #[test]
    fn powershell_helpers() {
        assert_eq!(ps_quote("C:\\l'a"), "'C:\\l''a'");
        // "a" in UTF-16LE = 61 00
        assert_eq!(ps_encode("a"), "YQA=");
        let s = shortcut_script(Path::new(r"C:\P\ATM Launcher.exe"), &[PathBuf::from(r"C:\D\ATM.lnk")]);
        assert!(s.contains(r"@('C:\D\ATM.lnk')"));
        assert!(s.contains(r"$l.TargetPath='C:\P\ATM Launcher.exe'"));
        assert!(s.contains(r"$l.IconLocation='C:\P\ATM Launcher.exe,0'"));
        let d = self_delete_script(Path::new(r"C:\P\ATM Launcher.exe"), Some(Path::new(r"C:\P")));
        assert!(d.contains(r"Remove-Item -LiteralPath 'C:\P\ATM Launcher.exe'"));
        assert!(d.contains(r"[IO.Directory]::Delete('C:\P')"));
    }

    #[test]
    fn old_app_uninstaller() {
        let out = "\r\nHKEY_CURRENT_USER\\...\\Uninstall\\abc\r\n    QuietUninstallString    REG_SZ    \"C:\\Users\\a\\AppData\\Local\\Programs\\moddedqc-launcher\\Uninstall ModdedQC Launcher.exe\" /currentuser /S\r\n";
        assert_eq!(
            find_old_uninstaller(out).as_deref(),
            Some("C:\\Users\\a\\AppData\\Local\\Programs\\moddedqc-launcher\\Uninstall ModdedQC Launcher.exe")
        );
        assert_eq!(find_old_uninstaller("    QuietUninstallString    REG_SZ    \"C:\\x\\Uninstall ATM Launcher.exe\" /S"), None);
    }
}
