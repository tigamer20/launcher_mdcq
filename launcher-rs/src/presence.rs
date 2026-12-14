//! Tells the admin website that a player logged in or launched the game (the "Joueurs" tab).
//! Like a Minecraft server, the website checks the player with Mojang: the launcher "joins" a random session id
//! with the player's Minecraft token at Mojang, then sends only the name and that id. The token stays here.
//! Never blocks or breaks the launcher: any error is ignored (except submit_photo, which the player waits for).
//!
//! Port of presence.js. Every call is blocking: run it on a thread (`in_background`).
use crate::gamestats::Report;
use crate::http::{self, Result};
use serde_json::{json, Value};
use std::time::Duration;

pub const SESSION_SERVER: &str = "https://sessionserver.mojang.com";

/// What presence needs from the signed-in account (account.json: name, uuid, accessToken, loginAt).
#[derive(Clone, Default)]
pub struct Player {
    pub name: String,
    pub uuid: String,
    pub access_token: String,
    /// Milliseconds since 1970 (account.loginAt), 0 when unknown.
    pub login_at: u64,
}

/// Never prints the Minecraft token (logs).
impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player")
            .field("name", &self.name)
            .field("uuid", &self.uuid)
            .field("access_token", &if self.access_token.is_empty() { "" } else { "<redacted>" })
            .field("login_at", &self.login_at)
            .finish()
    }
}

/// `new URL(path, base)` for the paths used here: relative to the base's folder (the server URL ends with '/').
pub fn resolve(base: &str, path: &str) -> String {
    if base.ends_with('/') {
        return format!("{base}{path}");
    }
    let after_scheme = base.find("://").map_or(0, |i| i + 3);
    match base[after_scheme..].rfind('/') {
        Some(i) => format!("{}{path}", &base[..after_scheme + i + 1]),
        None => format!("{base}/{path}"),
    }
}

/// encodeURIComponent()
pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// crypto.randomBytes(20).toString('hex')
fn random_server_id() -> Option<String> {
    let mut bytes = [0u8; 20];
    getrandom::fill(&mut bytes).ok()?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// POST JSON with a per-request timeout (AbortSignal.timeout in the JS). Returns (status, body or Null).
fn post_json(url: &str, body: &Value, timeout: Duration) -> Result<(u16, Value)> {
    let mut res = http::api()
        .post(url)
        .config()
        .timeout_global(Some(timeout))
        .build()
        .header("Content-Type", "application/json")
        .send(serde_json::to_vec(body)?)?;
    let status = res.status().as_u16();
    let value = res.body_mut().read_json().unwrap_or(Value::Null);
    Ok((status, value))
}

/// "Joins" a random session id at Mojang with the player's token: the website can then check who the player is.
pub fn join_session(player: &Player) -> Result<Option<String>> {
    join_session_at(SESSION_SERVER, player)
}

fn join_session_at(session_server: &str, player: &Player) -> Result<Option<String>> {
    let server_id = random_server_id().ok_or("random")?;
    let body = json!({ "accessToken": player.access_token, "selectedProfile": player.uuid, "serverId": server_id });
    let (status, _) = post_json(&format!("{session_server}/session/minecraft/join"), &body, Duration::from_secs(8))?;
    Ok((200..300).contains(&status).then_some(server_id))
}

fn report_at(session_server: &str, server_url: &str, player: &Player, event: &str, version: &str) {
    if server_url.is_empty() || player.access_token.is_empty() {
        return;
    }
    let Ok(Some(server_id)) = join_session_at(session_server, player) else { return };
    let body = json!({ "name": player.name, "serverId": server_id, "event": event, "version": version });
    // The website is asleep or offline: not important.
    let _ = post_json(&resolve(server_url, "api/players/seen"), &body, Duration::from_secs(15));
}

/// event: "open", "login" or "play".
pub fn report(server_url: &str, player: &Player, event: &str, version: &str) {
    report_at(SESSION_SERVER, server_url, player, event, version);
}

/// Asks the website whether an admin logged this account out (✕ in the "Joueurs" tab) since it logged in.
/// Any error (website asleep, offline...) answers false: never logs a player out by mistake.
pub fn logged_out(server_url: &str, player: &Player) -> bool {
    if server_url.is_empty() || player.uuid.is_empty() {
        return false;
    }
    let body = json!({ "uuid": player.uuid, "since": player.login_at });
    match post_json(&resolve(server_url, "api/players/session"), &body, Duration::from_secs(8)) {
        Ok((status, value)) => (200..300).contains(&status) && value.get("loggedOut") == Some(&Value::Bool(true)),
        Err(_) => false,
    }
}

/// Sends a photo for the carousel. The website keeps it until an admin approves or refuses it.
pub fn submit_photo(server_url: &str, player: &Player, name: &str, bytes: &[u8]) -> Result<()> {
    submit_photo_at(SESSION_SERVER, server_url, player, name, bytes)
}

fn submit_photo_at(session_server: &str, server_url: &str, player: &Player, name: &str, bytes: &[u8]) -> Result<()> {
    let Some(server_id) = join_session_at(session_server, player).ok().flatten() else {
        return Err("Vérification du compte Minecraft impossible, réessaie".into());
    };
    let url = resolve(server_url, &format!("api/gallery/request?name={}", encode_uri_component(name)));
    let mut res = http::api()
        .post(&url)
        .config()
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .header("Content-Type", "application/octet-stream")
        .header("X-Player-Name", &player.name)
        .header("X-Server-Id", &server_id)
        .send(bytes)?;
    let status = res.status().as_u16();
    if (200..300).contains(&status) {
        return Ok(());
    }
    let body: Value = res.body_mut().read_json().unwrap_or(Value::Null);
    Err(error_message(&body, status).into())
}

/// `new Error(data.error || \`Erreur ${status}\`).message`
pub fn error_message(body: &Value, status: u16) -> String {
    match body.get("error") {
        Some(v) if js_truthy(v) => js_string(v),
        _ => format!("Erreur {status}"),
    }
}

fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `String(v)` for a JSON value.
fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.as_f64().map_or_else(|| n.to_string(), js_number),
        Value::String(s) => s.clone(),
        // Array.prototype.join(','): null and undefined become "".
        Value::Array(items) => {
            items.iter().map(|i| if i.is_null() { String::new() } else { js_string(i) }).collect::<Vec<_>>().join(",")
        }
        Value::Object(_) => "[object Object]".into(),
    }
}

/// Number.prototype.toString(): shortest digits, exponent form ("1e+21", "1e-7") outside [1e-6, 1e21).
fn js_number(f: f64) -> String {
    let abs = f.abs();
    if f == 0.0 {
        return "0".into();
    }
    if (1e-6..1e21).contains(&abs) {
        return format!("{f}");
    }
    let s = format!("{f:e}");
    match s.split_once('e') {
        Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
        _ => s,
    }
}

fn report_stats_at(session_server: &str, server_url: &str, player: &Player, stats: &Report) {
    if server_url.is_empty() || player.access_token.is_empty() {
        return;
    }
    let Ok(Some(server_id)) = join_session_at(session_server, player) else { return };
    let body = json!({ "name": player.name, "serverId": server_id, "deaths": stats.deaths, "advancements": stats.advancements });
    let _ = post_json(&resolve(server_url, "api/stats/report"), &body, Duration::from_secs(15));
}

/// Sends the deaths and advancements read in the game (see gamestats.rs) for the "Stats" tab.
pub fn report_stats(server_url: &str, player: &Player, stats: &Report) {
    report_stats_at(SESSION_SERVER, server_url, player, stats);
}

/// While the game runs: keeps the website awake, so it keeps counting the play time (Stats tab).
pub fn keep_awake(server_url: &str) {
    if server_url.is_empty() {
        return;
    }
    let _ = http::api()
        .get(&resolve(server_url, "healthz"))
        .config()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .call()
        .map(|mut res| res.body_mut().read_to_vec());
}

/// Runs a presence call without making the caller wait (the JS calls are not awaited).
pub fn in_background(job: impl FnOnce() + Send + 'static) {
    let _ = std::thread::Builder::new().name("presence".into()).spawn(job);
}

#[cfg(test)]
pub(crate) mod fake {
    //! A tiny HTTP server on 127.0.0.1 for the tests: records requests, answers from a closure.
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Debug)]
    pub struct Request {
        pub method: String,
        pub path: String,
        pub headers: Vec<(String, String)>,
        pub body: Vec<u8>,
    }

    impl Request {
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
        }
        pub fn json(&self) -> serde_json::Value {
            serde_json::from_slice(&self.body).unwrap_or_default()
        }
    }

    pub type Log = Arc<Mutex<Vec<Request>>>;

    /// Returns the base URL ("http://127.0.0.1:port/") and the request log.
    pub fn serve(answer: impl Fn(&Request) -> (u16, Vec<u8>) + Send + 'static) -> (String, Log) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let log: Log = Arc::default();
        let l2 = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                if reader.read_line(&mut first).is_err() {
                    continue;
                }
                let mut parts = first.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let path = parts.next().unwrap_or("").to_string();
                let mut headers = Vec::new();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                    if let Some((k, v)) = line.trim_end().split_once(':') {
                        headers.push((k.trim().to_string(), v.trim().to_string()));
                    }
                }
                let len = headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
                    .and_then(|(_, v)| v.parse::<usize>().ok())
                    .unwrap_or(0);
                let mut body = vec![0; len];
                let _ = reader.read_exact(&mut body);
                let req = Request { method, path, headers, body };
                let (status, out) = answer(&req);
                l2.lock().unwrap().push(req);
                let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len());
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&out);
            }
        });
        (format!("http://127.0.0.1:{port}/"), log)
    }
}

#[cfg(test)]
mod tests {
    use super::fake::serve;
    use super::*;

    fn player() -> Player {
        Player { name: "Steve".into(), uuid: "0123abcd".into(), access_token: "tok".into(), login_at: 1700 }
    }

    #[test]
    fn urls() {
        assert_eq!(resolve("https://a.com/", "api/x"), "https://a.com/api/x");
        assert_eq!(resolve("https://a.com/sub/", "healthz"), "https://a.com/sub/healthz");
        assert_eq!(resolve("https://a.com/sub", "healthz"), "https://a.com/healthz");
        assert_eq!(resolve("https://a.com", "healthz"), "https://a.com/healthz");
        assert_eq!(encode_uri_component("Mon château (1)!"), "Mon%20ch%C3%A2teau%20(1)!");
        assert_eq!(encode_uri_component("a&b=c/d?"), "a%26b%3Dc%2Fd%3F");
    }

    #[test]
    fn server_id_is_40_hex() {
        let id = random_server_id().unwrap();
        assert_eq!(id.len(), 40);
        assert!(id.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }

    #[test]
    fn errors() {
        assert_eq!(error_message(&json!({ "error": "Trop de photos" }), 429), "Trop de photos");
        assert_eq!(error_message(&json!({ "error": "" }), 500), "Erreur 500");
        assert_eq!(error_message(&Value::Null, 502), "Erreur 502");
        assert_eq!(error_message(&json!({ "error": 42 }), 400), "42");
        // Like new Error(x).message in node.
        assert_eq!(error_message(&json!({ "error": true }), 400), "true");
        assert_eq!(error_message(&json!({ "error": false }), 400), "Erreur 400");
        assert_eq!(error_message(&json!({ "error": 0 }), 400), "Erreur 400");
        assert_eq!(error_message(&json!({ "error": { "a": 1 } }), 400), "[object Object]");
        assert_eq!(error_message(&json!({ "error": ["a", null, 2] }), 400), "a,,2");
        assert_eq!(error_message(&json!({ "error": 1e21 }), 400), "1e+21");
        assert_eq!(error_message(&json!({ "error": 1.5e-7 }), 400), "1.5e-7");
        assert_eq!(error_message(&json!({ "error": 0.1 }), 400), "0.1");
        assert_eq!(error_message(&json!({ "error": -2.5 }), 400), "-2.5");
    }

    #[test]
    fn debug_hides_token() {
        let p = Player { name: "Steve".into(), uuid: "u".into(), access_token: "secret-token".into(), login_at: 1 };
        let s = format!("{p:?}");
        assert!(!s.contains("secret-token") && s.contains("Steve") && s.contains("<redacted>"), "{s}");
    }

    #[test]
    fn report_joins_then_reports() {
        let (mojang, mlog) = serve(|_| (204, vec![]));
        let (site, slog) = serve(|_| (200, br#"{"ok":true}"#.to_vec()));
        report_at(mojang.trim_end_matches('/'), &site, &player(), "play", "2.0.0");
        let m = mlog.lock().unwrap();
        assert_eq!(m[0].path, "/session/minecraft/join");
        let join = m[0].json();
        assert_eq!(join["accessToken"], "tok");
        assert_eq!(join["selectedProfile"], "0123abcd");
        let server_id = join["serverId"].as_str().unwrap().to_string();
        let s = slog.lock().unwrap();
        assert_eq!(s[0].method, "POST");
        assert_eq!(s[0].path, "/api/players/seen");
        assert_eq!(s[0].header("content-type"), Some("application/json"));
        assert_eq!(s[0].json(), json!({ "name": "Steve", "serverId": server_id, "event": "play", "version": "2.0.0" }));
    }

    #[test]
    fn no_report_when_mojang_refuses() {
        let (mojang, _) = serve(|_| (403, vec![]));
        let (site, slog) = serve(|_| (200, vec![]));
        report_at(mojang.trim_end_matches('/'), &site, &player(), "open", "2.0.0");
        report_stats_at(mojang.trim_end_matches('/'), &site, &player(), &Report::default());
        assert!(slog.lock().unwrap().is_empty());
        // No token: not even Mojang is asked.
        let (m2, m2log) = serve(|_| (204, vec![]));
        report_at(m2.trim_end_matches('/'), &site, &Player { access_token: String::new(), ..player() }, "open", "2.0.0");
        assert!(m2log.lock().unwrap().is_empty());
    }

    #[test]
    fn stats() {
        let (mojang, _) = serve(|_| (204, vec![]));
        let (site, slog) = serve(|_| (200, vec![]));
        let r = Report { deaths: vec!["died".into()], advancements: vec!["Stone Age".into()] };
        report_stats_at(mojang.trim_end_matches('/'), &site, &player(), &r);
        let s = slog.lock().unwrap();
        assert_eq!(s[0].path, "/api/stats/report");
        let body = s[0].json();
        assert_eq!(body["name"], "Steve");
        assert_eq!(body["deaths"], json!(["died"]));
        assert_eq!(body["advancements"], json!(["Stone Age"]));
        assert_eq!(body["serverId"].as_str().unwrap().len(), 40);
    }

    #[test]
    fn logged_out_answers() {
        let (site, log) = serve(|_| (200, br#"{"loggedOut":true}"#.to_vec()));
        assert!(logged_out(&site, &player()));
        assert_eq!(log.lock().unwrap()[0].path, "/api/players/session");
        assert_eq!(log.lock().unwrap()[0].json(), json!({ "uuid": "0123abcd", "since": 1700 }));
        let (site, _) = serve(|_| (200, br#"{"loggedOut":"yes"}"#.to_vec()));
        assert!(!logged_out(&site, &player()));
        let (site, _) = serve(|_| (500, br#"{"loggedOut":true}"#.to_vec()));
        assert!(!logged_out(&site, &player()));
        let (site, _) = serve(|_| (200, b"not json".to_vec()));
        assert!(!logged_out(&site, &player()));
        assert!(!logged_out("http://127.0.0.1:1/", &player())); // offline
        assert!(!logged_out("", &player()));
    }

    #[test]
    fn photo() {
        let (mojang, _) = serve(|_| (204, vec![]));
        let (site, log) = serve(|_| (200, br#"{"ok":true}"#.to_vec()));
        submit_photo_at(mojang.trim_end_matches('/'), &site, &player(), "Ma base", &[1, 2, 3]).unwrap();
        let r = log.lock().unwrap()[0].clone();
        assert_eq!(r.path, "/api/gallery/request?name=Ma%20base");
        assert_eq!(r.header("content-type"), Some("application/octet-stream"));
        assert_eq!(r.header("x-player-name"), Some("Steve"));
        assert_eq!(r.header("x-server-id").map(str::len), Some(40));
        assert_eq!(r.body, vec![1, 2, 3]);

        let (site, _) = serve(|_| (429, r#"{"error":"Trop de photos envoyées, réessaie dans une heure"}"#.as_bytes().to_vec()));
        let err = submit_photo_at(mojang.trim_end_matches('/'), &site, &player(), "x", &[1]).unwrap_err();
        assert_eq!(err.to_string(), "Trop de photos envoyées, réessaie dans une heure");
        let (site, _) = serve(|_| (500, b"oops".to_vec()));
        let err = submit_photo_at(mojang.trim_end_matches('/'), &site, &player(), "x", &[1]).unwrap_err();
        assert_eq!(err.to_string(), "Erreur 500");

        let (refuse, _) = serve(|_| (403, vec![]));
        let err = submit_photo_at(refuse.trim_end_matches('/'), &site, &player(), "x", &[1]).unwrap_err();
        assert_eq!(err.to_string(), "Vérification du compte Minecraft impossible, réessaie");
    }

    #[test]
    fn keep_awake_gets_healthz() {
        let (site, log) = serve(|_| (200, br#"{"ok":true}"#.to_vec()));
        keep_awake(&site);
        assert_eq!(log.lock().unwrap()[0].method, "GET");
        assert_eq!(log.lock().unwrap()[0].path, "/healthz");
        keep_awake("http://127.0.0.1:1/"); // offline: ignored
    }
}
