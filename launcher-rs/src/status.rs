//! Asks a Minecraft server (Paper, Spigot, vanilla...) for its status: players online, version, MOTD.
//! Uses the standard "Server List Ping", the same thing the multiplayer menu does.
use serde::Serialize;
use serde_json::Value;
use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

pub const DEFAULT_PORT: u16 = 25565;
pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(6000);
/// A status answer is a few KB (a big MOTD and a favicon at most): anything far bigger is not a Minecraft server.
const MAX_PACKET: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Players {
    pub online: i64,
    pub max: i64,
    /// Names from the server's sample (a few players at most, servers may hide it).
    pub list: Vec<String>,
}

/// Same shape as the JS result: { online, players, version, motd, tried } or { online: false, code, reason, tried }.
/// `version` and `motd` are always written when online (even empty, like the JS), never when offline.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ServerStatus {
    pub online: bool,
    pub players: Option<Players>,
    pub version: String,
    pub motd: String,
    /// Milliseconds between the status request and the full answer (serialized as "latencyMs").
    pub latency_ms: Option<u64>,
    /// Failure code (ENOTFOUND, ECONNREFUSED, timeout, invalid...).
    pub code: Option<String>,
    /// Why the server didn't answer, in French.
    pub reason: Option<String>,
    /// The "host:port" actually contacted, " (via SRV)" when a SRV record gave it.
    pub tried: String,
}

impl Serialize for ServerStatus {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("online", &self.online)?;
        if let Some(players) = &self.players {
            map.serialize_entry("players", players)?;
        }
        if self.online || !self.version.is_empty() {
            map.serialize_entry("version", &self.version)?;
        }
        if self.online || !self.motd.is_empty() {
            map.serialize_entry("motd", &self.motd)?;
        }
        if let Some(latency) = self.latency_ms {
            map.serialize_entry("latencyMs", &latency)?;
        }
        if let Some(code) = &self.code {
            map.serialize_entry("code", code)?;
        }
        if let Some(reason) = &self.reason {
            map.serialize_entry("reason", reason)?;
        }
        map.serialize_entry("tried", &self.tried)?;
        map.end()
    }
}

impl ServerStatus {
    fn failed(code: &str) -> Self {
        ServerStatus { code: Some(code.to_string()), ..Default::default() }
    }
}

#[derive(Debug, Clone)]
pub struct PingOptions {
    pub minecraft_version: Option<String>,
    pub timeout: Duration,
}

impl Default for PingOptions {
    fn default() -> Self {
        PingOptions { minecraft_version: None, timeout: DEFAULT_TIMEOUT }
    }
}

// ---------- protocol ----------

pub fn var_int(value: i32) -> Vec<u8> {
    let mut value = value as u32;
    let mut bytes = Vec::with_capacity(5);
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        bytes.push(byte);
        if value == 0 {
            return bytes;
        }
    }
}

/// Reads a VarInt at `offset`: Ok(None) when the buffer doesn't contain all of it yet, Some((value, size)) otherwise.
pub fn read_var_int(buf: &[u8], offset: usize) -> Result<Option<(i32, usize)>, &'static str> {
    let mut value: u32 = 0;
    for i in 0..5 {
        let Some(&byte) = buf.get(offset + i) else { return Ok(None) };
        value |= ((byte & 0x7f) as u32) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok(Some((value as i32, i + 1)));
        }
    }
    Err("VarInt invalide")
}

/// Length-prefixed packet: VarInt(length of id + body), VarInt(id), body.
pub fn packet(id: i32, body: &[u8]) -> Vec<u8> {
    let mut inner = var_int(id);
    inner.extend_from_slice(body);
    let mut out = var_int(inner.len() as i32);
    out.extend_from_slice(&inner);
    out
}

/// Handshake (next state 1 = status) then status request, sent together like the game does.
pub fn status_request(host: &str, port: u16, protocol: i32) -> Vec<u8> {
    let mut body = var_int(protocol);
    body.extend(var_int(host.len() as i32));
    body.extend_from_slice(host.as_bytes());
    body.extend_from_slice(&port.to_be_bytes());
    body.extend(var_int(1));
    let mut out = packet(0x00, &body);
    out.extend(packet(0x00, &[]));
    out
}

/// The status packet's JSON once `buf` holds all of it: Ok(None) while more bytes are needed.
pub fn parse_status_packet(buf: &[u8]) -> Result<Option<Value>, &'static str> {
    let Some((length, len_size)) = read_var_int(buf, 0)? else { return Ok(None) };
    if length < 0 || length as usize > MAX_PACKET {
        return Err("paquet invalide");
    }
    let end = len_size + length as usize;
    if buf.len() < end {
        return Ok(None);
    }
    let packet = &buf[..end];
    let (_id, id_size) = read_var_int(packet, len_size)?.ok_or("paquet invalide")?;
    let (str_len, str_size) = read_var_int(packet, len_size + id_size)?.ok_or("paquet invalide")?;
    let start = len_size + id_size + str_size;
    if str_len < 0 || start + str_len as usize > end {
        return Err("paquet invalide");
    }
    let json = std::str::from_utf8(&packet[start..start + str_len as usize]).map_err(|_| "paquet invalide")?;
    serde_json::from_str(json).map(Some).map_err(|_| "JSON invalide")
}

/// Plain text of a chat component (the MOTD): a string, or { text, extra: [...] }.
pub fn text(component: &Value) -> String {
    match component {
        Value::String(s) => s.clone(),
        // A list of components is valid chat too: the parts one after the other.
        Value::Array(parts) => parts.iter().map(text).collect(),
        Value::Object(map) => {
            let mut out = map.get("text").and_then(Value::as_str).unwrap_or("").to_string();
            if let Some(Value::Array(extra)) = map.get("extra") {
                for part in extra {
                    out.push_str(&text(part));
                }
            }
            out
        }
        _ => String::new(),
    }
}

/// The JSON answer turned into the result (online: true).
pub fn status_from_json(json: &Value) -> ServerStatus {
    let players = &json["players"];
    ServerStatus {
        online: true,
        players: Some(Players {
            online: players["online"].as_i64().unwrap_or(0),
            max: players["max"].as_i64().unwrap_or(0),
            list: players["sample"]
                .as_array()
                .map(|s| s.iter().filter_map(|p| p["name"].as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
        }),
        version: json["version"]["name"].as_str().unwrap_or("").to_string(),
        motd: text(&json["description"]),
        ..Default::default()
    }
}

/// Protocol numbers sent by the real Minecraft client. Some anti-bot plugins and proxies cut
/// connections that announce "any version" (-1), so the ping says which version it is, like the game.
const PROTOCOLS: &[(&str, i32)] = &[
    ("1.20.1", 763), ("1.20.2", 764), ("1.20.3", 765), ("1.20.4", 765), ("1.20.5", 766), ("1.20.6", 766),
    ("1.21", 767), ("1.21.1", 767), ("1.21.2", 768), ("1.21.3", 768), ("1.21.4", 769), ("1.21.5", 770),
    ("1.21.6", 771), ("1.21.7", 772), ("1.21.8", 772),
];

pub fn protocol_for(minecraft_version: Option<&str>) -> i32 {
    minecraft_version
        .and_then(|v| PROTOCOLS.iter().find(|(name, _)| *name == v))
        .map(|(_, p)| *p)
        .unwrap_or(769)
}

/// Why the server didn't answer, in words the admins understand.
pub fn reason(code: &str) -> String {
    match code {
        "ENOTFOUND" => "adresse introuvable (vérifie l'orthographe de l'adresse)".into(),
        "EAI_AGAIN" => "adresse introuvable pour l'instant (problème DNS)".into(),
        "ECONNREFUSED" => "connexion refusée : rien n'écoute sur ce port (mauvais port ou serveur éteint)".into(),
        "ECONNRESET" => "connexion coupée par le serveur".into(),
        "EHOSTUNREACH" => "machine injoignable".into(),
        "ENETUNREACH" => "réseau injoignable".into(),
        "timeout" => "pas de réponse dans les temps (mauvais port, tunnel playit.gg arrêté ou pare-feu)".into(),
        "invalid" => "quelque chose répond sur ce port, mais ce n'est pas un serveur Minecraft".into(),
        other => format!("erreur {other}"),
    }
}

// Same codes as Node, so the same REASONS apply.
fn io_code(err: &io::Error) -> String {
    use io::ErrorKind::*;
    let known = match err.kind() {
        ConnectionRefused => Some("ECONNREFUSED"),
        ConnectionReset | ConnectionAborted | UnexpectedEof | BrokenPipe => Some("ECONNRESET"),
        HostUnreachable => Some("EHOSTUNREACH"),
        NetworkUnreachable => Some("ENETUNREACH"),
        TimedOut | WouldBlock => Some("timeout"),
        _ => None,
    };
    if let Some(code) = known.or_else(|| err.raw_os_error().and_then(errno_name)) {
        return code.to_string();
    }
    // No OS code: the closest errno name for the kind, like Node's err.code.
    match err.kind() {
        PermissionDenied => "EACCES".to_string(),
        AddrNotAvailable => "EADDRNOTAVAIL".to_string(),
        AddrInUse => "EADDRINUSE".to_string(),
        other => match err.raw_os_error() {
            Some(n) => format!("errno {n}"),
            None => format!("{other:?}"),
        },
    }
}

/// The errno name Node (libuv) gives an OS error number. On Windows libuv turns WSA codes into the same names.
fn errno_name(code: i32) -> Option<&'static str> {
    #[cfg(windows)]
    let table: &[(i32, &str)] = &[
        (10013, "EACCES"),
        (10048, "EADDRINUSE"),
        (10049, "EADDRNOTAVAIL"),
        (10050, "ENETDOWN"),
        (10051, "ENETUNREACH"),
        (10053, "ECONNABORTED"),
        (10054, "ECONNRESET"),
        (10060, "ETIMEDOUT"),
        (10061, "ECONNREFUSED"),
        (10064, "EHOSTDOWN"),
        (10065, "EHOSTUNREACH"),
        (10055, "ENOBUFS"),
        (232, "EPIPE"),
        (5, "EACCES"),
    ];
    #[cfg(not(windows))]
    let table: &[(i32, &str)] = &[
        (1, "EPERM"),
        (13, "EACCES"),
        (32, "EPIPE"),
        (98, "EADDRINUSE"),
        (99, "EADDRNOTAVAIL"),
        (100, "ENETDOWN"),
        (101, "ENETUNREACH"),
        (103, "ECONNABORTED"),
        (104, "ECONNRESET"),
        (105, "ENOBUFS"),
        (110, "ETIMEDOUT"),
        (111, "ECONNREFUSED"),
        (112, "EHOSTDOWN"),
        (113, "EHOSTUNREACH"),
    ];
    table.iter().find(|(n, _)| *n == code).map(|(_, name)| *name)
}

// Name lookup failures: "not found" or "try again later".
fn lookup_code(err: &io::Error) -> &'static str {
    // WSATRY_AGAIN on Windows; EAI_AGAIN's message elsewhere (getaddrinfo errors carry no OS code).
    // The text differs between C libraries ("Temporary failure...", "temporary failure...", "Try again").
    let text = err.to_string().to_lowercase();
    if err.raw_os_error() == Some(11002) || text.contains("temporary failure") || text.contains("try again") {
        "EAI_AGAIN"
    } else {
        "ENOTFOUND"
    }
}

// ---------- ping ----------

/// Returns the server's status. When offline: online false, with `reason` and `tried`.
/// A modded server (hundreds of mods) behind a tunnel can be slow to answer: a failed try is tried once more.
pub fn ping_server(host: &str, port: u16, options: &PingOptions) -> ServerStatus {
    let port = if port == 0 { DEFAULT_PORT } else { port };
    let target = resolve_address(host, port);
    let tried = format!("{}:{}{}", target.host, target.port, if target.srv { " (via SRV)" } else { "" });
    // Like the game's server list: connect to the SRV target, but announce the address as the player typed it.
    let protocol = protocol_for(options.minecraft_version.as_deref());
    let request = status_request(host, port, protocol);
    let mut result = ping_address(&target.host, target.port, options.timeout, &request);
    if !result.online && result.code.as_deref() != Some("ENOTFOUND") {
        result = ping_address(&target.host, target.port, options.timeout, &request);
    }
    if !result.online {
        result.reason = Some(reason(result.code.as_deref().unwrap_or("unknown")));
    }
    result.tried = tried;
    result
}

/// Shortest connect attempt given to an address when several share the time left (Node's is 250 ms).
const MIN_ATTEMPT: Duration = Duration::from_millis(250);

/// One try. Like the JS `limit` timer, 2×timeout covers everything: name lookup, connecting and reading.
fn ping_address(host: &str, port: u16, timeout: Duration, request: &[u8]) -> ServerStatus {
    let deadline = Instant::now() + timeout * 2;
    let addrs = match lookup(host, port, deadline) {
        Ok(a) => a,
        Err(code) => return ServerStatus::failed(code),
    };
    if addrs.is_empty() {
        return ServerStatus::failed("ENOTFOUND");
    }
    let mut last = ServerStatus::failed("ECONNREFUSED");
    let count = addrs.len();
    for (i, addr) in addrs.into_iter().enumerate() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return ServerStatus::failed("timeout");
        }
        // A silent address (often IPv6) must leave time for the next ones: share what is left between them.
        let remaining = (count - i) as u32;
        let attempt = if remaining > 1 { (left / remaining).max(MIN_ATTEMPT).min(left) } else { left };
        match TcpStream::connect_timeout(&addr, attempt.min(timeout).max(Duration::from_millis(1))) {
            Ok(stream) => return exchange(stream, timeout, deadline, request),
            Err(e) => last = ServerStatus::failed(&io_code(&e)),
        }
    }
    last
}

/// The system lookup has no time limit of its own: it runs on a helper thread and is abandoned at the deadline.
fn lookup(host: &str, port: u16, deadline: Instant) -> Result<Vec<SocketAddr>, &'static str> {
    // IP addresses need no lookup (and no thread).
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let name = host.to_string();
    let spawned = std::thread::Builder::new().name("status-lookup".into()).spawn(move || {
        let result = (name.as_str(), port).to_socket_addrs().map(|a| a.collect::<Vec<_>>()).map_err(|e| lookup_code(&e));
        let _ = tx.send(result);
    });
    if spawned.is_err() {
        return (host, port).to_socket_addrs().map(|a| a.collect()).map_err(|e| lookup_code(&e));
    }
    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(result) => result,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err("timeout"),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err("ENOTFOUND"),
    }
}

fn exchange(mut stream: TcpStream, timeout: Duration, deadline: Instant, request: &[u8]) -> ServerStatus {
    // `deadline`: never waits longer than that, even if the server sends a few bytes now and then.
    let write_left = deadline.saturating_duration_since(Instant::now());
    if write_left.is_zero() {
        return ServerStatus::failed("timeout");
    }
    let _ = stream.set_write_timeout(Some(write_left.min(timeout)));
    if let Err(e) = stream.write_all(request) {
        return ServerStatus::failed(&io_code(&e));
    }
    let sent = Instant::now();
    let mut data = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return ServerStatus::failed("timeout");
        }
        // Silence for `timeout` fails like socket.setTimeout; a zero duration would mean "no limit".
        let _ = stream.set_read_timeout(Some(left.min(timeout).max(Duration::from_millis(1))));
        match stream.read(&mut chunk) {
            // Closed without an answer (a tunnel or proxy dropping the connection).
            Ok(0) => return ServerStatus::failed("ECONNRESET"),
            Ok(n) => data.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return ServerStatus::failed(&io_code(&e)),
        }
        match parse_status_packet(&data) {
            Ok(None) => continue,
            Ok(Some(json)) => {
                let mut status = status_from_json(&json);
                status.latency_ms = Some(sent.elapsed().as_millis() as u64);
                return status;
            }
            Err(_) => return ServerStatus::failed("invalid"),
        }
    }
}

// ---------- SRV ----------

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub srv: bool,
}

/// Like Minecraft: an address without a custom port can point to the real host/port with a DNS "SRV" record
/// (_minecraft._tcp.<address>). playit.gg addresses (xxx.joinmc.link) work this way.
/// Some home routers' DNS don't answer SRV questions: then ask public DNS servers too.
pub fn resolve_address(host: &str, port: u16) -> Target {
    let typed = Target { host: host.to_string(), port, srv: false };
    if port != DEFAULT_PORT || host.parse::<IpAddr>().is_ok() || host.is_empty() {
        return typed;
    }
    let name = format!("_minecraft._tcp.{host}");
    match lookup_srv(&name) {
        Some(record) => Target { host: record.target, port: record.port, srv: true },
        None => typed,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SrvRecord {
    pub priority: u16,
    pub weight: u16,
    pub port: u16,
    pub target: String,
}

/// The record to use: the lowest priority, the first one listed among equals.
fn best(records: Vec<SrvRecord>) -> Option<SrvRecord> {
    // A target of "." means "no such service here".
    records.into_iter().filter(|r| !r.target.is_empty() && r.port != 0).min_by_key(|r| r.priority)
}

fn lookup_srv(name: &str) -> Option<SrvRecord> {
    if let Some(record) = system_srv(name) {
        return Some(record);
    }
    // No answer from the system's DNS: the public ones, then the address as typed.
    let public: Vec<SocketAddr> = PUBLIC_DNS.iter().filter_map(|ip| ip.parse::<IpAddr>().ok()).map(|ip| SocketAddr::new(ip, 53)).collect();
    dns::query_srv_servers(name, &public, dns::TIMEOUT)
}

const PUBLIC_DNS: [&str; 2] = ["1.1.1.1", "8.8.8.8"];

#[cfg(not(windows))]
fn system_srv(name: &str) -> Option<SrvRecord> {
    let conf = std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default();
    let servers: Vec<SocketAddr> = dns::nameservers(&conf).into_iter().filter(|s| !PUBLIC_DNS.contains(&s.ip().to_string().as_str())).collect();
    dns::query_srv_servers(name, &servers, dns::TIMEOUT)
}

#[cfg(windows)]
fn system_srv(name: &str) -> Option<SrvRecord> {
    use windows_sys::Win32::NetworkManagement::Dns::{DnsFree, DnsFreeRecordList, DnsQuery_W, DNS_QUERY_STANDARD, DNS_RECORDW, DNS_TYPE_SRV};
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut results = std::ptr::null_mut();
    // SAFETY: `wide` is NUL-terminated and outlives the call; the list is freed with DnsFree below.
    let status = unsafe { DnsQuery_W(wide.as_ptr(), DNS_TYPE_SRV, DNS_QUERY_STANDARD, std::ptr::null_mut(), &mut results, std::ptr::null_mut()) };
    if status != 0 || results.is_null() {
        return None;
    }
    let mut records = Vec::new();
    // The W function fills DNS_RECORDW entries (windows-sys types the out pointer as DNS_RECORDA).
    let mut cur = results as *const DNS_RECORDW;
    while !cur.is_null() {
        // SAFETY: walking the list DnsQuery_W returned; SRV entries carry DNS_SRV_DATAW.
        let rec = unsafe { &*cur };
        if rec.wType == DNS_TYPE_SRV {
            let srv = unsafe { rec.Data.SRV };
            let target = unsafe { wide_to_string(srv.pNameTarget) };
            records.push(SrvRecord { priority: srv.wPriority, weight: srv.wWeight, port: srv.wPort, target: target.trim_end_matches('.').to_string() });
        }
        cur = rec.pNext;
    }
    // SAFETY: frees the list this call allocated, once.
    unsafe { DnsFree(results as *const core::ffi::c_void, DnsFreeRecordList) };
    best(records)
}

#[cfg(windows)]
unsafe fn wide_to_string(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0;
    while *p.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
}

/// A minimal DNS client over UDP, only for SRV questions (Linux has no system SRV API without libresolv).
pub mod dns {
    use super::{best, SrvRecord};
    use std::net::{SocketAddr, UdpSocket};
    use std::time::{Duration, Instant};

    pub const TIMEOUT: Duration = Duration::from_millis(3000);
    const TYPE_SRV: u16 = 33;
    const CLASS_IN: u16 = 1;

    /// The "nameserver" lines of /etc/resolv.conf.
    pub fn nameservers(conf: &str) -> Vec<SocketAddr> {
        let mut out = Vec::new();
        for line in conf.lines() {
            let line = line.split(['#', ';']).next().unwrap_or("");
            let mut words = line.split_whitespace();
            if words.next() != Some("nameserver") {
                continue;
            }
            // Link-local IPv6 servers with a "%interface" suffix are rare: skipped.
            if let Some(ip) = words.next().and_then(|w| w.parse::<std::net::IpAddr>().ok()) {
                let addr = SocketAddr::new(ip, 53);
                if !out.contains(&addr) {
                    out.push(addr);
                }
            }
        }
        out
    }

    /// A standard query with recursion desired.
    pub fn build_query(id: u16, name: &str, qtype: u16) -> Option<Vec<u8>> {
        let mut q = Vec::with_capacity(name.len() + 18);
        q.extend_from_slice(&id.to_be_bytes());
        q.extend_from_slice(&[0x01, 0x00]); // RD
        q.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 0]); // 1 question
        let name = name.strip_suffix('.').unwrap_or(name);
        if name.is_empty() || name.len() > 253 {
            return None;
        }
        for label in name.split('.') {
            if label.is_empty() || label.len() > 63 {
                return None;
            }
            q.push(label.len() as u8);
            q.extend_from_slice(label.as_bytes());
        }
        q.push(0);
        q.extend_from_slice(&qtype.to_be_bytes());
        q.extend_from_slice(&CLASS_IN.to_be_bytes());
        Some(q)
    }

    fn u16_at(msg: &[u8], at: usize) -> Option<u16> {
        Some(u16::from_be_bytes([*msg.get(at)?, *msg.get(at + 1)?]))
    }

    /// Reads a (possibly compressed) name at `at`: the name and where the data after it starts.
    pub fn read_name(msg: &[u8], mut at: usize) -> Option<(String, usize)> {
        let mut labels: Vec<String> = Vec::new();
        let mut end = None;
        let mut jumps = 0;
        let mut total = 0;
        loop {
            let len = *msg.get(at)? as usize;
            match len & 0xc0 {
                0x00 if len == 0 => {
                    return Some((labels.join("."), end.unwrap_or(at + 1)));
                }
                0x00 => {
                    let label = msg.get(at + 1..at + 1 + len)?;
                    total += len + 1;
                    if total > 255 {
                        return None;
                    }
                    labels.push(String::from_utf8_lossy(label).into_owned());
                    at += 1 + len;
                }
                0xc0 => {
                    let pointer = (u16_at(msg, at)? & 0x3fff) as usize;
                    end.get_or_insert(at + 2);
                    jumps += 1;
                    // A loop of pointers in a broken or hostile answer.
                    if jumps > 64 {
                        return None;
                    }
                    at = pointer;
                }
                _ => return None,
            }
        }
    }

    /// The SRV records of an answer to the SRV query `id` for `name`. None when the answer is broken or not for us
    /// (other id, or a question other than the one asked). An empty list: this server has nothing usable
    /// (error code, or a truncated answer, which would need TCP: the next server is asked instead).
    pub fn parse_srv_response(msg: &[u8], id: u16, name: &str) -> Option<Vec<SrvRecord>> {
        if u16_at(msg, 0)? != id {
            return None;
        }
        let flags = u16_at(msg, 2)?;
        if flags & 0x8000 == 0 {
            return None; // not a response
        }
        let qdcount = u16_at(msg, 4)?;
        let ancount = u16_at(msg, 6)?;
        // The answer must repeat our question: one question, same name (any case), SRV, IN.
        if qdcount != 1 {
            return None;
        }
        let (qname, after) = read_name(msg, 12)?;
        let asked = name.strip_suffix('.').unwrap_or(name);
        if !qname.eq_ignore_ascii_case(asked) || u16_at(msg, after)? != TYPE_SRV || u16_at(msg, after + 2)? != CLASS_IN {
            return None;
        }
        if flags & 0x0200 != 0 {
            return Some(Vec::new()); // TC: truncated
        }
        if flags & 0x000f != 0 {
            return Some(Vec::new()); // NXDOMAIN, SERVFAIL...: no record from this server
        }
        let mut at = after + 4;
        let mut records = Vec::new();
        for _ in 0..ancount {
            at = read_name(msg, at)?.1;
            let rtype = u16_at(msg, at)?;
            let class = u16_at(msg, at + 2)?;
            let rdlength = u16_at(msg, at + 8)? as usize;
            let rdata = at + 10;
            if msg.len() < rdata + rdlength {
                return None;
            }
            if rtype == TYPE_SRV && class == CLASS_IN && rdlength >= 7 {
                let (target, _) = read_name(msg, rdata + 6)?;
                records.push(SrvRecord {
                    priority: u16_at(msg, rdata)?,
                    weight: u16_at(msg, rdata + 2)?,
                    port: u16_at(msg, rdata + 4)?,
                    target,
                });
            }
            at = rdata + rdlength;
        }
        Some(records)
    }

    /// Asks one server, one try.
    pub fn query_srv(server: SocketAddr, name: &str, timeout: Duration) -> Option<Vec<SrvRecord>> {
        let id = getrandom::u32().ok()? as u16;
        let query = build_query(id, name, TYPE_SRV)?;
        let bind: SocketAddr = if server.is_ipv4() { ([0, 0, 0, 0], 0).into() } else { ([0u16; 8], 0).into() };
        let socket = UdpSocket::bind(bind).ok()?;
        socket.send_to(&query, server).ok()?;
        let deadline = Instant::now() + timeout;
        let mut buf = [0u8; 4096];
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            socket.set_read_timeout(Some(left)).ok()?;
            let (n, from) = socket.recv_from(&mut buf).ok()?;
            // Ignore stray packets: only the server asked, with our id.
            if from.ip() != server.ip() {
                continue;
            }
            if let Some(records) = parse_srv_response(&buf[..n], id, name) {
                return Some(records);
            }
        }
    }

    /// The first server that knows a usable record wins.
    pub fn query_srv_servers(name: &str, servers: &[SocketAddr], timeout: Duration) -> Option<SrvRecord> {
        servers.iter().find_map(|s| query_srv(*s, name, timeout).and_then(best))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn var_int_round_trip() {
        for (value, bytes) in [
            (0, vec![0x00]),
            (1, vec![0x01]),
            (127, vec![0x7f]),
            (128, vec![0x80, 0x01]),
            (255, vec![0xff, 0x01]),
            (25565, vec![0xdd, 0xc7, 0x01]),
            (2097151, vec![0xff, 0xff, 0x7f]),
            (i32::MAX, vec![0xff, 0xff, 0xff, 0xff, 0x07]),
            (-1, vec![0xff, 0xff, 0xff, 0xff, 0x0f]),
        ] {
            assert_eq!(var_int(value), bytes, "{value}");
            assert_eq!(read_var_int(&bytes, 0), Ok(Some((value, bytes.len()))));
        }
        assert_eq!(read_var_int(&[0x80], 0), Ok(None));
        assert_eq!(read_var_int(&[9, 0xac, 0x02], 1), Ok(Some((300, 2))));
        assert!(read_var_int(&[0xff; 6], 0).is_err());
    }

    #[test]
    fn packet_framing() {
        assert_eq!(packet(0x00, &[]), vec![0x01, 0x00]);
        assert_eq!(packet(0x01, &[1, 2, 3]), vec![0x04, 0x01, 1, 2, 3]);
        let req = status_request("mc.ex", 25565, 769);
        // length, id, protocol 769 = 0x81 0x06, host length + host, port, next state, then the status request.
        let expected = [vec![12, 0x00, 0x81, 0x06, 5], b"mc.ex".to_vec(), vec![0x63, 0xdd, 0x01], vec![1, 0]].concat();
        assert_eq!(req, expected);
    }

    #[test]
    fn status_packet_parsing() {
        let json = br#"{"players":{"online":3,"max":20,"sample":[{"name":"Steve","id":"x"},{"name":"Alex"}]},"version":{"name":"Paper 1.21.4"},"description":{"text":"Hello ","extra":["world",{"text":"!"}]}}"#;
        let mut body = var_int(json.len() as i32);
        body.extend_from_slice(json);
        let full = packet(0x00, &body);
        assert_eq!(parse_status_packet(&full[..full.len() - 1]), Ok(None));
        assert_eq!(parse_status_packet(&full[..1]), Ok(None));
        let value = parse_status_packet(&full).unwrap().unwrap();
        let status = status_from_json(&value);
        assert!(status.online);
        assert_eq!(status.players, Some(Players { online: 3, max: 20, list: vec!["Steve".into(), "Alex".into()] }));
        assert_eq!(status.version, "Paper 1.21.4");
        assert_eq!(status.motd, "Hello world!");
        assert!(parse_status_packet(&packet(0x00, &[3, b'{', b'x', b'}'])).is_err());
        assert!(parse_status_packet(&packet(0x00, &[9, b'{'])).is_err());
    }

    #[test]
    fn chat_text() {
        use serde_json::json;
        assert_eq!(text(&json!("plain")), "plain");
        assert_eq!(text(&json!(null)), "");
        assert_eq!(text(&json!({"text": "A", "extra": [{"text": "B", "extra": ["C"]}, "D"]})), "ABCD");
        assert_eq!(text(&json!({"extra": [{"text": "x", "bold": true}]})), "x");
        assert_eq!(text(&json!(["a", {"text": "b"}])), "ab");
        assert_eq!(text(&json!(5)), "");
        let empty = status_from_json(&json!({}));
        assert_eq!(empty.players, Some(Players::default()));
        assert_eq!(empty.motd, "");
    }

    #[test]
    fn protocols_and_reasons() {
        assert_eq!(protocol_for(Some("1.21.1")), 767);
        assert_eq!(protocol_for(Some("9.9")), 769);
        assert_eq!(protocol_for(None), 769);
        assert!(reason("ECONNREFUSED").starts_with("connexion refusée"));
        assert_eq!(reason("EPERM"), "erreur EPERM");
    }

    #[test]
    fn error_codes_are_node_names() {
        assert_eq!(io_code(&io::Error::from(io::ErrorKind::ConnectionRefused)), "ECONNREFUSED");
        assert_eq!(io_code(&io::Error::from(io::ErrorKind::TimedOut)), "timeout");
        assert_eq!(io_code(&io::Error::from(io::ErrorKind::PermissionDenied)), "EACCES");
        assert_eq!(io_code(&io::Error::from(io::ErrorKind::AddrNotAvailable)), "EADDRNOTAVAIL");
        #[cfg(not(windows))]
        {
            assert_eq!(io_code(&io::Error::from_raw_os_error(13)), "EACCES");
            assert_eq!(io_code(&io::Error::from_raw_os_error(99)), "EADDRNOTAVAIL");
            assert_eq!(io_code(&io::Error::from_raw_os_error(111)), "ECONNREFUSED");
        }
        #[cfg(windows)]
        {
            assert_eq!(io_code(&io::Error::from_raw_os_error(10013)), "EACCES");
            assert_eq!(io_code(&io::Error::from_raw_os_error(10049)), "EADDRNOTAVAIL");
        }
        let again = |m: &str| lookup_code(&io::Error::other(m.to_string()));
        assert_eq!(again("failed to lookup address information: Temporary failure in name resolution"), "EAI_AGAIN");
        assert_eq!(again("failed to lookup address information: temporary failure in name resolution"), "EAI_AGAIN");
        assert_eq!(again("failed to lookup address information: Name or service not known"), "ENOTFOUND");
    }

    #[test]
    fn json_shape_matches_the_js() {
        let online = ServerStatus { online: true, tried: "a:1".into(), ..Default::default() };
        let v = serde_json::to_value(&online).unwrap();
        assert_eq!(v["version"], "");
        assert_eq!(v["motd"], "");
        let offline = ServerStatus { code: Some("timeout".into()), reason: Some("r".into()), tried: "a:1".into(), ..Default::default() };
        let v = serde_json::to_value(&offline).unwrap();
        assert_eq!(v, serde_json::json!({ "online": false, "code": "timeout", "reason": "r", "tried": "a:1" }));
        let with_latency = ServerStatus { latency_ms: Some(12), ..online };
        assert_eq!(serde_json::to_value(&with_latency).unwrap()["latencyMs"], 12);
    }

    #[test]
    fn srv_is_skipped_for_ip_and_custom_port() {
        assert_eq!(resolve_address("127.0.0.1", 25565), Target { host: "127.0.0.1".into(), port: 25565, srv: false });
        assert!(!resolve_address("::1", 25565).srv);
        assert_eq!(resolve_address("example.com", 25566), Target { host: "example.com".into(), port: 25566, srv: false });
    }

    #[test]
    fn dns_query_building() {
        let q = dns::build_query(0xbeef, "_minecraft._tcp.a.io", 33).unwrap();
        let expected = [
            vec![0xbe, 0xef, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0],
            vec![10],
            b"_minecraft".to_vec(),
            vec![4],
            b"_tcp".to_vec(),
            vec![1, b'a', 2, b'i', b'o', 0, 0, 33, 0, 1],
        ]
        .concat();
        assert_eq!(q, expected);
        assert_eq!(dns::build_query(1, "a.io.", 33), dns::build_query(1, "a.io", 33));
        assert!(dns::build_query(1, "a..io", 33).is_none());
        assert!(dns::build_query(1, &"x".repeat(64), 33).is_none());
    }

    // An answer as a resolver sends it: the question, a CNAME-like record to skip, then two SRV records
    // whose names use compression pointers (to the question and inside the first target).
    fn srv_fixture(id: u16) -> Vec<u8> {
        let mut m = dns::build_query(id, "_minecraft._tcp.play.ex.net", 33).unwrap();
        m[2] = 0x81;
        m[3] = 0x80; // response, RD, RA, no error
        m[7] = 3; // 3 answers
        // TXT record named by a pointer to the question (offset 12), to be skipped.
        m.extend_from_slice(&[0xc0, 12, 0, 16, 0, 1, 0, 0, 0, 60, 0, 3, 2, b'h', b'i']);
        // SRV priority 10 weight 5 port 25570 target "node1.tunnel.gg"
        m.extend_from_slice(&[0xc0, 12, 0, 33, 0, 1, 0, 0, 1, 0x2c]);
        let target = [vec![5], b"node1".to_vec(), vec![6], b"tunnel".to_vec(), vec![2], b"gg".to_vec(), vec![0]].concat();
        let rdlen = 6 + target.len() as u16;
        m.extend_from_slice(&rdlen.to_be_bytes());
        m.extend_from_slice(&[0, 10, 0, 5]);
        m.extend_from_slice(&25570u16.to_be_bytes());
        let target_at = m.len();
        m.extend_from_slice(&target);
        // SRV priority 1 weight 0 port 25565 target "node2." + pointer to "tunnel.gg"
        m.extend_from_slice(&[0xc0, 12, 0, 33, 0, 1, 0, 0, 1, 0x2c, 0, 14, 0, 1, 0, 0, 0x63, 0xdd, 5]);
        m.extend_from_slice(b"node2");
        let pointer = 0xc000u16 | (target_at as u16 + 6);
        m.extend_from_slice(&pointer.to_be_bytes());
        m
    }

    #[test]
    fn dns_srv_answer_parsing() {
        let msg = srv_fixture(0x1234);
        let records = dns::parse_srv_response(&msg, 0x1234, "_minecraft._tcp.play.ex.net").unwrap();
        assert_eq!(
            records,
            vec![
                SrvRecord { priority: 10, weight: 5, port: 25570, target: "node1.tunnel.gg".into() },
                SrvRecord { priority: 1, weight: 0, port: 25565, target: "node2.tunnel.gg".into() },
            ]
        );
        assert_eq!(best(records).unwrap().target, "node2.tunnel.gg");
        assert_eq!(dns::parse_srv_response(&msg, 0x9999, "_minecraft._tcp.play.ex.net"), None);
        assert_eq!(dns::parse_srv_response(&msg[..msg.len() - 3], 0x1234, "_minecraft._tcp.play.ex.net"), None);
        let mut nx = dns::build_query(7, "a.b", 33).unwrap();
        nx[2] = 0x81;
        nx[3] = 0x83;
        assert_eq!(dns::parse_srv_response(&nx, 7, "a.b"), Some(vec![]));
        // The question must be ours: name (any case, trailing dot allowed), type and class.
        assert!(dns::parse_srv_response(&msg, 0x1234, "_Minecraft._TCP.Play.Ex.Net.").is_some());
        assert_eq!(dns::parse_srv_response(&msg, 0x1234, "_minecraft._tcp.other.net"), None);
        let mut wrong_type = msg.clone();
        let qtype_at = 12 + "_minecraft._tcp.play.ex.net".len() + 2;
        wrong_type[qtype_at + 1] = 1; // A instead of SRV
        assert_eq!(dns::parse_srv_response(&wrong_type, 0x1234, "_minecraft._tcp.play.ex.net"), None);
        // Truncated (TC): nothing from this server, ask the next one.
        let mut tc = msg.clone();
        tc[2] |= 0x02;
        assert_eq!(dns::parse_srv_response(&tc, 0x1234, "_minecraft._tcp.play.ex.net"), Some(vec![]));
        // A pointer to itself must not loop forever.
        assert_eq!(dns::read_name(&[0xc0, 0x00], 0), None);
    }

    #[test]
    fn dns_over_local_udp_server() {
        let server = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; 512];
            let (_, from) = server.recv_from(&mut buf).unwrap();
            let id = u16::from_be_bytes([buf[0], buf[1]]);
            server.send_to(&srv_fixture(id), from).unwrap();
        });
        let record = dns::query_srv_servers("_minecraft._tcp.play.ex.net", &[addr], Duration::from_secs(3)).unwrap();
        assert_eq!((record.target.as_str(), record.port), ("node2.tunnel.gg", 25565));
        handle.join().unwrap();
    }

    #[test]
    fn resolv_conf() {
        let conf = "# comment\nnameserver 127.0.0.53\nnameserver ::1 # v6\noptions edns0\nnameserver fe80::1%eth0\nnameserver 127.0.0.53\nsearch lan\n";
        assert_eq!(dns::nameservers(conf), vec!["127.0.0.53:53".parse().unwrap(), "[::1]:53".parse().unwrap()]);
    }

    fn fake_server(answer: Vec<u8>) -> (u16, std::thread::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            let mut buf = [0u8; 256];
            // Handshake + status request: two packets, the second one is [1, 0].
            while !got.ends_with(&[1, 0]) {
                let n = sock.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
            }
            // Sent in two pieces to check the reassembly.
            let (a, b) = answer.split_at(answer.len() / 2);
            sock.write_all(a).unwrap();
            sock.flush().unwrap();
            std::thread::sleep(Duration::from_millis(30));
            sock.write_all(b).unwrap();
            got
        });
        (port, handle)
    }

    #[test]
    fn ping_fake_server() {
        let json = r#"{"version":{"name":"1.21.4","protocol":769},"players":{"max":50,"online":2,"sample":[{"name":"tigamer","id":"0"}]},"description":"§aATM Saison 3"}"#;
        let mut body = var_int(json.len() as i32);
        body.extend_from_slice(json.as_bytes());
        let (port, handle) = fake_server(packet(0x00, &body));
        let opts = PingOptions { minecraft_version: Some("1.21.1".into()), timeout: Duration::from_secs(3) };
        let status = ping_server("127.0.0.1", port, &opts);
        assert!(status.online, "{status:?}");
        assert_eq!(status.players, Some(Players { online: 2, max: 50, list: vec!["tigamer".into()] }));
        assert_eq!(status.version, "1.21.4");
        assert_eq!(status.motd, "§aATM Saison 3");
        assert_eq!(status.tried, format!("127.0.0.1:{port}"));
        assert!(status.latency_ms.is_some());
        let request = handle.join().unwrap();
        assert_eq!(request, status_request("127.0.0.1", port, 767));
        let v = serde_json::to_value(&status).unwrap();
        assert_eq!(v["players"]["list"][0], "tigamer");
        assert!(v.get("reason").is_none());
    }

    #[test]
    fn ping_not_minecraft_and_refused() {
        let (port, _h) = fake_server(b"HTTP/1.1 400 Bad Request\r\n\r\n".to_vec());
        let opts = PingOptions { minecraft_version: None, timeout: Duration::from_secs(2) };
        // The retry finds nothing listening any more: whatever the second try says, it is offline with a reason.
        let status = ping_server("127.0.0.1", port, &opts);
        assert!(!status.online);
        assert!(status.reason.is_some());

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let status = ping_server("127.0.0.1", port, &opts);
        let refused = status.code.as_deref() == Some("ECONNREFUSED");
        assert!(refused || status.code.as_deref() == Some("timeout"));
        if refused {
            assert_eq!(status.reason.as_deref(), Some("connexion refusée : rien n'écoute sur ce port (mauvais port ou serveur éteint)"));
        } else {
            assert!(status.reason.is_some());
        }
    }

    #[test]
    fn ping_invalid_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for _ in 0..2 {
                if let Ok((mut s, _)) = listener.accept() {
                    let _ = s.write_all(&packet(0x00, &[4, b'n', b'o', b'p', b'e']));
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
        let status = ping_address("127.0.0.1", port, Duration::from_secs(2), &status_request("x", 1, 1));
        assert_eq!(status.code.as_deref(), Some("invalid"));
    }

    #[test]
    fn ping_silent_server_times_out() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let status = ping_address("127.0.0.1", port, Duration::from_millis(200), &status_request("x", 1, 1));
        assert_eq!(status.code.as_deref(), Some("timeout"));
        drop(listener);
    }

    #[test]
    fn overall_limit_holds_against_a_trickling_server() {
        // A byte every 100 ms never trips the silence timeout (300 ms): only the 2×timeout limit ends the try.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = listener.accept() {
                // A 127-byte packet (id 0, 125-byte JSON) whose JSON comes one byte every 100 ms.
                let _ = s.write_all(&[0x7f, 0x00, 0x7d, b'{']);
                for _ in 0..40 {
                    std::thread::sleep(Duration::from_millis(100));
                    if s.write_all(b" ").is_err() {
                        break;
                    }
                }
            }
        });
        let started = Instant::now();
        let status = ping_address("127.0.0.1", port, Duration::from_millis(300), &status_request("x", 1, 1));
        let took = started.elapsed();
        assert_eq!(status.code.as_deref(), Some("timeout"));
        assert!(took >= Duration::from_millis(550) && took < Duration::from_millis(900), "{took:?}");
    }

    #[test]
    fn lookup_respects_the_deadline() {
        assert_eq!(lookup("127.0.0.1", 5, Instant::now()), Ok(vec!["127.0.0.1:5".parse().unwrap()]));
        // A deadline already passed: no waiting for the system resolver.
        let started = Instant::now();
        let r = lookup("localhost", 5, Instant::now());
        assert!(started.elapsed() < Duration::from_millis(500));
        assert!(r.is_ok() || r == Err("timeout"), "{r:?}");
        let status = ping_address("localhost", 1, Duration::from_millis(500), &status_request("x", 1, 1));
        assert!(!status.online);
    }

    #[test]
    #[ignore]
    fn srv_over_network() {
        // playit.gg tunnels use SRV records.
        println!("{:?}", resolve_address("joinmc.link", 25565));
    }
}
