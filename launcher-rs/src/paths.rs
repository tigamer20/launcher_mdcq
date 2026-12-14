//! Same folders as the Electron launcher, so settings, the account and the game files carry over.
use std::path::PathBuf;

/// Electron's app.getPath('appData'): %APPDATA% on Windows, $XDG_CONFIG_HOME or ~/.config on Linux.
pub fn app_data() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(p) = std::env::var_os("APPDATA") {
            return PathBuf::from(p);
        }
        return home().join("AppData").join("Roaming");
    }
    #[cfg(not(windows))]
    {
        match std::env::var_os("XDG_CONFIG_HOME") {
            Some(p) if !p.is_empty() => PathBuf::from(p),
            _ => home().join(".config"),
        }
    }
}

pub fn home() -> PathBuf {
    #[cfg(windows)]
    let var = "USERPROFILE";
    #[cfg(not(windows))]
    let var = "HOME";
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// Electron's app.getPath('userData'): settings.json, the account, cached photos.
pub fn user_data() -> PathBuf {
    app_data().join("ATM Launcher")
}

/// Shared game files (Java, Minecraft, NeoForge, assets).
pub fn root() -> PathBuf {
    app_data().join(".atm")
}

/// "Saison 3" -> ROOT/instances/saison-3 (same slug as main.js instanceDir).
pub fn instance_dir(season: Option<&str>) -> PathBuf {
    root().join("instances").join(season_slug(season))
}

pub fn season_slug(season: Option<&str>) -> String {
    let s = season.filter(|s| !s.is_empty()).unwrap_or("Saison 3").to_lowercase();
    let mut out = String::new();
    let mut dash = false;
    for c in s.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
            dash = false;
        } else if !dash {
            out.push('-');
            dash = true;
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "saison-3".into() } else { out }
}

pub fn settings_file() -> PathBuf {
    user_data().join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slug() {
        assert_eq!(season_slug(Some("Saison 3")), "saison-3");
        assert_eq!(season_slug(Some("  Été 2026!! ")), "t-2026");
        assert_eq!(season_slug(None), "saison-3");
        assert_eq!(season_slug(Some("***")), "saison-3");
    }
}
