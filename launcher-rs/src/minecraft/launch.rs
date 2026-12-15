//! Launch: classpath, JVM and game arguments, the log file, and the Java process.
use super::version::{library_path, rules_allow, str_of};
use super::{hide_console, Installed, CP_SEPARATOR};
use crate::http::Result;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Account {
    pub name: String,
    pub uuid: String,
    pub access_token: String,
}

/// The access token is never printed (logs, dbg!, errors).
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Account").field("name", &self.name).field("uuid", &self.uuid).field("access_token", &"<masqué>").finish()
    }
}

#[derive(Clone, Debug)]
pub struct Server {
    pub host: String,
    /// None or 0 means 25565
    pub port: Option<u16>,
}

#[derive(Clone, Debug)]
pub struct LaunchOptions {
    pub account: Account,
    pub ram_mb: u32,
    /// Join this server automatically (None: the game stays on its title screen)
    pub server: Option<Server>,
    /// The season's game folder (mods, saves...); shared files stay in root. None: root.
    pub game_dir: Option<PathBuf>,
}

/// The running game. stdout and stderr are already copied to <gameDir>/logs/launcher-latest.log by background
/// threads (so `child.stdout` / `child.stderr` are None); every stdout line is also sent to `lines` for the stats
/// watcher (gamestats.js reads child.stdout). No line is dropped (the channel is unbounded, so keep reading it or
/// drop the receiver); the channel closes when the game exits. Wait for the exit with `child.wait()` / `try_wait()`.
pub struct Game {
    pub child: Child,
    pub lines: Receiver<String>,
}

/// Arguments entries are strings, or { rules, value: string | [string] } kept when the rules allow them.
pub fn flatten_args(list: Option<&Value>, features: &[(&str, bool)]) -> Vec<String> {
    flatten_with(list, &|rules| rules_allow(rules, features))
}

fn flatten_with(list: Option<&Value>, allow: &dyn Fn(Option<&Value>) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    for arg in list.and_then(Value::as_array).into_iter().flatten() {
        match arg {
            Value::String(s) => out.push(s.clone()),
            Value::Object(_) if allow(arg.get("rules")) => match arg.get("value") {
                Some(Value::String(s)) => out.push(s.clone()),
                Some(Value::Array(a)) => out.extend(a.iter().filter_map(Value::as_str).map(String::from)),
                _ => {}
            },
            _ => {}
        }
    }
    out
}

/// Replaces ${key} with vars[key]; unknown keys are left as they are.
fn fill(s: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
        match end {
            Some(e) if e > 0 && after[e..].starts_with('}') => {
                let key = &after[..e];
                match vars.get(key) {
                    Some(v) => out.push_str(v),
                    None => out.push_str(&rest[start..start + 2 + e + 1]),
                }
                rest = &after[e + 1..];
            }
            _ => {
                out.push_str("${");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Every argument after the java executable (the same list minecraft.js passes to spawn).
pub fn build_args(root: &Path, installed: &Installed, options: &LaunchOptions) -> Result<Vec<String>> {
    let version = &installed.version;
    let account = &options.account;
    let server = options.server.as_ref();
    let game_dir = options.game_dir.clone().unwrap_or_else(|| root.to_path_buf());

    let mut cp: Vec<String> = installed.libraries.iter().filter(|l| !l.native).map(|l| path_str(&library_path(root, l))).collect();
    cp.push(path_str(&installed.client_jar));
    let classpath = cp.join(CP_SEPARATOR);

    // Without ":25565" Minecraft also follows SRV records (playit.gg addresses), like when a player types it.
    let server_port = server.and_then(|s| s.port).filter(|&p| p != 0).unwrap_or(25565);
    let server_address = match server {
        Some(s) if server_port == 25565 => s.host.clone(),
        Some(s) => format!("{}:{server_port}", s.host),
        None => String::new(),
    };
    let id = str_of(version, "id").unwrap_or("").to_string();
    let asset_index = version.get("assetIndex").and_then(|a| str_of(a, "id")).ok_or("Version Minecraft invalide: assetIndex manquant")?;
    let assets_root = path_str(&root.join("assets"));
    let vars: HashMap<&str, String> = [
        ("auth_player_name", account.name.clone()),
        ("auth_uuid", account.uuid.clone()),
        ("auth_access_token", account.access_token.clone()),
        ("auth_session", format!("token:{}:{}", account.access_token, account.uuid)),
        ("auth_xuid", String::new()),
        ("clientid", String::new()),
        ("user_type", "msa".into()),
        ("user_properties", "{}".into()),
        ("version_name", id),
        ("version_type", str_of(version, "type").unwrap_or("release").to_string()),
        ("game_directory", path_str(&game_dir)),
        ("game_assets", installed.legacy_assets.as_deref().map(path_str).unwrap_or_else(|| assets_root.clone())),
        ("assets_root", assets_root),
        ("assets_index_name", asset_index.to_string()),
        ("natives_directory", path_str(&installed.natives_dir)),
        ("library_directory", path_str(&root.join("libraries"))),
        ("classpath", classpath),
        ("classpath_separator", CP_SEPARATOR.to_string()),
        ("launcher_name", "ATM".into()),
        ("launcher_version", "1.0.0".into()),
        ("quickPlayMultiplayer", server_address.clone()),
        ("quick_play_multiplayer", server_address),
    ]
    .into_iter()
    .collect();
    let features = [("is_quick_play_multiplayer", server.is_some())];

    let (jvm_args, mut game_args) = match version.get("arguments").filter(|a| super::version::truthy(a)) {
        Some(arguments) => (flatten_args(arguments.get("jvm"), &features), flatten_args(arguments.get("game"), &features)),
        None => {
            let mut jvm: Vec<String> = vec!["-Djava.library.path=${natives_directory}".into(), "-cp".into(), "${classpath}".into()];
            if cfg!(target_os = "macos") {
                jvm.insert(0, "-XstartOnFirstThread".into());
            }
            let game = version
                .get("minecraftArguments")
                .and_then(Value::as_str)
                .ok_or("Version Minecraft invalide: arguments manquants")?
                .split(' ')
                .map(String::from)
                .collect();
            (jvm, game)
        }
    };
    // Versions without "Quick Play" (before 1.20) use --server / --port to join automatically.
    if let Some(s) = server {
        if !game_args.iter().any(|a| a == "--quickPlayMultiplayer") {
            let port = s.port.filter(|&p| p != 0).unwrap_or(25565);
            game_args.extend(["--server".into(), s.host.clone(), "--port".into(), port.to_string()]);
        }
    }

    let mut args = vec![format!("-Xmx{}M", options.ram_mb), format!("-Xms{}M", options.ram_mb.min(1024))];
    args.extend(jvm_args.iter().map(|a| fill(a, &vars)));
    args.extend(installed.logging_arg.clone());
    args.push(str_of(version, "mainClass").ok_or("Version Minecraft invalide: mainClass manquant")?.to_string());
    args.extend(game_args.iter().map(|a| fill(a, &vars)));
    Ok(args)
}

/// Starts Minecraft with installed.java in the game folder. See [`Game`] for the output.
pub fn launch(root: &Path, installed: &Installed, options: &LaunchOptions) -> Result<Game> {
    let args = build_args(root, installed, options)?;
    let game_dir = options.game_dir.clone().unwrap_or_else(|| root.to_path_buf());
    let log_dir = game_dir.join("logs");
    fs::create_dir_all(&log_dir)?;
    let log = Arc::new(Mutex::new(fs::File::create(log_dir.join("launcher-latest.log"))?));

    let mut cmd = Command::new(&installed.java);
    cmd.args(&args).current_dir(&game_dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    hide_console(&mut cmd); // javaw.exe already has no console; this also covers a "java" from the PATH
    let mut child = cmd.spawn().map_err(|e| format!("Java n'a pas pu démarrer: {e}"))?;

    let (tx, rx) = channel::<String>();
    if let Some(out) = child.stdout.take() {
        let log = log.clone();
        std::thread::spawn(move || copy_lines(out, &log, Some(tx)));
    }
    if let Some(err) = child.stderr.take() {
        std::thread::spawn(move || copy_lines(err, &log, None));
    }
    Ok(Game { child, lines: rx })
}

/// Copies the game's output to the log (raw bytes) and, for stdout, each line to the watcher.
fn copy_lines(stream: impl Read, log: &Mutex<fs::File>, tx: Option<Sender<String>>) {
    let mut reader = BufReader::new(stream);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if let Ok(mut f) = log.lock() {
                    let _ = f.write_all(&line);
                }
                if let Some(tx) = &tx {
                    let text = String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']).to_string();
                    let _ = tx.send(text); // fails only when nobody listens any more
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::LibFile;
    use super::*;
    use serde_json::json;

    fn lib(path: &str, native: bool) -> LibFile {
        LibFile { path: path.into(), url: None, sha1: None, size: None, native, exclude: vec![] }
    }

    fn options(server: Option<Server>) -> LaunchOptions {
        LaunchOptions {
            account: Account { name: "Steve".into(), uuid: "u-1".into(), access_token: "tok".into() },
            ram_mb: 6144,
            server,
            game_dir: Some(PathBuf::from("/g")),
        }
    }

    fn installed(version: Value) -> Installed {
        Installed {
            version,
            java: PathBuf::from("java"),
            libraries: vec![lib("a/a.jar", false), lib("n/n.jar", true), lib("b/b.jar", false)],
            client_jar: PathBuf::from("/r/versions/x/x.jar"),
            natives_dir: PathBuf::from("/r/versions/x/natives"),
            logging_arg: Some("-Dlog4j.configurationFile=/r/assets/log_configs/client.xml".into()),
            legacy_assets: None,
        }
    }

    #[test]
    fn flatten() {
        let list = json!([
            "--a",
            { "rules": [{ "action": "allow", "features": { "is_quick_play_multiplayer": true } }], "value": ["--quickPlayMultiplayer", "${quickPlayMultiplayer}"] },
            { "rules": [{ "action": "allow", "features": { "is_demo_user": true } }], "value": "--demo" },
            { "rules": [], "value": "--always" }
        ]);
        assert_eq!(flatten_args(Some(&list), &[]), vec!["--a", "--always"]);
        assert_eq!(flatten_args(Some(&list), &[("is_quick_play_multiplayer", true)]), vec!["--a", "--quickPlayMultiplayer", "${quickPlayMultiplayer}", "--always"]);
        assert!(flatten_args(None, &[]).is_empty());
    }

    #[test]
    fn substitution() {
        let vars: HashMap<&str, String> = [("a", "1".to_string()), ("b_c", "2".to_string())].into_iter().collect();
        assert_eq!(fill("x${a}y${b_c}z", &vars), "x1y2z");
        assert_eq!(fill("${unknown} ${a", &vars), "${unknown} ${a");
        assert_eq!(fill("$${a}}", &vars), "$1}");
    }

    #[test]
    fn modern_args() {
        let v = json!({
            "id": "neoforge-21.1.211", "mainClass": "M", "assetIndex": { "id": "17" },
            "arguments": {
                "jvm": ["-Djava.library.path=${natives_directory}", "-Dminecraft.launcher.brand=${launcher_name}", "-cp", "${classpath}"],
                "game": ["--username", "${auth_player_name}", "--gameDir", "${game_directory}", "--assetIndex", "${assets_index_name}",
                    { "rules": [{ "action": "allow", "features": { "is_quick_play_multiplayer": true } }], "value": ["--quickPlayMultiplayer", "${quickPlayMultiplayer}"] }]
            }
        });
        let inst = installed(v);
        let root = Path::new("/r");
        let args = build_args(root, &inst, &options(Some(Server { host: "play.example.gg".into(), port: Some(25565) }))).unwrap();
        let cp = [path_str(&library_path(root, &lib("a/a.jar", false))), path_str(&library_path(root, &lib("b/b.jar", false))), path_str(&inst.client_jar)].join(CP_SEPARATOR);
        let expected: Vec<String> = [
            "-Xmx6144M", "-Xms1024M",
            &format!("-Djava.library.path={}", path_str(&inst.natives_dir)), "-Dminecraft.launcher.brand=ATM", "-cp", &cp,
            "-Dlog4j.configurationFile=/r/assets/log_configs/client.xml", "M",
            "--username", "Steve", "--gameDir", "/g", "--assetIndex", "17", "--quickPlayMultiplayer", "play.example.gg",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(args, expected);

        // Another port is kept; no server: no quick play.
        let args = build_args(root, &inst, &options(Some(Server { host: "h".into(), port: Some(25570) }))).unwrap();
        assert_eq!(args.last().map(String::as_str), Some("h:25570"));
        let args = build_args(root, &inst, &options(None)).unwrap();
        assert!(!args.iter().any(|a| a == "--quickPlayMultiplayer"));
    }

    #[test]
    fn token_not_in_debug() {
        let text = format!("{:?}", options(None));
        assert!(text.contains("Steve") && !text.contains("tok\""), "{text}");
    }

    #[test]
    fn missing_arguments_is_an_error() {
        let inst = installed(json!({ "id": "x", "mainClass": "M", "assetIndex": { "id": "1" } }));
        let err = build_args(Path::new("/r"), &inst, &options(None)).unwrap_err();
        assert_eq!(err.to_string(), "Version Minecraft invalide: arguments manquants");
    }

    #[test]
    fn legacy_args() {
        let v = json!({
            "id": "1.12.2", "type": "release", "mainClass": "net.minecraft.client.main.Main", "assetIndex": { "id": "1.12" },
            "minecraftArguments": "--username ${auth_player_name} --session ${auth_session} --userType ${user_type} --userProperties ${user_properties}"
        });
        let mut inst = installed(v);
        inst.logging_arg = None;
        let args = build_args(Path::new("/r"), &inst, &options(Some(Server { host: "h".into(), port: None }))).unwrap();
        assert_eq!(&args[..3], &["-Xmx6144M".to_string(), "-Xms1024M".into(), format!("-Djava.library.path={}", path_str(&inst.natives_dir))]);
        let main = args.iter().position(|a| a == "net.minecraft.client.main.Main").unwrap();
        assert_eq!(
            &args[main + 1..],
            &["--username", "Steve", "--session", "token:tok:u-1", "--userType", "msa", "--userProperties", "{}", "--server", "h", "--port", "25565"]
                .map(String::from)
        );
    }

    #[cfg(unix)]
    #[test]
    fn launch_logs_and_streams() {
        let dir = std::env::temp_dir().join(format!("atm-launch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let java = dir.join("fake-java");
        crate::minecraft::test_script(&java, "#!/bin/sh\necho 'Setting user: Steve'\necho 'oops' >&2\necho 'Steve joined the game'\n");
        let mut inst = installed(json!({ "id": "x", "mainClass": "M", "assetIndex": { "id": "1" }, "arguments": { "jvm": [], "game": [] } }));
        inst.java = java;
        let mut opts = options(None);
        opts.game_dir = Some(dir.join("game"));
        let mut game = launch(&dir, &inst, &opts).unwrap();
        assert!(game.child.wait().unwrap().success());
        let lines: Vec<String> = game.lines.iter().collect();
        assert_eq!(lines, vec!["Setting user: Steve", "Steve joined the game"]);
        // The stderr thread may still be writing for a moment.
        let mut log = String::new();
        for _ in 0..50 {
            log = fs::read_to_string(dir.join("game/logs/launcher-latest.log")).unwrap();
            if log.contains("oops") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(log.contains("oops") && log.contains("joined the game"));
        let _ = fs::remove_dir_all(&dir);
    }
}
