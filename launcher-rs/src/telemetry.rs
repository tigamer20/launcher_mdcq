//! Anonymous launcher telemetry: POST <serverUrl>api/launcher/telemetry, same schema as the Electron launcher
//! (start, migration, launch and error events). Fire-and-forget on one background thread: a 5 s timeout, never
//! blocks the interface, never panics, at most one queued retry, nothing sent when the server URL is unknown.
//! The install id is the "telemetryId" key of settings.json, shared with Electron so a migrated install keeps it.
use serde_json::{json, Map, Value};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const PATH: &str = "api/launcher/telemetry";
const TIMEOUT: Duration = Duration::from_secs(5);
/// A failed event (network error or 5xx) is tried once more after this delay, then dropped.
const RETRY_AFTER: Duration = Duration::from_secs(60);
/// Events waiting for the sender thread; more are dropped rather than blocking the caller.
const QUEUE: usize = 32;
const MAX_BODY: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failed,
    RolledBack,
}

impl Outcome {
    fn as_str(self) -> &'static str {
        match self {
            Outcome::Success => "success",
            Outcome::Failed => "failed",
            Outcome::RolledBack => "rolled_back",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Start { startup_ms: Option<u64> },
    Migration { target: String, outcome: Outcome, step: Option<String>, reason: Option<String> },
    Launch { prep_ms: Option<u64>, solo: Option<bool> },
    Error { code: String, message: Option<String> },
}

/// Who sends: everything in the payload besides the event itself.
#[derive(Clone, Debug, Default)]
pub struct Context {
    pub install_id: String,
    pub player: Option<String>,
    pub version: String,
    pub beta: bool,
    pub os_version: String,
    pub arch: String,
    /// The user's home folder, replaced by "~" in error messages (it usually contains their name).
    pub home: Option<String>,
}

static PROCESS_START: OnceLock<Instant> = OnceLock::new();
static INSTALL_ID: OnceLock<String> = OnceLock::new();

/// Called first thing in main(): the start event measures from here to the first frame.
pub fn mark_process_start() {
    PROCESS_START.get_or_init(Instant::now);
}

/// Milliseconds since mark_process_start(), None when it was not called.
pub fn since_start_ms() -> Option<u64> {
    PROCESS_START.get().map(|t| t.elapsed().as_millis().min(u64::MAX as u128) as u64)
}

/// Reads (or creates and saves) the install id. Called once on the main thread before the interface starts, so
/// it never races the interface's own settings writes. Without it, nothing is ever sent.
pub fn init() {
    let saved = crate::settings::load().get("telemetryId").and_then(Value::as_str).map(str::to_ascii_lowercase);
    let id = match saved.filter(|id| is_uuid_v4(id)) {
        Some(id) => id,
        None => {
            let Some(id) = new_uuid_v4() else { return };
            let mut changes = Map::new();
            changes.insert("telemetryId".into(), Value::String(id.clone()));
            // Still used for this session when the save fails; the next start will try again.
            let _ = crate::settings::save(&changes);
            id
        }
    };
    let _ = INSTALL_ID.set(id);
}

/// Queues an event; returns at once. Dropped silently when telemetry is off or the queue is full.
pub fn send(event: Event) {
    let Some(url) = endpoint(&crate::config::get().server_url) else { return };
    if INSTALL_ID.get().is_none() {
        return;
    }
    static SENDER: OnceLock<Option<SyncSender<Event>>> = OnceLock::new();
    let sender = SENDER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel(QUEUE);
        std::thread::Builder::new().name("atm-telemetry".into()).spawn(move || worker(url, rx)).ok().map(|_| tx)
    });
    if let Some(tx) = sender {
        let _ = tx.try_send(event);
    }
}

/// `.map_err(telemetry::fail("code"))`: reports the error (not a cancellation) and returns its message.
pub fn fail<E: std::fmt::Display>(code: &'static str) -> impl FnOnce(E) -> String {
    move |error| {
        let message = error.to_string();
        report_error(code, &message);
        message
    }
}

pub fn report_error(code: &str, message: &str) {
    if message.trim() == crate::control::CANCELLED {
        return;
    }
    send(Event::Error { code: code.into(), message: Some(message.into()) });
}

/// The full telemetry URL, or None when the server URL is not a usable http(s) URL.
fn endpoint(server_url: &str) -> Option<String> {
    let base = server_url.trim();
    let rest = base.strip_prefix("https://").or_else(|| base.strip_prefix("http://"))?;
    if rest.trim_matches('/').is_empty() {
        return None;
    }
    Some(format!("{}/{PATH}", base.trim_end_matches('/')))
}

fn worker(url: String, rx: Receiver<Event>) {
    let mut retry: Option<(Value, Instant)> = None;
    loop {
        let wait = retry.as_ref().map_or(Duration::from_secs(3600), |(_, at)| at.saturating_duration_since(Instant::now()));
        match rx.recv_timeout(wait) {
            Ok(event) => {
                let Some(body) = build_payload(&context(), &event) else { continue };
                if post(&url, &body) == Delivery::Retry && retry.is_none() {
                    retry = Some((body, Instant::now() + RETRY_AFTER));
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if let Some((body, _)) = retry.take() {
                    let _ = post(&url, &body);
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[derive(PartialEq, Eq)]
enum Delivery {
    Done,
    /// Network error or server error: worth one more try later.
    Retry,
}

fn post(url: &str, body: &Value) -> Delivery {
    // Compact bytes: send_json pretty-prints, which could push a body over the server's 4 KB limit.
    let Ok(bytes) = serde_json::to_vec(body) else { return Delivery::Done };
    let result = crate::http::api()
        .post(url)
        .header("Content-Type", "application/json")
        .config()
        .timeout_global(Some(TIMEOUT))
        .build()
        .send(&bytes[..]);
    match result {
        Ok(res) if res.status().is_server_error() => Delivery::Retry,
        // 204, or 400/413/429: nothing a retry would fix.
        Ok(_) => Delivery::Done,
        Err(_) => Delivery::Retry,
    }
}

/// Built on the sender thread: reads the account and settings files, so never on the interface thread.
fn context() -> Context {
    let settings = crate::settings::load();
    let beta = settings.get("beta").and_then(|b| b.get("enabled")).and_then(Value::as_bool).unwrap_or(false);
    let home = crate::paths::home();
    Context {
        install_id: INSTALL_ID.get().cloned().unwrap_or_default(),
        player: crate::account::load().map(|a| a.name),
        version: crate::config::VERSION.into(),
        beta,
        os_version: crate::minecraft::os_release().into(),
        arch: node_arch().into(),
        home: Some(home.to_string_lossy().into_owned()).filter(|h| h.len() > 1),
    }
}

/// Node's process.arch names, like the Electron launcher sends.
fn node_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "x86" => "ia32",
        "aarch64" => "arm64",
        other => other,
    }
}

fn os() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// The request body, validated like the server does; None when it would be rejected anyway.
pub fn build_payload(ctx: &Context, event: &Event) -> Option<Value> {
    if !is_uuid_v4(&ctx.install_id) || !is_version(&ctx.version) {
        return None;
    }
    let (name, data) = match event {
        Event::Start { startup_ms } => {
            let mut data = Map::new();
            if let Some(ms) = startup_ms.filter(|ms| *ms <= 600_000) {
                data.insert("startupMs".into(), json!(ms));
            }
            ("start", data)
        }
        Event::Migration { target, outcome, step, reason } => {
            let target = target.trim();
            if !is_version(target) {
                return None;
            }
            let mut data = Map::new();
            data.insert("target".into(), json!(target));
            data.insert("outcome".into(), json!(outcome.as_str()));
            put_text(&mut data, "step", step.as_deref(), 40, ctx);
            put_text(&mut data, "reason", reason.as_deref(), 120, ctx);
            ("migration", data)
        }
        Event::Launch { prep_ms, solo } => {
            let mut data = Map::new();
            if let Some(ms) = prep_ms.filter(|ms| *ms <= 3_600_000) {
                data.insert("prepMs".into(), json!(ms));
            }
            if let Some(solo) = solo {
                data.insert("solo".into(), json!(solo));
            }
            ("launch", data)
        }
        Event::Error { code, message } => {
            // The site accepts [A-Za-z0-9_.:-] only for codes (used as keys in its stats).
            let code: String = code.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-')).take(40).collect();
            if code.is_empty() {
                return None;
            }
            let mut data = Map::new();
            data.insert("code".into(), json!(code));
            put_text(&mut data, "message", message.as_deref(), 200, ctx);
            ("error", data)
        }
    };
    let mut body = Map::new();
    body.insert("installId".into(), json!(ctx.install_id));
    if let Some(player) = ctx.player.as_deref().filter(|p| is_player_name(p)) {
        body.insert("player".into(), json!(player));
    }
    body.insert("launcher".into(), json!("rust"));
    body.insert("version".into(), json!(ctx.version));
    // Same rule as the Electron launcher: a pre-release build ("2.0.0-dev") or the beta turned on.
    let beta = ctx.beta || ctx.version.contains('-');
    body.insert("channel".into(), json!(if beta { "beta" } else { "official" }));
    body.insert("os".into(), json!(os()));
    body.insert("osVersion".into(), json!(limit(ctx.os_version.trim(), 64)));
    body.insert("arch".into(), json!(limit(ctx.arch.trim(), 16)));
    body.insert("event".into(), json!(name));
    body.insert("data".into(), Value::Object(data));
    let body = Value::Object(body);
    let size = serde_json::to_vec(&body).map(|b| b.len()).unwrap_or(usize::MAX);
    (size <= MAX_BODY).then_some(body)
}

/// Optional text field: home folder hidden, trimmed, limited; left out when empty.
fn put_text(data: &mut Map<String, Value>, key: &str, value: Option<&str>, max: usize, ctx: &Context) {
    let Some(value) = value else { return };
    let value = scrub(value, ctx.home.as_deref());
    let value = limit(value.trim(), max);
    if !value.is_empty() {
        data.insert(key.into(), json!(value));
    }
}

/// Replaces the home folder (both slash styles) by "~" so messages with paths do not carry the user's name.
fn scrub(text: &str, home: Option<&str>) -> String {
    let Some(home) = home.map(|h| h.trim_end_matches(['/', '\\'])).filter(|h| h.len() > 1) else {
        return text.to_string();
    };
    let mut out = text.replace(home, "~");
    let flipped: String = home.chars().map(|c| match c { '\\' => '/', '/' => '\\', c => c }).collect();
    if flipped != home {
        out = out.replace(&flipped, "~");
    }
    out
}

/// At most `max` UTF-16 units (JavaScript's string length, which the server checks), cut on a char boundary.
fn limit(text: &str, max: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for c in text.chars() {
        units += c.len_utf16();
        if units > max {
            break;
        }
        out.push(c);
    }
    out.trim_end().to_string()
}

/// /^\d+\.\d+\.\d+(-dev)?$/
fn is_version(v: &str) -> bool {
    let core = v.strip_suffix("-dev").unwrap_or(v);
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// /^[A-Za-z0-9_]{1,16}$/
fn is_player_name(name: &str) -> bool {
    (1..=16).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn is_uuid_v4(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| if [8, 13, 18, 23].contains(&i) { *c == b'-' } else { c.is_ascii_hexdigit() })
        && b[14] == b'4'
        && matches!(b[19], b'8' | b'9' | b'a' | b'b' | b'A' | b'B')
}

fn new_uuid_v4() -> Option<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    Some(format_uuid_v4(bytes))
}

fn format_uuid_v4(mut b: [u8; 16]) -> String {
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> Context {
        Context {
            install_id: "3f2b8c1e-9a4d-4e6f-8b2a-1c3d5e7f9a0b".into(),
            player: Some("Steve_42".into()),
            version: "2.0.0".into(),
            beta: false,
            os_version: "10.0.19045".into(),
            arch: "x64".into(),
            home: Some(r"C:\Users\Jean".into()),
        }
    }

    #[test]
    fn start_event_has_the_contract_fields() {
        let body = build_payload(&ctx(), &Event::Start { startup_ms: Some(1234) }).expect("payload");
        assert_eq!(body["installId"], "3f2b8c1e-9a4d-4e6f-8b2a-1c3d5e7f9a0b");
        assert_eq!(body["player"], "Steve_42");
        assert_eq!(body["launcher"], "rust");
        assert_eq!(body["version"], "2.0.0");
        assert_eq!(body["channel"], "official");
        assert_eq!(body["os"], os());
        assert_eq!(body["osVersion"], "10.0.19045");
        assert_eq!(body["arch"], "x64");
        assert_eq!(body["event"], "start");
        assert_eq!(body["data"], json!({ "startupMs": 1234 }));
        let keys: Vec<&String> = body.as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 10);
    }

    #[test]
    fn out_of_range_durations_are_left_out() {
        let body = build_payload(&ctx(), &Event::Start { startup_ms: Some(600_001) }).unwrap();
        assert_eq!(body["data"], json!({}));
        let body = build_payload(&ctx(), &Event::Launch { prep_ms: Some(3_600_001), solo: Some(true) }).unwrap();
        assert_eq!(body["data"], json!({ "solo": true }));
        let body = build_payload(&ctx(), &Event::Launch { prep_ms: Some(42_000), solo: None }).unwrap();
        assert_eq!(body["data"], json!({ "prepMs": 42_000 }));
    }

    #[test]
    fn beta_channel_and_invalid_player_name() {
        let mut c = ctx();
        c.beta = true;
        c.player = Some("not a name!".into());
        let body = build_payload(&c, &Event::Start { startup_ms: None }).unwrap();
        assert_eq!(body["channel"], "beta");
        assert!(body.get("player").is_none());
        c.player = Some("a_name_that_is_far_too_long".into());
        assert!(build_payload(&c, &Event::Start { startup_ms: None }).unwrap().get("player").is_none());
        let mut c = ctx();
        c.version = "2.0.0-dev".into();
        let body = build_payload(&c, &Event::Start { startup_ms: None }).unwrap();
        assert_eq!(body["channel"], "beta", "a pre-release build is on the beta channel");
    }

    #[test]
    fn migration_event() {
        let event = Event::Migration { target: "2.0.0".into(), outcome: Outcome::Success, step: None, reason: Some("  ".into()) };
        let body = build_payload(&ctx(), &event).unwrap();
        assert_eq!(body["event"], "migration");
        assert_eq!(body["data"], json!({ "target": "2.0.0", "outcome": "success" }));
        let event = Event::Migration { target: "2.0.0-dev".into(), outcome: Outcome::RolledBack, step: Some("swap".into()), reason: Some("x".repeat(300)) };
        let body = build_payload(&ctx(), &event).unwrap();
        assert_eq!(body["data"]["outcome"], "rolled_back");
        assert_eq!(body["data"]["step"], "swap");
        assert_eq!(body["data"]["reason"].as_str().unwrap().len(), 120);
        let bad = Event::Migration { target: "v2".into(), outcome: Outcome::Failed, step: None, reason: None };
        assert!(build_payload(&ctx(), &bad).is_none());
    }

    #[test]
    fn error_event_is_limited_and_hides_the_home_folder() {
        let event = Event::Error {
            code: "modpack_sync".into(),
            message: Some(r"Impossible d'écrire C:\Users\Jean\AppData\Roaming\.atm\mods\a.jar (et C:/Users/Jean/x)".into()),
        };
        let body = build_payload(&ctx(), &event).unwrap();
        assert_eq!(body["data"]["code"], "modpack_sync");
        assert_eq!(body["data"]["message"], r"Impossible d'écrire ~\AppData\Roaming\.atm\mods\a.jar (et ~/x)");
        let long = Event::Error { code: "c".repeat(60), message: Some("é".repeat(500)) };
        let body = build_payload(&ctx(), &long).unwrap();
        assert_eq!(body["data"]["code"].as_str().unwrap().len(), 40);
        assert_eq!(body["data"]["message"].as_str().unwrap().chars().count(), 200);
        assert!(build_payload(&ctx(), &Event::Error { code: "  ".into(), message: None }).is_none());
        let odd = build_payload(&ctx(), &Event::Error { code: "a b\u{202e}c/é".into(), message: None }).unwrap();
        assert_eq!(odd["data"]["code"], "abc");
    }

    #[test]
    fn invalid_context_sends_nothing() {
        let mut c = ctx();
        c.install_id = "not-a-uuid".into();
        assert!(build_payload(&c, &Event::Start { startup_ms: None }).is_none());
        let mut c = ctx();
        c.version = "2.0.0-beta".into();
        assert!(build_payload(&c, &Event::Start { startup_ms: None }).is_none());
    }

    #[test]
    fn long_os_fields_are_cut() {
        let mut c = ctx();
        c.os_version = "9".repeat(100);
        c.arch = "a".repeat(30);
        let body = build_payload(&c, &Event::Start { startup_ms: None }).unwrap();
        assert_eq!(body["osVersion"].as_str().unwrap().len(), 64);
        assert_eq!(body["arch"].as_str().unwrap().len(), 16);
        assert!(serde_json::to_vec(&body).unwrap().len() <= MAX_BODY);
    }

    #[test]
    fn version_and_name_rules() {
        assert!(is_version("2.0.0"));
        assert!(is_version("1.5.10-dev"));
        assert!(!is_version("2.0"));
        assert!(!is_version("2.0.0-rc"));
        assert!(!is_version("2..0"));
        assert!(is_player_name("A"));
        assert!(!is_player_name(""));
        assert!(!is_player_name("é"));
    }

    #[test]
    fn uuid_generation_and_check() {
        let id = format_uuid_v4([0xff; 16]);
        assert_eq!(id, "ffffffff-ffff-4fff-bfff-ffffffffffff");
        assert!(is_uuid_v4(&id));
        let id = format_uuid_v4([0; 16]);
        assert_eq!(id, "00000000-0000-4000-8000-000000000000");
        assert!(is_uuid_v4(&id));
        assert!(is_uuid_v4(&new_uuid_v4().unwrap()));
        assert!(!is_uuid_v4("3f2b8c1e-9a4d-1e6f-8b2a-1c3d5e7f9a0b"));
        assert!(!is_uuid_v4("3f2b8c1e-9a4d-4e6f-cb2a-1c3d5e7f9a0b"));
        assert!(!is_uuid_v4("3f2b8c1e9a4d4e6f8b2a1c3d5e7f9a0b"));
    }

    #[test]
    fn endpoint_needs_a_real_server_url() {
        assert_eq!(endpoint("https://site.example/").as_deref(), Some("https://site.example/api/launcher/telemetry"));
        assert_eq!(endpoint("http://127.0.0.1:8099").as_deref(), Some("http://127.0.0.1:8099/api/launcher/telemetry"));
        assert_eq!(endpoint("/"), None);
        assert_eq!(endpoint(""), None);
        assert_eq!(endpoint("https:///"), None);
        assert_eq!(endpoint("ftp://x/"), None);
    }

    /// Local loopback only: checks the request the sender thread makes and how answers are classified.
    #[test]
    fn posts_json_and_classifies_answers() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = endpoint(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for status in ["204 No Content", "503 Service Unavailable"] {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let n = stream.read(&mut chunk).unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&buf);
                    if let Some(end) = text.find("\r\n\r\n") {
                        let len = text.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                        if buf.len() >= end + 4 + len { break; }
                    }
                    if n == 0 { break; }
                }
                write!(stream, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                requests.push(String::from_utf8_lossy(&buf).into_owned());
            }
            requests
        });
        let body = build_payload(&ctx(), &Event::Launch { prep_ms: Some(5), solo: Some(false) }).unwrap();
        assert!(post(&url, &body) == Delivery::Done);
        assert!(post(&url, &body) == Delivery::Retry);
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("POST /api/launcher/telemetry HTTP/1.1"));
        assert!(requests[0].to_ascii_lowercase().contains("content-type: application/json"));
        assert!(requests[0].contains("\"event\":\"launch\""), "{}", requests[0]);
        // Nobody listening: a network error, worth the single retry.
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let dead = endpoint(&format!("http://{}/", closed.local_addr().unwrap())).unwrap();
        drop(closed);
        assert!(post(&dead, &body) == Delivery::Retry);
    }

    #[test]
    fn limit_counts_utf16_units() {
        assert_eq!(limit("😀😀", 3), "😀");
        assert_eq!(limit("abc ", 4), "abc");
    }
}
