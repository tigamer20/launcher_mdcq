//! Version JSON (vanilla + mod loaders like Forge / NeoForge / Fabric), rules and libraries.
use super::{join_rel, LIBRARIES_URL, VERSION_MANIFEST};
use crate::download::{download_all, Task};
use crate::http::{self, Result};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::OnceLock;

/// Mojang's name for this OS in rules and natives.
pub fn os_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

/// Node's os.release(): kernel release on Linux, "10.0.19045" on Windows.
pub fn os_release() -> &'static str {
    static R: OnceLock<String> = OnceLock::new();
    R.get_or_init(read_os_release)
}

#[cfg(not(windows))]
fn read_os_release() -> String {
    fs::read_to_string("/proc/sys/kernel/osrelease").map(|s| s.trim().to_string()).unwrap_or_default()
}

#[cfg(windows)]
fn read_os_release() -> String {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    // The registry tells the real version (GetVersionEx lies to programs without a manifest).
    let key = wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let dword = |name: &str| -> Option<u32> {
        let name = wide(name);
        let mut value: u32 = 0;
        let mut size = 4u32;
        // SAFETY: valid NUL-terminated strings and a 4-byte buffer whose size is passed.
        let err = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut value as *mut u32 as *mut _, &mut size)
        };
        (err == 0).then_some(value)
    };
    let string = |name: &str| -> Option<String> {
        let name = wide(name);
        let mut buf = [0u16; 64];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: valid NUL-terminated strings and a buffer whose size in bytes is passed.
        let err = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut size)
        };
        (err == 0).then(|| {
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            String::from_utf16_lossy(&buf[..len])
        })
    };
    let build = string("CurrentBuildNumber").unwrap_or_default();
    // CurrentMajorVersionNumber exists from Windows 10; Windows 7 / 8.1 only have CurrentVersion ("6.1", "6.3").
    let major_minor = match (dword("CurrentMajorVersionNumber"), dword("CurrentMinorVersionNumber")) {
        (Some(major), Some(minor)) => Some(format!("{major}.{minor}")),
        _ => string("CurrentVersion"),
    };
    match major_minor {
        Some(v) => format!("{v}.{build}"),
        None => String::new(),
    }
}

/// The computer the rules are checked against (a parameter so the tests can pretend to be Windows).
pub(crate) struct Env<'a> {
    pub os: &'a str,
    pub x86: bool,
    pub release: &'a str,
}

fn this_env() -> Env<'static> {
    Env { os: os_name(), x86: cfg!(target_arch = "x86"), release: os_release() }
}

/// Mojang rules: the last matching rule decides; no rules means allowed.
/// `features` are the launcher features that are on (e.g. is_quick_play_multiplayer); others are off.
pub fn rules_allow(rules: Option<&Value>, features: &[(&str, bool)]) -> bool {
    rules_allow_on(rules, features, &this_env())
}

pub(crate) fn rules_allow_on(rules: Option<&Value>, features: &[(&str, bool)], env: &Env) -> bool {
    let Some(rules) = rules.and_then(Value::as_array) else { return true };
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for rule in rules {
        let mut matched = true;
        if let Some(os) = rule.get("os").filter(|v| truthy(v)) {
            if let Some(name) = os.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                if name != env.os {
                    matched = false;
                }
            }
            if os.get("arch").and_then(Value::as_str) == Some("x86") && !env.x86 {
                matched = false;
            }
            if let Some(pattern) = os.get("version").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                if !regex_test(pattern, env.release) {
                    matched = false;
                }
            }
        }
        if let Some(wanted) = rule.get("features").and_then(Value::as_object) {
            for (key, value) in wanted {
                let on = features.iter().any(|(k, v)| *k == key && *v);
                if value.as_bool() != Some(on) {
                    matched = false;
                }
            }
        }
        if matched {
            allowed = rule.get("action").and_then(Value::as_str) == Some("allow");
        }
    }
    allowed
}

/// Tiny regex for the os.version rules ("^10\\.", "^10\\.5\\.\\d$"): ^ $ . \d \w \s \x * + ?.
/// A pattern using anything else ([..], (..), |, {n}, ^ or $ in the middle) doesn't match: better than matching wrongly.
fn regex_test(pattern: &str, text: &str) -> bool {
    if !regex_supported(pattern) {
        eprintln!("Règle os.version non prise en charge, ignorée: {pattern}");
        return false;
    }
    regex_match(pattern, text)
}

/// True when the pattern only uses what regex_match understands.
fn regex_supported(pattern: &str) -> bool {
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    let mut prev_quantifiable = false;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                // \b, \D, \1... mean something else in a regex: only \d \w \s and escaped punctuation are known.
                match chars.get(i + 1) {
                    Some(n) if matches!(n, 'd' | 'w' | 's') || !n.is_ascii_alphanumeric() => {}
                    _ => return false,
                }
                i += 2;
                prev_quantifiable = true;
                continue;
            }
            '^' if i == 0 => prev_quantifiable = false,
            '$' if i == chars.len() - 1 => {}
            '^' | '$' | '[' | ']' | '(' | ')' | '|' | '{' | '}' => return false,
            '*' | '+' | '?' => {
                if !prev_quantifiable {
                    return false; // "a**", "a*?" (lazy) or a leading quantifier
                }
                prev_quantifiable = false;
            }
            _ => prev_quantifiable = true,
        }
        i += 1;
    }
    true
}

fn regex_match(pattern: &str, text: &str) -> bool {
    #[derive(Clone, Copy)]
    enum Atom {
        Any,
        Digit,
        Word,
        Space,
        Char(char),
    }
    #[derive(Clone, Copy)]
    enum Rep {
        One,
        Star,
        Plus,
        Opt,
    }
    let mut chars = pattern.chars().peekable();
    let anchored = chars.peek() == Some(&'^');
    if anchored {
        chars.next();
    }
    let mut items: Vec<(Atom, Rep)> = Vec::new();
    let mut end_anchor = false;
    while let Some(c) = chars.next() {
        let atom = match c {
            '$' if chars.peek().is_none() => {
                end_anchor = true;
                break;
            }
            '.' => Atom::Any,
            '\\' => match chars.next() {
                Some('d') => Atom::Digit,
                Some('w') => Atom::Word,
                Some('s') => Atom::Space,
                Some(other) => Atom::Char(other),
                None => Atom::Char('\\'),
            },
            other => Atom::Char(other),
        };
        let rep = match chars.peek() {
            Some('*') => Rep::Star,
            Some('+') => Rep::Plus,
            Some('?') => Rep::Opt,
            _ => Rep::One,
        };
        if !matches!(rep, Rep::One) {
            chars.next();
        }
        items.push((atom, rep));
    }
    fn hit(a: Atom, c: char) -> bool {
        match a {
            Atom::Any => c != '\n',
            Atom::Digit => c.is_ascii_digit(),
            Atom::Word => c.is_ascii_alphanumeric() || c == '_',
            Atom::Space => c.is_whitespace(),
            Atom::Char(x) => x == c,
        }
    }
    fn at(items: &[(Atom, Rep)], text: &[char], end: bool) -> bool {
        let Some(&(atom, rep)) = items.first() else { return !end || text.is_empty() };
        let rest = &items[1..];
        match rep {
            Rep::One => text.first().is_some_and(|&c| hit(atom, c)) && at(rest, &text[1..], end),
            Rep::Opt => (text.first().is_some_and(|&c| hit(atom, c)) && at(rest, &text[1..], end)) || at(rest, text, end),
            Rep::Star | Rep::Plus => {
                let max = text.iter().take_while(|&&c| hit(atom, c)).count();
                let min = if matches!(rep, Rep::Plus) { 1 } else { 0 };
                (min..=max).rev().any(|n| at(rest, &text[n..], end))
            }
        }
    }
    let text: Vec<char> = text.chars().collect();
    if anchored {
        at(&items, &text, end_anchor)
    } else {
        (0..=text.len()).any(|i| at(&items, &text[i..], end_anchor))
    }
}

/// JS truthiness for JSON values.
pub(crate) fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// Non-empty string field.
pub(crate) fn str_of<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

// ---------------------------------------------------------------------------
// Version JSON
// ---------------------------------------------------------------------------

fn read_json_file(file: &Path) -> Result<Value> {
    let text = fs::read_to_string(file)?;
    serde_json::from_str(&text).map_err(|e| format!("Fichier JSON invalide: {} ({e})", file.display()).into())
}

/// ROOT/versions/<id>/<id>.json, downloaded from Mojang when the server didn't ship it (vanilla version).
pub fn read_version_json(root: &Path, id: &str) -> Result<Value> {
    read_version_json_from(root, id, VERSION_MANIFEST)
}

pub(crate) fn read_version_json_from(root: &Path, id: &str, manifest_url: &str) -> Result<Value> {
    let file = root.join("versions").join(id).join(format!("{id}.json"));
    if file.exists() {
        return read_json_file(&file);
    }
    let manifest: Value = http::get_json(manifest_url)?;
    let entry = manifest
        .get("versions")
        .and_then(Value::as_array)
        .and_then(|list| list.iter().find(|v| v.get("id").and_then(Value::as_str) == Some(id)))
        .ok_or_else(|| format!("Version Minecraft introuvable: {id}"))?;
    let url = str_of(entry, "url").ok_or_else(|| format!("Version Minecraft introuvable: {id}"))?;
    let task = Task { url: url.to_string(), dest: file.clone(), sha1: str_of(entry, "sha1").map(String::from), size: None, executable: false };
    download_all(&[task], &|_, _, _, _| {})?;
    read_json_file(&file)
}

/// Loads a version and merges it with its parent ("inheritsFrom"), like the official launcher.
pub fn load_version(root: &Path, id: &str) -> Result<Value> {
    load_with(id, 0, &|id| read_version_json(root, id))
}

pub(crate) fn load_with(id: &str, depth: u32, read: &dyn Fn(&str) -> Result<Value>) -> Result<Value> {
    if depth > 16 {
        return Err(format!("Version Minecraft invalide (héritage en boucle): {id}").into());
    }
    let version = read(id)?;
    let Some(parent_id) = str_of(&version, "inheritsFrom").map(String::from) else { return Ok(version) };
    let parent = load_with(&parent_id, depth + 1, read)?;
    Ok(merge_inherited(parent, version))
}

/// { ...parent, ...version } with the jar, libraries (child first) and arguments (parent first) combined.
pub fn merge_inherited(parent: Value, version: Value) -> Value {
    let parent = match parent {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    let version = match version {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    let mut out = parent.clone();
    for (k, v) in version.iter() {
        out.insert(k.clone(), v.clone());
    }
    let pick = |m: &Map<String, Value>, k: &str| m.get(k).filter(|v| truthy(v)).cloned();
    if let Some(jar) = pick(&version, "jar").or_else(|| pick(&parent, "jar")).or_else(|| parent.get("id").cloned()) {
        out.insert("jar".into(), jar);
    } else {
        out.remove("jar");
    }
    let list = |m: &Map<String, Value>, k: &str| m.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let mut libraries = list(&version, "libraries");
    libraries.extend(list(&parent, "libraries"));
    out.insert("libraries".into(), Value::Array(libraries));

    if pick(&version, "arguments").is_some() || pick(&parent, "arguments").is_some() {
        let args = |m: &Map<String, Value>, k: &str| {
            m.get("arguments").and_then(|a| a.get(k)).and_then(Value::as_array).cloned().unwrap_or_default()
        };
        let mut game = args(&parent, "game");
        game.extend(args(&version, "game"));
        let mut jvm = args(&parent, "jvm");
        jvm.extend(args(&version, "jvm"));
        out.insert("arguments".into(), serde_json::json!({ "game": game, "jvm": jvm }));
    } else {
        out.remove("arguments");
    }
    Value::Object(out)
}

// ---------------------------------------------------------------------------
// Libraries
// ---------------------------------------------------------------------------

/// "group:artifact:version[:classifier][@ext]" -> "group/path/artifact/version/artifact-version[-classifier].ext"
pub fn maven_path(name: &str) -> String {
    let mut at = name.split('@');
    let coords = at.next().unwrap_or("");
    let ext = at.next().unwrap_or("jar");
    let mut parts = coords.split(':');
    let group = parts.next().unwrap_or("");
    let artifact = parts.next().unwrap_or("");
    let version = parts.next().unwrap_or("");
    let classifier = parts.next().filter(|c| !c.is_empty());
    let file = match classifier {
        Some(c) => format!("{artifact}-{version}-{c}.{ext}"),
        None => format!("{artifact}-{version}.{ext}"),
    };
    let mut out: Vec<&str> = group.split('.').collect();
    out.push(artifact);
    out.push(version);
    let mut s = out.join("/");
    s.push('/');
    s.push_str(&file);
    s
}

/// A jar a library needs. `url` is None when the file must already be there (shipped by the server).
#[derive(Clone, Debug, PartialEq)]
pub struct LibFile {
    /// Relative to ROOT/libraries, with '/'
    pub path: String,
    pub url: Option<String>,
    pub sha1: Option<String>,
    pub size: Option<u64>,
    /// Old-style natives jar to extract into the natives folder
    pub native: bool,
    pub exclude: Vec<String>,
}

fn with_slash(base: &str) -> String {
    if base.ends_with('/') { base.to_string() } else { format!("{base}/") }
}

/// Returns the jar files a library needs (artifact, and the natives classifier for this OS).
pub fn library_files(lib: &Value) -> Vec<LibFile> {
    library_files_on(lib, os_name(), cfg!(target_arch = "x86"))
}

pub(crate) fn library_files_on(lib: &Value, os: &str, x86: bool) -> Vec<LibFile> {
    let mut files = Vec::new();
    let name = lib.get("name").and_then(Value::as_str).unwrap_or("");
    let downloads = lib.get("downloads").filter(|v| truthy(v));
    let natives = lib.get("natives").filter(|v| truthy(v));
    let base = with_slash(str_of(lib, "url").unwrap_or(LIBRARIES_URL));
    let sha1 = |v: &Value| str_of(v, "sha1").map(String::from);
    let size = |v: &Value| v.get("size").and_then(Value::as_u64);

    if let Some(artifact) = downloads.and_then(|d| d.get("artifact")).filter(|v| truthy(v)) {
        files.push(LibFile {
            path: str_of(artifact, "path").map(String::from).unwrap_or_else(|| maven_path(name)),
            url: str_of(artifact, "url").map(String::from),
            sha1: sha1(artifact),
            size: size(artifact),
            native: false,
            exclude: Vec::new(),
        });
    } else if downloads.is_none() && natives.is_none() {
        let p = maven_path(name);
        files.push(LibFile { url: Some(format!("{base}{p}")), path: p, sha1: sha1(lib), size: size(lib), native: false, exclude: Vec::new() });
    }

    // Old-style natives (Minecraft 1.18 and older): a classifier jar that must be extracted.
    let native_key = natives.and_then(|n| str_of(n, os)).map(|k| k.replacen("${arch}", if x86 { "32" } else { "64" }, 1));
    if let Some(key) = native_key {
        let classifier = downloads.and_then(|d| d.get("classifiers")).and_then(|c| c.get(&key)).filter(|v| truthy(v));
        let p = classifier.and_then(|c| str_of(c, "path")).map(String::from).unwrap_or_else(|| maven_path(&format!("{name}:{key}")));
        let exclude = lib
            .get("extract")
            .and_then(|e| e.get("exclude"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default();
        files.push(LibFile {
            url: match classifier {
                Some(c) => str_of(c, "url").map(String::from),
                None => Some(format!("{base}{p}")),
            },
            path: p,
            sha1: classifier.and_then(sha1),
            size: classifier.and_then(size),
            native: true,
            exclude,
        });
    }
    files
}

/// Libraries that apply to this computer, without duplicates (the mod loader's copy wins).
pub fn resolve_libraries(version: &Value) -> Vec<LibFile> {
    resolve_libraries_on(version, &this_env())
}

pub(crate) fn resolve_libraries_on(version: &Value, env: &Env) -> Vec<LibFile> {
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for lib in version.get("libraries").and_then(Value::as_array).into_iter().flatten() {
        if !rules_allow_on(lib.get("rules"), &[], env) {
            continue;
        }
        let name = lib.get("name").and_then(Value::as_str).unwrap_or("");
        let coords: Vec<&str> = name.split('@').next().unwrap_or("").split(':').collect();
        let key = format!("{}:{}:{}", coords.first().unwrap_or(&""), coords.get(1).unwrap_or(&""), coords.get(3).unwrap_or(&""));
        if !seen.insert(key) {
            continue;
        }
        result.extend(library_files_on(lib, env.os, env.x86));
    }
    result
}

/// ROOT/libraries/<path> as a real path.
pub(crate) fn library_path(root: &Path, lib: &LibFile) -> std::path::PathBuf {
    join_rel(&root.join("libraries"), &lib.path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const LINUX: Env = Env { os: "linux", x86: false, release: "6.1.0" };
    const WIN10: Env = Env { os: "windows", x86: false, release: "10.0.19045" };

    #[test]
    fn rules() {
        assert!(rules_allow_on(None, &[], &LINUX));
        assert!(rules_allow_on(Some(&json!([])), &[], &LINUX));
        let only_windows = json!([{ "action": "allow", "os": { "name": "windows" } }]);
        assert!(!rules_allow_on(Some(&only_windows), &[], &LINUX));
        assert!(rules_allow_on(Some(&only_windows), &[], &WIN10));
        let not_osx = json!([{ "action": "allow" }, { "action": "disallow", "os": { "name": "osx" } }]);
        assert!(rules_allow_on(Some(&not_osx), &[], &LINUX));
        let x86 = json!([{ "action": "allow", "os": { "arch": "x86" } }]);
        assert!(!rules_allow_on(Some(&x86), &[], &WIN10));
        assert!(rules_allow_on(Some(&x86), &[], &Env { os: "windows", x86: true, release: "" }));
        let win10 = json!([{ "action": "allow", "os": { "name": "windows", "version": "^10\\." } }]);
        assert!(rules_allow_on(Some(&win10), &[], &WIN10));
        assert!(!rules_allow_on(Some(&win10), &[], &Env { os: "windows", x86: false, release: "6.1.7601" }));
        let quick = json!([{ "action": "allow", "features": { "is_quick_play_multiplayer": true } }]);
        assert!(!rules_allow_on(Some(&quick), &[], &LINUX));
        assert!(rules_allow_on(Some(&quick), &[("is_quick_play_multiplayer", true)], &LINUX));
        assert!(!rules_allow_on(Some(&quick), &[("is_quick_play_multiplayer", false)], &LINUX));
        let demo = json!([{ "action": "allow", "features": { "is_demo_user": true } }]);
        assert!(!rules_allow_on(Some(&demo), &[("is_quick_play_multiplayer", true)], &LINUX));
    }

    #[test]
    fn tiny_regex() {
        assert!(regex_test("^10\\.5\\.\\d$", "10.5.8"));
        assert!(!regex_test("^10\\.5\\.\\d$", "10.5.18"));
        assert!(regex_test("^10\\.", "10.0.19045"));
        assert!(!regex_test("^10\\.", "6.10.0"));
        assert!(regex_test("10\\.", "6.10.0"));
        assert!(regex_test("^6\\.\\d+-arch$", "6.12-arch"));
        assert!(regex_test("^a.?b$", "ab"));
        // Unsupported syntax never matches (instead of being read as literal text).
        assert!(!regex_test("^(10|11)\\.", "10.0"));
        assert!(!regex_test("^1[01]\\.", "10.0"));
        assert!(!regex_test("^\\d{2}\\.", "10.0"));
        assert!(!regex_test("^10$|^11", "10"));
        assert!(!regex_test("\\b10", "10"));
        assert!(!regex_test("^1+?0", "10"));
        assert!(regex_supported("^10\\.5\\.\\d$"));
    }

    #[test]
    fn maven() {
        assert_eq!(maven_path("org.lwjgl:lwjgl:3.3.3"), "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar");
        assert_eq!(maven_path("org.lwjgl:lwjgl:3.3.3:natives-linux"), "org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-linux.jar");
        assert_eq!(maven_path("de.oceanlabs.mcp:mcp_config:1.21.1@zip"), "de/oceanlabs/mcp/mcp_config/1.21.1/mcp_config-1.21.1.zip");
        assert_eq!(maven_path("net.neoforged:neoforge:21.1.211:client@jar"), "net/neoforged/neoforge/21.1.211/neoforge-21.1.211-client.jar");
    }

    fn fixtures() -> (Value, Value) {
        let parent = json!({
            "id": "1.21.1", "type": "release", "mainClass": "net.minecraft.client.main.Main",
            "assetIndex": { "id": "17" }, "javaVersion": { "component": "java-runtime-delta" },
            "downloads": { "client": { "url": "https://x/client.jar" } },
            "libraries": [
                { "name": "org.ow2.asm:asm:9.6", "downloads": { "artifact": { "path": "org/ow2/asm/asm/9.6/asm-9.6.jar", "url": "https://l/asm-9.6.jar", "sha1": "aa", "size": 10 } } },
                { "name": "com.mojang:text2speech:1.17.9" }
            ],
            "arguments": { "game": ["--username", "${auth_player_name}"], "jvm": ["-cp", "${classpath}"] }
        });
        let child = json!({
            "id": "neoforge-21.1.211", "inheritsFrom": "1.21.1", "mainClass": "cpw.mods.bootstraplauncher.BootstrapLauncher",
            "libraries": [
                { "name": "org.ow2.asm:asm:9.7", "downloads": { "artifact": { "path": "org/ow2/asm/asm/9.7/asm-9.7.jar", "url": "", "sha1": "bb" } } }
            ],
            "arguments": { "game": ["--launchTarget", "forgeclient"], "jvm": ["-DlibraryDirectory=${library_directory}"] }
        });
        (parent, child)
    }

    #[test]
    fn inherits_from() {
        let (parent, child) = fixtures();
        let read = |id: &str| -> Result<Value> {
            match id {
                "1.21.1" => Ok(parent.clone()),
                "neoforge-21.1.211" => Ok(child.clone()),
                _ => Err("missing".into()),
            }
        };
        let v = load_with("neoforge-21.1.211", 0, &read).unwrap();
        assert_eq!(v["id"], "neoforge-21.1.211");
        assert_eq!(v["jar"], "1.21.1");
        assert_eq!(v["type"], "release");
        assert_eq!(v["mainClass"], "cpw.mods.bootstraplauncher.BootstrapLauncher");
        assert_eq!(v["assetIndex"]["id"], "17");
        assert_eq!(v["libraries"].as_array().unwrap().len(), 3);
        assert_eq!(v["libraries"][0]["name"], "org.ow2.asm:asm:9.7");
        assert_eq!(v["arguments"]["game"], json!(["--username", "${auth_player_name}", "--launchTarget", "forgeclient"]));
        assert_eq!(v["arguments"]["jvm"], json!(["-cp", "${classpath}", "-DlibraryDirectory=${library_directory}"]));

        // Dedupe: the mod loader's asm wins, and the empty url means "shipped by the server".
        let libs = resolve_libraries_on(&v, &LINUX);
        assert_eq!(libs.len(), 2);
        assert_eq!(libs[0].path, "org/ow2/asm/asm/9.7/asm-9.7.jar");
        assert_eq!(libs[0].url, None);
        assert_eq!(libs[1].url.as_deref(), Some("https://libraries.minecraft.net/com/mojang/text2speech/1.17.9/text2speech-1.17.9.jar"));

        // No arguments anywhere: the key disappears (old versions use minecraftArguments).
        let merged = merge_inherited(json!({ "id": "1.12.2", "minecraftArguments": "a b" }), json!({ "id": "x", "jar": "custom" }));
        assert!(merged.get("arguments").is_none());
        assert_eq!(merged["jar"], "custom");
        assert_eq!(merged["minecraftArguments"], "a b");
    }

    #[test]
    fn natives() {
        let lib = json!({
            "name": "org.lwjgl.lwjgl:lwjgl-platform:2.9.4-nightly-20150209",
            "natives": { "linux": "natives-linux", "windows": "natives-windows-${arch}" },
            "extract": { "exclude": ["META-INF/"] },
            "downloads": {
                "artifact": { "path": "a/b.jar", "url": "https://l/a/b.jar" },
                "classifiers": { "natives-windows-64": { "path": "w64.jar", "url": "https://l/w64.jar", "sha1": "cc", "size": 5 } }
            }
        });
        let win = library_files_on(&lib, "windows", false);
        assert_eq!(win.len(), 2);
        assert!(win[1].native);
        assert_eq!(win[1].path, "w64.jar");
        assert_eq!(win[1].sha1.as_deref(), Some("cc"));
        assert_eq!(win[1].exclude, vec!["META-INF/".to_string()]);
        let linux = library_files_on(&lib, "linux", false);
        assert_eq!(linux[1].path, "org/lwjgl/lwjgl/lwjgl-platform/2.9.4-nightly-20150209/lwjgl-platform-2.9.4-nightly-20150209-natives-linux.jar");
        assert_eq!(linux[1].url.as_deref(), Some("https://libraries.minecraft.net/org/lwjgl/lwjgl/lwjgl-platform/2.9.4-nightly-20150209/lwjgl-platform-2.9.4-nightly-20150209-natives-linux.jar"));
        let custom = library_files_on(&json!({ "name": "a.b:c:1", "url": "https://maven.example" }), "linux", false);
        assert_eq!(custom[0].url.as_deref(), Some("https://maven.example/a/b/c/1/c-1.jar"));
    }

    #[test]
    fn version_from_fake_mojang() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let version = r#"{"id":"9.9","type":"release"}"#;
        let manifest = format!(r#"{{"versions":[{{"id":"9.9","url":"http://127.0.0.1:{port}/v.json"}}]}}"#);
        let server = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = listener.accept().unwrap();
                let mut line = String::new();
                let mut r = BufReader::new(s.try_clone().unwrap());
                r.read_line(&mut line).unwrap();
                loop {
                    let mut h = String::new();
                    if r.read_line(&mut h).unwrap() <= 2 {
                        break;
                    }
                }
                let body = if line.contains("/v.json") { version.to_string() } else { manifest.clone() };
                write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
        });
        let root = std::env::temp_dir().join(format!("atm-mc-version-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let v = read_version_json_from(&root, "9.9", &format!("http://127.0.0.1:{port}/manifest.json")).unwrap();
        server.join().unwrap();
        assert_eq!(v["id"], "9.9");
        assert!(root.join("versions/9.9/9.9.json").exists());
        // Second read comes from disk (the server is gone).
        assert_eq!(read_version_json_from(&root, "9.9", "http://127.0.0.1:1/none").unwrap()["type"], "release");
        let _ = fs::remove_dir_all(&root);
    }
}
