//! settings.json, same file and keys as the Electron launcher (unknown keys are kept).
use serde_json::{json, Map, Value};
use std::fs;

/// All the Mods 10 needs a lot of memory: 8 Go when the PC has 16 Go or more, 6 Go otherwise.
pub fn default_ram_mb() -> u64 {
    if total_memory() >= 15 * 1024 * 1024 * 1024 { 8192 } else { 6144 }
}

pub fn total_memory() -> u64 {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 {
            return m.ullTotalPhys;
        }
        0
    }
    #[cfg(not(windows))]
    {
        fs::read_to_string("/proc/meminfo")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("MemTotal:"))
                    .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
            })
            .map(|kb| kb * 1024)
            .unwrap_or(0)
    }
}

pub fn defaults() -> Value {
    json!({
        "ramMb": default_ram_mb(),
        "hideOnLaunch": false,
        "discordStatus": true,
        "maximized": false,
        "devTab": false,
        "beta": { "enabled": false, "key": "" },
        "declinedBeta": null,
        "liveSeen": null,
        "background": "carousel",
        "backgroundChosen": false,
        "winter": {
            "style": "winter",
            "effects": { "snow": true, "physics": true, "pile": true, "wind": true, "aurora": true, "frost": true, "gold": true },
            "amount": 1,
            "gold": 0
        },
        // Special theme: "auto" (what the admin turned on), "none", or a theme key (crate::themes).
        "specialTheme": "auto",
        // New in the Rust launcher: first-run animation and tutorial.
        "tutorialDone": false,
        "rebirthSeen": false
    })
}

/// Shallow merge like `{ ...defaults, ...saved }` in main.js.
pub fn load() -> Value {
    let mut out = defaults();
    let saved = fs::read_to_string(crate::paths::settings_file())
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok());
    if let (Some(Value::Object(saved)), Value::Object(map)) = (saved, &mut out) {
        // Winter style turned off before special themes existed: keep the base look.
        if !saved.contains_key("specialTheme") && crate::themes::choice(&Value::Object(saved.clone())) == crate::themes::Choice::Off {
            map.insert("specialTheme".into(), json!("none"));
        }
        for (k, v) in saved {
            map.insert(k, v);
        }
        // Only a background the player picked (backgroundChosen) is kept, as in 1.3.1.
        if map.get("backgroundChosen") != Some(&Value::Bool(true)) {
            map.insert("background".into(), json!("carousel"));
        }
    }
    out
}

/// Saves `{ ...load(), ...changes }` (write to a temp file, then rename).
pub fn save(changes: &Map<String, Value>) -> std::io::Result<()> {
    let mut all = load();
    if let Value::Object(map) = &mut all {
        for (k, v) in changes {
            map.insert(k.clone(), v.clone());
        }
    }
    let file = crate::paths::settings_file();
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_vec(&all)?)?;
    fs::rename(tmp, file)
}
