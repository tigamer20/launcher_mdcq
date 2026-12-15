//! Microsoft account login: Microsoft -> Xbox Live -> XSTS -> Minecraft (port of auth.js).
//! Unlike Electron (embedded window + nativeclient redirect), Rust has no webview: the login page opens in the
//! system browser and Microsoft redirects to a one-shot server on http://localhost:<port> (authorization code + PKCE).
use crate::account::{self, Account};
use crate::http::{api, Result};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MS_OAUTH: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0";
const SCOPE: &str = "XboxLive.signin offline_access";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

pub const CANCELLED: &str = "Connexion annulée.";
const TIMED_OUT: &str = "Connexion trop longue, réessaie.";
const NOT_LOGGED_IN: &str = "Connecte-toi avec ton compte Microsoft.";
const MS_REFUSED: &str = "Connexion Microsoft refusée.";
const MC_UNREACHABLE: &str = "Connexion aux serveurs Minecraft impossible.";
const SAVE_FAILED: &str = "Impossible d'enregistrer le compte.";

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Opens the Microsoft login page in the browser, waits for the answer and saves the account.
/// Blocking (run it on a thread); set `cancel` to stop waiting (the UI's "Annuler").
pub fn login(client_id: &str, cancel: &AtomicBool) -> Result<Account> {
    let account = login_with(&Endpoints::live(), client_id, cancel, LOGIN_TIMEOUT, open_url)?;
    account::save(&account).map_err(|_| SAVE_FAILED)?;
    Ok(account)
}

/// Gets a fresh Minecraft token for the saved account (used every time the game starts).
pub fn refresh(client_id: &str) -> Result<Account> {
    let saved = account::load().ok_or(NOT_LOGGED_IN)?;
    let account = refresh_with(&Endpoints::live(), client_id, &saved)?;
    // Not written back if an admin logout happened during the refresh.
    match account::save_if_unchanged(&saved, &account) {
        Ok(true) => Ok(account),
        Ok(false) => Err(NOT_LOGGED_IN.into()),
        Err(_) => Err(SAVE_FAILED.into()),
    }
}

/// Opens a web page in the default browser (Windows ShellExecute, Linux xdg-open). Only http(s) links,
/// so a bad value can never run a local program.
pub fn open_url(url: &str) -> std::io::Result<()> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "not an http(s) URL"));
    }
    open_url_os(url)
}

/// The whole login without saving; `open` shows the page (the browser, or a fake one in tests).
fn login_with(
    ep: &Endpoints,
    client_id: &str,
    cancel: &AtomicBool,
    timeout: Duration,
    open: impl Fn(&str) -> std::io::Result<()>,
) -> Result<Account> {
    let pkce = Pkce::new()?;
    let state = random_token(16)?;
    let server = Loopback::bind()?;
    let redirect_uri = server.redirect_uri();
    let url = authorize_url(ep, client_id, &redirect_uri, &pkce.challenge, &state);
    if open(&url).is_err() {
        return Err("Impossible d'ouvrir le navigateur pour la connexion Microsoft.".into());
    }
    let code = server.wait_for_code(&state, cancel, timeout)?;
    let tokens = post_form(
        &format!("{}/token", ep.ms_oauth),
        &[
            ("client_id", client_id),
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("code_verifier", &pkce.verifier),
            ("redirect_uri", &redirect_uri),
            ("scope", SCOPE),
        ],
    )?;
    // Without a refresh token the account could never be loaded again (the JS refused to store it too).
    let refresh_token = str_field(&tokens, "refresh_token").ok_or(MS_REFUSED)?.to_string();
    let mut account = minecraft_login(ep, ms_access_token(&tokens)?)?;
    account.refresh_token = refresh_token;
    account.login_at = Some(now_ms());
    Ok(account)
}

// ---------------------------------------------------------------------------
// Endpoints (overridable so the whole chain can be tested against a local fake server)
// ---------------------------------------------------------------------------

struct Endpoints {
    ms_oauth: String,
    xbl: String,
    xsts: String,
    mc_login: String,
    mc_profile: String,
}

impl Endpoints {
    fn live() -> Self {
        Endpoints {
            ms_oauth: MS_OAUTH.into(),
            xbl: "https://user.auth.xboxlive.com/user/authenticate".into(),
            xsts: "https://xsts.auth.xboxlive.com/xsts/authorize".into(),
            mc_login: "https://api.minecraftservices.com/authentication/login_with_xbox".into(),
            mc_profile: "https://api.minecraftservices.com/minecraft/profile".into(),
        }
    }
}

/// Same request as auth.js refresh: no redirect_uri (refresh grants don't need one, and the Electron tokens
/// were issued for the nativeclient redirect). Keeps loginAt; keeps the old refresh token if none comes back.
fn refresh_with(ep: &Endpoints, client_id: &str, saved: &Account) -> Result<Account> {
    let tokens = post_form(
        &format!("{}/token", ep.ms_oauth),
        &[
            ("client_id", client_id),
            ("grant_type", "refresh_token"),
            ("refresh_token", &saved.refresh_token),
            ("scope", SCOPE),
        ],
    )
    .map_err(|_| "Ta session a expiré, reconnecte-toi.")?;
    let mut account = minecraft_login(ep, ms_access_token(&tokens)?)?;
    account.refresh_token = str_field(&tokens, "refresh_token").unwrap_or(&saved.refresh_token).to_string();
    account.login_at = saved.login_at;
    Ok(account)
}

fn ms_access_token(tokens: &Value) -> Result<&str> {
    Ok(str_field(tokens, "access_token").ok_or(MS_REFUSED)?)
}

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------------------
// HTTP helpers
// ---------------------------------------------------------------------------

fn post_form(url: &str, data: &[(&str, &str)]) -> Result<Value> {
    let mut res = api().post(url).send_form(data.iter().copied()).map_err(|_| "Connexion à Microsoft impossible.")?;
    let ok = res.status().is_success();
    let json: Value = res.body_mut().read_json().unwrap_or(Value::Null);
    if !ok {
        let msg = str_field(&json, "error_description").unwrap_or(MS_REFUSED);
        return Err(msg.to_string().into());
    }
    Ok(json)
}

struct Reply {
    ok: bool,
    status: u16,
    json: Value,
}

/// Like auth.js postJson: a body that isn't JSON becomes {errorMessage: first 200 chars} to explain the error.
fn post_json(url: &str, body: &Value) -> Result<Reply> {
    let mut res = api().post(url).header("Accept", "application/json").send_json(body)?;
    let status = res.status().as_u16();
    let text = res.body_mut().read_to_string().unwrap_or_default();
    let json = if text.is_empty() {
        json!({})
    } else {
        serde_json::from_str(&text).unwrap_or_else(|_| json!({ "errorMessage": text.chars().take(200).collect::<String>() }))
    };
    Ok(Reply { ok: (200..300).contains(&status), status, json })
}

// ---------------------------------------------------------------------------
// Xbox Live + Minecraft
// ---------------------------------------------------------------------------

fn xsts_error(xerr: Option<u64>) -> &'static str {
    match xerr {
        Some(2148916233) => "Ce compte Microsoft n'a pas de profil Xbox. Crée-en un sur xbox.com puis réessaie.",
        Some(2148916235) => "Xbox Live n'est pas disponible dans ton pays.",
        Some(2148916236) | Some(2148916237) => "Ce compte doit être vérifié comme adulte (Corée du Sud).",
        Some(2148916238) => "Ce compte est un compte enfant: il doit être ajouté à une famille Microsoft par un adulte.",
        _ => "Autorisation Xbox refusée.",
    }
}

/// Minecraft's answer when it refuses the login, explained (the code and message help to find the cause).
fn minecraft_error(status: u16, json: &Value) -> String {
    let detail = ["errorMessage", "error_description", "error"]
        .iter()
        .find_map(|k| json.get(*k).and_then(Value::as_str).filter(|s| !s.is_empty()))
        .unwrap_or("");
    let raw = if detail.is_empty() { format!("({status})") } else { format!("({status} : {detail})") };
    if detail.to_lowercase().contains("invalid app registration") {
        return format!("Microsoft n'autorise pas encore cette application pour Minecraft {raw}. Vérifie que l'ID approuvé par Microsoft est celui de launcher.config.json, puis publie une nouvelle version du launcher.");
    }
    if status == 429 {
        return format!("Trop de connexions d'affilée, réessaie dans quelques minutes {raw}.");
    }
    if status >= 500 {
        return format!("Les serveurs de Minecraft ont un problème en ce moment, réessaie plus tard {raw}.");
    }
    format!("Connexion aux serveurs Minecraft impossible {raw}.")
}

/// Microsoft access token -> Minecraft name, uuid and access token (refresh_token/login_at left empty).
fn minecraft_login(ep: &Endpoints, ms_access_token: &str) -> Result<Account> {
    let xbl = post_json(
        &ep.xbl,
        &json!({
            "Properties": { "AuthMethod": "RPS", "SiteName": "user.auth.xboxlive.com", "RpsTicket": format!("d={ms_access_token}") },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT",
        }),
    )
    .map_err(|_| "Connexion à Xbox Live impossible.")?;
    let xbl_token = match (xbl.ok, str_field(&xbl.json, "Token")) {
        (true, Some(t)) => t.to_string(),
        _ => return Err("Connexion à Xbox Live impossible.".into()),
    };

    let xsts = post_json(
        &ep.xsts,
        &json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl_token] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT",
        }),
    )
    .map_err(|_| "Connexion à Xbox Live impossible.")?;
    if !xsts.ok {
        return Err(xsts_error(xsts.json.get("XErr").and_then(Value::as_u64)).into());
    }
    let user_hash = xsts.json.pointer("/DisplayClaims/xui/0/uhs").and_then(Value::as_str);
    let (user_hash, xsts_token) = match (user_hash, str_field(&xsts.json, "Token")) {
        (Some(h), Some(t)) => (h, t),
        _ => return Err("Autorisation Xbox refusée.".into()),
    };

    let mc = post_json(&ep.mc_login, &json!({ "identityToken": format!("XBL3.0 x={user_hash};{xsts_token}") }))
        .map_err(|_| MC_UNREACHABLE)?;
    if !mc.ok {
        return Err(minecraft_error(mc.status, &mc.json).into());
    }
    let access_token = str_field(&mc.json, "access_token").ok_or_else(|| minecraft_error(mc.status, &mc.json))?;

    let mut res = api()
        .get(&ep.mc_profile)
        .header("Authorization", &format!("Bearer {access_token}"))
        .call()
        .map_err(|_| MC_UNREACHABLE)?;
    let status = res.status().as_u16();
    if status == 404 {
        return Err("Ce compte ne possède pas Minecraft Java Edition.".into());
    }
    if !(200..300).contains(&status) {
        return Err(format!("Impossible de lire le profil Minecraft ({status}).").into());
    }
    let profile: Value = res.body_mut().read_json().unwrap_or(Value::Null);
    match (str_field(&profile, "name"), str_field(&profile, "id")) {
        (Some(name), Some(id)) => Ok(Account {
            name: name.to_string(),
            uuid: id.to_string(),
            access_token: access_token.to_string(),
            refresh_token: String::new(),
            login_at: None,
        }),
        _ => Err(format!("Impossible de lire le profil Minecraft ({status}).").into()),
    }
}

// ---------------------------------------------------------------------------
// OAuth: PKCE, state, authorize URL
// ---------------------------------------------------------------------------

struct Pkce {
    verifier: String,
    challenge: String,
}

impl Pkce {
    fn new() -> Result<Self> {
        let verifier = random_token(32)?;
        Ok(Pkce { challenge: pkce_challenge(&verifier), verifier })
    }
}

fn b64url(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// S256: base64url(sha256(verifier)), no padding.
fn pkce_challenge(verifier: &str) -> String {
    use sha2::{Digest, Sha256};
    b64url(Sha256::digest(verifier.as_bytes()).as_slice())
}

fn random_token(len: usize) -> Result<String> {
    let mut buf = vec![0u8; len];
    getrandom::fill(&mut buf).map_err(|e| format!("Générateur aléatoire indisponible: {e}"))?;
    Ok(b64url(&buf))
}

fn authorize_url(ep: &Endpoints, client_id: &str, redirect_uri: &str, challenge: &str, state: &str) -> String {
    let params = [
        ("client_id", client_id),
        ("response_type", "code"),
        ("redirect_uri", redirect_uri),
        ("scope", SCOPE),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("prompt", "select_account"),
    ];
    let query: Vec<String> = params.iter().map(|(k, v)| format!("{k}={}", percent_encode(v))).collect();
    format!("{}/authorize?{}", ep.ms_oauth, query.join("&"))
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------------------
// Loopback redirect server
// ---------------------------------------------------------------------------

/// What Microsoft sent back on the redirect.
#[derive(Debug, Default, PartialEq)]
struct Redirect {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// "GET /?code=...&state=... HTTP/1.1" -> the parameters; None for other requests (favicon...).
fn parse_redirect(request_line: &str) -> Option<Redirect> {
    let mut parts = request_line.split_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    let target = parts.next()?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/" {
        return None;
    }
    let mut r = Redirect::default();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let v = Some(percent_decode(v));
        match percent_decode(k).as_str() {
            "code" => r.code = v,
            "state" => r.state = v,
            "error" => r.error = v,
            "error_description" => r.error_description = v,
            _ => {}
        }
    }
    if r.code.is_none() && r.error.is_none() {
        return None;
    }
    Some(r)
}

struct Loopback {
    listeners: Vec<TcpListener>,
    port: u16,
}

impl Loopback {
    /// 127.0.0.1 on a free port, plus [::1] on the same port when possible (browsers may resolve
    /// "localhost" to either).
    fn bind() -> Result<Self> {
        let v4 = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("Connexion Microsoft impossible: {e}"))?;
        let port = v4.local_addr()?.port();
        let mut listeners = vec![v4];
        if let Ok(v6) = TcpListener::bind(SocketAddr::from((Ipv6Addr::LOCALHOST, port))) {
            listeners.push(v6);
        }
        for l in &listeners {
            l.set_nonblocking(true)?;
        }
        Ok(Loopback { listeners, port })
    }

    fn redirect_uri(&self) -> String {
        format!("http://localhost:{}", self.port)
    }

    /// Answers browser requests until the redirect with our state arrives; returns the authorization code.
    /// Each connection is read on its own short thread: a browser's speculative socket that never sends
    /// anything must not delay the real redirect, the cancel button or the timeout.
    fn wait_for_code(&self, state: &str, cancel: &AtomicBool, timeout: Duration) -> Result<String> {
        let deadline = Instant::now() + timeout;
        let (tx, rx) = mpsc::channel::<Result<String>>();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            if Instant::now() >= deadline {
                return Err(TIMED_OUT.into());
            }
            if let Ok(result) = rx.try_recv() {
                return result;
            }
            let mut idle = true;
            for l in &self.listeners {
                match l.accept() {
                    Ok((stream, _)) => {
                        idle = false;
                        let (tx, state) = (tx.clone(), state.to_string());
                        std::thread::spawn(move || {
                            if let Some(result) = handle_request(stream, &state) {
                                let _ = tx.send(result);
                            }
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(_) => {}
                }
            }
            if idle {
                // Also wakes up as soon as a handler thread has the answer.
                if let Ok(result) = rx.recv_timeout(Duration::from_millis(100)) {
                    return result;
                }
            }
        }
    }
}

/// None: not our redirect (favicon, wrong state), keep waiting.
fn handle_request(mut stream: TcpStream, state: &str) -> Option<Result<String>> {
    // Accepted sockets inherit non-blocking mode on Windows.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    // Read the whole header (a GET has no body): closing with unread data would reset the connection.
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    while !buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() < 16 * 1024 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&buf);
    let line = text.lines().next().unwrap_or("");
    let Some(r) = parse_redirect(line) else {
        respond(&mut stream, "404 Not Found", "");
        return None;
    };
    if r.state.as_deref() != Some(state) {
        // Not the login we started (old tab, another site): refuse it and keep waiting for the real one.
        respond(&mut stream, "400 Bad Request", &page(false, "Cette demande de connexion ne vient pas du launcher."));
        return None;
    }
    match r.code {
        Some(code) if r.error.is_none() => {
            respond(&mut stream, "200 OK", &page(true, ""));
            Some(Ok(code))
        }
        _ => {
            let msg = r.error_description.filter(|s| !s.is_empty()).unwrap_or_else(|| CANCELLED.to_string());
            respond(&mut stream, "200 OK", &page(false, &msg));
            Some(Err(msg.into()))
        }
    }
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn page(ok: bool, error: &str) -> String {
    let (title, text, color) = if ok {
        ("Connexion réussie".to_string(), "Connexion réussie, tu peux fermer cet onglet et retourner au launcher.".to_string(), "#3fb950")
    } else {
        (
            "Connexion échouée".to_string(),
            format!("La connexion a échoué : {}<br>Ferme cet onglet et réessaie depuis le launcher.", html_escape(error)),
            "#f85149",
        )
    };
    format!(
        "<!doctype html><html lang=\"fr\"><head><meta charset=\"utf-8\"><title>ATM Launcher - {title}</title>\
<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"></head>\
<body style=\"margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:#16181d;color:#e6e6e6;font-family:system-ui,sans-serif\">\
<div style=\"max-width:480px;padding:32px;text-align:center;border-radius:12px;background:#20232a\">\
<h1 style=\"color:{color};font-size:22px;margin:0 0 12px\">{title}</h1><p style=\"line-height:1.5;margin:0\">{text}</p></div></body></html>"
    )
}

// ---------------------------------------------------------------------------
// Browser
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn open_url_os(url: &str) -> std::io::Result<()> {
    use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let verb = wide("open");
    let file = wide(url);
    // SAFETY: the struct is zero-initialised as the API expects and the strings outlive the call.
    // COM must be initialised on this thread first: some URL handlers are COM objects (MSDN, ShellExecuteEx).
    unsafe {
        let com = CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.nShow = 1; // SW_SHOWNORMAL
        let ok = ShellExecuteExW(&mut info) != 0;
        let err = std::io::Error::last_os_error();
        // S_OK or S_FALSE: this call owns one initialisation to undo (not when the thread was already MTA).
        if com >= 0 {
            CoUninitialize();
        }
        if !ok {
            return Err(err);
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn open_url_os(url: &str) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    let mut child = Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Reap it in the background so it never stays a zombie.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_rfc7636_vector() {
        assert_eq!(pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let p = Pkce::new().unwrap();
        assert_eq!(p.verifier.len(), 43);
        assert_eq!(p.challenge, pkce_challenge(&p.verifier));
        assert_ne!(random_token(16).unwrap(), random_token(16).unwrap());
    }

    #[test]
    fn authorize_url_params() {
        let url = authorize_url(&Endpoints::live(), "cid", "http://localhost:5555", "chal", "st");
        assert!(url.starts_with("https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?client_id=cid&"));
        assert!(url.contains("redirect_uri=http%3A%2F%2Flocalhost%3A5555&"));
        assert!(url.contains("scope=XboxLive.signin%20offline_access&"));
        assert!(url.contains("code_challenge=chal&code_challenge_method=S256&state=st&prompt=select_account"));
    }

    #[test]
    fn redirect_parsing() {
        let r = parse_redirect("GET /?code=M.C5_BAY.2%2Fabc-_x&state=xyz HTTP/1.1").unwrap();
        assert_eq!(r.code.as_deref(), Some("M.C5_BAY.2/abc-_x"));
        assert_eq!(r.state.as_deref(), Some("xyz"));
        assert_eq!(r.error, None);

        let r = parse_redirect("GET /?error=access_denied&error_description=The+user+has+denied%20access.&state=s HTTP/1.1").unwrap();
        assert_eq!(r.error.as_deref(), Some("access_denied"));
        assert_eq!(r.error_description.as_deref(), Some("The user has denied access."));
        assert_eq!(r.code, None);

        // Repeated parameter: the last one wins (state cannot be smuggled by an earlier copy).
        let r = parse_redirect("GET /?code=a&state=evil&state=good&code=b HTTP/1.1").unwrap();
        assert_eq!((r.code.as_deref(), r.state.as_deref()), (Some("b"), Some("good")));
        // Error redirect without state: parsed, then refused by the state check.
        let r = parse_redirect("GET /?error=server_error HTTP/1.1").unwrap();
        assert_eq!((r.error.as_deref(), r.state), (Some("server_error"), None));

        assert_eq!(parse_redirect("GET /favicon.ico HTTP/1.1"), None);
        assert_eq!(parse_redirect("GET / HTTP/1.1"), None);
        assert_eq!(parse_redirect("POST /?code=a HTTP/1.1"), None);
        assert_eq!(parse_redirect(""), None);
        assert_eq!(percent_decode("a%2"), "a%2");
        assert_eq!(percent_decode("%C3%A9t%C3%A9%"), "été%");
    }

    #[test]
    fn xsts_errors() {
        assert!(xsts_error(Some(2148916233)).contains("pas de profil Xbox"));
        assert!(xsts_error(Some(2148916235)).contains("pas disponible dans ton pays"));
        assert_eq!(xsts_error(Some(2148916236)), xsts_error(Some(2148916237)));
        assert!(xsts_error(Some(2148916238)).contains("compte enfant"));
        assert_eq!(xsts_error(Some(1)), "Autorisation Xbox refusée.");
        assert_eq!(xsts_error(None), "Autorisation Xbox refusée.");
    }

    #[test]
    fn minecraft_errors() {
        let e = minecraft_error(403, &json!({ "errorMessage": "Invalid app registration, see https://aka.ms/AppRegInfo" }));
        assert!(e.starts_with("Microsoft n'autorise pas encore cette application pour Minecraft (403 : Invalid app registration"));
        assert_eq!(minecraft_error(429, &json!({})), "Trop de connexions d'affilée, réessaie dans quelques minutes (429).");
        assert!(minecraft_error(503, &json!({ "error": "x" })).ends_with("plus tard (503 : x)."));
        assert_eq!(minecraft_error(400, &json!({ "error_description": "bad" })), "Connexion aux serveurs Minecraft impossible (400 : bad).");
    }

    /// Plays the browser: sends requests to the loopback server like Microsoft's redirect would.
    fn browser_hit(port: u16, path: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\nUser-Agent: test\r\n\r\n").unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    #[test]
    fn loopback_flow() {
        let server = Loopback::bind().unwrap();
        let port = server.port;
        assert_eq!(server.redirect_uri(), format!("http://localhost:{port}"));
        let browser = std::thread::spawn(move || {
            let a = browser_hit(port, "/favicon.ico");
            let b = browser_hit(port, "/?code=wrong&state=other");
            let c = browser_hit(port, "/?code=good%2Bcode&state=st");
            (a, b, c)
        });
        let cancel = AtomicBool::new(false);
        let code = server.wait_for_code("st", &cancel, Duration::from_secs(10)).unwrap();
        assert_eq!(code, "good+code");
        let (a, b, c) = browser.join().unwrap();
        assert!(a.starts_with("HTTP/1.1 404"));
        assert!(b.starts_with("HTTP/1.1 400") && b.contains("ne vient pas du launcher"));
        assert!(c.starts_with("HTTP/1.1 200") && c.contains("tu peux fermer cet onglet"));

        let server = Loopback::bind().unwrap();
        let port = server.port;
        let browser = std::thread::spawn(move || browser_hit(port, "/?error=access_denied&error_description=Refus%C3%A9+%3Cb%3E&state=s2"));
        let err = server.wait_for_code("s2", &cancel, Duration::from_secs(10)).unwrap_err();
        assert_eq!(err.to_string(), "Refusé <b>");
        assert!(browser.join().unwrap().contains("Refusé &lt;b&gt;"));
    }

    #[test]
    fn loopback_error_without_state_is_refused() {
        let server = Loopback::bind().unwrap();
        let port = server.port;
        let browser = std::thread::spawn(move || {
            let a = browser_hit(port, "/?error=server_error");
            let b = browser_hit(port, "/?code=c&state=s");
            (a, b)
        });
        let cancel = AtomicBool::new(false);
        assert_eq!(server.wait_for_code("s", &cancel, Duration::from_secs(10)).unwrap(), "c");
        assert!(browser.join().unwrap().0.starts_with("HTTP/1.1 400"));
    }

    #[test]
    fn idle_socket_does_not_block_the_redirect_or_cancel() {
        let server = Loopback::bind().unwrap();
        let port = server.port;
        // Speculative sockets that never send anything.
        let idle: Vec<TcpStream> = (0..3).map(|_| TcpStream::connect(("127.0.0.1", port)).unwrap()).collect();
        let browser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            browser_hit(port, "/?code=c&state=s")
        });
        let cancel = AtomicBool::new(false);
        let start = Instant::now();
        assert_eq!(server.wait_for_code("s", &cancel, Duration::from_secs(10)).unwrap(), "c");
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
        browser.join().unwrap();

        let server = Loopback::bind().unwrap();
        let _idle2 = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            c2.store(true, Ordering::Relaxed);
        });
        let start = Instant::now();
        assert_eq!(server.wait_for_code("s", &cancel, Duration::from_secs(10)).unwrap_err().to_string(), CANCELLED);
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
        drop(idle);
    }

    #[test]
    fn loopback_cancel_and_timeout() {
        let server = Loopback::bind().unwrap();
        let cancel = AtomicBool::new(true);
        assert_eq!(server.wait_for_code("s", &cancel, Duration::from_secs(10)).unwrap_err().to_string(), CANCELLED);
        cancel.store(false, Ordering::Relaxed);
        assert_eq!(server.wait_for_code("s", &cancel, Duration::from_millis(150)).unwrap_err().to_string(), TIMED_OUT);
    }

    #[test]
    fn open_url_rejects_non_http() {
        assert!(open_url("file:///etc/passwd").is_err());
        assert!(open_url("calc.exe").is_err());
    }

    /// A fake Microsoft/Xbox/Minecraft for the whole chain. `answer(path, body) -> (status, body)`.
    fn fake_server(answer: fn(&str, &str) -> (u16, String)) -> (String, std::thread::JoinHandle<Vec<(String, String)>>) {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            l.set_nonblocking(true).unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            while Instant::now() < deadline {
                let Ok((mut s, _)) = l.accept() else {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                };
                s.set_nonblocking(false).unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let (head_end, len) = loop {
                    let n = s.read(&mut chunk).unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..i]).to_lowercase();
                        let len = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()))
                            .unwrap_or(0);
                        break (i + 4, len);
                    }
                };
                while buf.len() < head_end + len {
                    let n = s.read(&mut chunk).unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                }
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let path = head.split_whitespace().nth(1).unwrap().to_string();
                let body = String::from_utf8_lossy(&buf[head_end..]).to_string();
                let auth = head.lines().find(|l| l.to_lowercase().starts_with("authorization:")).unwrap_or("").to_string();
                let (status, reply) = answer(&path, &body);
                write!(s, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
                let done = path == "/profile";
                seen.push((path, if auth.is_empty() { body.split_whitespace().collect() } else { auth.to_lowercase() }));
                if done {
                    break;
                }
            }
            seen
        });
        (base, handle)
    }

    fn fake_endpoints(base: &str) -> Endpoints {
        Endpoints {
            ms_oauth: format!("{base}/oauth"),
            xbl: format!("{base}/xbl"),
            xsts: format!("{base}/xsts"),
            mc_login: format!("{base}/mc"),
            mc_profile: format!("{base}/profile"),
        }
    }

    fn no_proxy() -> bool {
        // The fake server is plain http on 127.0.0.1: skip if an HTTP proxy would intercept it.
        ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"].iter().any(|k| std::env::var(k).is_ok_and(|v| !v.is_empty()))
    }

    #[test]
    fn refresh_chain_against_fake_server() {
        if no_proxy() {
            eprintln!("skipped: HTTP proxy set");
            return;
        }
        let (base, server) = fake_server(|path, _| match path {
            "/oauth/token" => (200, r#"{"access_token":"MS","refresh_token":"NEWRT"}"#.into()),
            "/xbl" => (200, r#"{"Token":"XBL"}"#.into()),
            "/xsts" => (200, r#"{"Token":"XSTS","DisplayClaims":{"xui":[{"uhs":"HASH"}]}}"#.into()),
            "/mc" => (200, r#"{"access_token":"MCTOKEN"}"#.into()),
            "/profile" => (200, r#"{"id":"abcdef0123456789abcdef0123456789","name":"Steve"}"#.into()),
            _ => (404, "{}".into()),
        });
        let saved = Account { refresh_token: "OLDRT".into(), login_at: Some(42), ..Default::default() };
        let a = refresh_with(&fake_endpoints(&base), "cid", &saved).unwrap();
        assert_eq!(a.name, "Steve");
        assert_eq!(a.uuid, "abcdef0123456789abcdef0123456789");
        assert_eq!(a.access_token, "MCTOKEN");
        assert_eq!(a.refresh_token, "NEWRT");
        assert_eq!(a.login_at, Some(42));
        let seen = server.join().unwrap();
        let token_body = &seen[0].1;
        assert!(token_body.contains("grant_type=refresh_token") && token_body.contains("refresh_token=OLDRT"));
        assert!(!token_body.contains("redirect_uri"));
        assert!(seen[1].1.contains("\"RpsTicket\":\"d=MS\""), "{}", seen[1].1);
        assert!(seen[2].1.contains("\"UserTokens\":[\"XBL\"]"));
        assert!(seen[3].1.contains("\"XBL3.0x=HASH;XSTS\""));
        assert_eq!(seen[4].1, "authorization: bearer mctoken");
    }

    #[test]
    fn refresh_errors_against_fake_server() {
        if no_proxy() {
            return;
        }
        let (base, _server) = fake_server(|_, _| (400, r#"{"error":"invalid_grant","error_description":"expired"}"#.into()));
        let saved = Account { refresh_token: "OLDRT".into(), ..Default::default() };
        let e = refresh_with(&fake_endpoints(&base), "cid", &saved).unwrap_err();
        assert_eq!(e.to_string(), "Ta session a expiré, reconnecte-toi.");

        let (base, server) = fake_server(|path, _| match path {
            "/oauth/token" => (200, r#"{"access_token":"MS"}"#.into()),
            "/xbl" => (200, r#"{"Token":"XBL"}"#.into()),
            "/xsts" => (200, r#"{"Token":"XSTS","DisplayClaims":{"xui":[{"uhs":"HASH"}]}}"#.into()),
            "/mc" => (200, r#"{"access_token":"MCTOKEN"}"#.into()),
            _ => (404, "{}".into()),
        });
        let e = refresh_with(&fake_endpoints(&base), "cid", &saved).unwrap_err();
        assert_eq!(e.to_string(), "Ce compte ne possède pas Minecraft Java Edition.");
        server.join().unwrap();

        let (base, _server) = fake_server(|path, _| match path {
            "/oauth/token" => (200, r#"{"access_token":"MS"}"#.into()),
            "/xbl" => (200, r#"{"Token":"XBL"}"#.into()),
            _ => (401, r#"{"XErr":2148916238}"#.into()),
        });
        let e = refresh_with(&fake_endpoints(&base), "cid", &saved).unwrap_err();
        assert!(e.to_string().contains("compte enfant"));
    }

    /// The value of `key` in a URL's query string (test helper).
    fn query_param(url: &str, key: &str) -> String {
        let query = url.split_once('?').unwrap().1;
        query
            .split('&')
            .find_map(|p| p.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| percent_decode(v)))
            .unwrap()
    }

    /// Plays the browser for login_with: Microsoft redirects to our loopback with a code.
    fn fake_browser(url: &str) -> std::io::Result<()> {
        let redirect = query_param(url, "redirect_uri");
        let state = query_param(url, "state");
        let port: u16 = redirect.rsplit(':').next().unwrap().parse().unwrap();
        std::thread::spawn(move || browser_hit(port, &format!("/?code=THECODE&state={state}")));
        Ok(())
    }

    #[test]
    fn login_chain_against_fake_server() {
        if no_proxy() {
            return;
        }
        let (base, server) = fake_server(|path, _| match path {
            "/oauth/token" => (200, r#"{"access_token":"MS","refresh_token":"RT1"}"#.into()),
            "/xbl" => (200, r#"{"Token":"XBL"}"#.into()),
            "/xsts" => (200, r#"{"Token":"XSTS","DisplayClaims":{"xui":[{"uhs":"HASH"}]}}"#.into()),
            "/mc" => (200, r#"{"access_token":"MCTOKEN"}"#.into()),
            "/profile" => (200, r#"{"id":"abcdef0123456789abcdef0123456789","name":"Steve"}"#.into()),
            _ => (404, "{}".into()),
        });
        let cancel = AtomicBool::new(false);
        let a = login_with(&fake_endpoints(&base), "cid", &cancel, Duration::from_secs(10), fake_browser).unwrap();
        assert_eq!((a.name.as_str(), a.access_token.as_str(), a.refresh_token.as_str()), ("Steve", "MCTOKEN", "RT1"));
        assert!(a.login_at.is_some_and(|t| t > 1_700_000_000_000));
        let seen = server.join().unwrap();
        let body = &seen[0].1;
        assert!(body.contains("grant_type=authorization_code") && body.contains("code=THECODE"), "{body}");
        assert!(body.contains("code_verifier=") && body.contains("redirect_uri=http%3A%2F%2Flocalhost%3A"), "{body}");
    }

    #[test]
    fn login_without_refresh_token_fails() {
        if no_proxy() {
            return;
        }
        let (base, _server) = fake_server(|path, _| match path {
            "/oauth/token" => (200, r#"{"access_token":"MS"}"#.into()),
            _ => (500, "{}".into()),
        });
        let cancel = AtomicBool::new(false);
        let e = login_with(&fake_endpoints(&base), "cid", &cancel, Duration::from_secs(10), fake_browser).unwrap_err();
        assert_eq!(e.to_string(), MS_REFUSED);
        assert!(login_with(&fake_endpoints(&base), "cid", &cancel, Duration::from_secs(10), |_| Err(std::io::ErrorKind::NotFound.into()))
            .unwrap_err()
            .to_string()
            .contains("navigateur"));
    }

    #[test]
    fn non_json_bodies_and_unreachable_servers() {
        if no_proxy() {
            return;
        }
        let (base, _server) = fake_server(|_, _| (502, format!("<html>{}</html>", "x".repeat(300))));
        let r = post_json(&format!("{base}/xbl"), &json!({})).unwrap();
        assert_eq!((r.ok, r.status), (false, 502));
        let msg = r.json["errorMessage"].as_str().unwrap();
        assert!(msg.starts_with("<html>xx") && msg.chars().count() == 200);
        let e = post_form(&format!("{base}/oauth/token"), &[("a", "b")]).unwrap_err();
        assert_eq!(e.to_string(), MS_REFUSED);

        // Nothing listening: French messages, not the raw io error.
        let dead = {
            let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            format!("http://127.0.0.1:{}", l.local_addr().unwrap().port())
        };
        assert_eq!(post_form(&format!("{dead}/token"), &[]).unwrap_err().to_string(), "Connexion à Microsoft impossible.");
        assert_eq!(minecraft_login(&fake_endpoints(&dead), "MS").unwrap_err().to_string(), "Connexion à Xbox Live impossible.");
    }

    /// Real Microsoft login in the browser (Mojang/Microsoft hosts are blocked on CI machines).
    #[test]
    #[ignore]
    fn live_login() {
        let a = login(&crate::config::get().azure_client_id, &AtomicBool::new(false)).unwrap();
        println!("{} {}", a.name, a.uuid);
    }
}
