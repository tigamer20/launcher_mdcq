//! Discord status ("Rich Presence"): the player's Discord profile shows "Joue à ATM Launcher", what they are doing
//! and how many players are on the server. Talks to the Discord app installed on this computer through its local
//! connection (a named pipe on Windows, a socket on Linux), so no library and no internet request.
//! Never blocks or breaks the launcher: without Discord (or with the browser version) nothing happens.
//! Runs on its own thread; the launcher only sends it commands.
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const CLIENT_ID: &str = "1570189924924264498"; // Discord Developer Portal > application "ATM Launcher"
// The launcher's icon, straight from GitHub: Discord shows images from a link, so nothing has to be uploaded to Discord.
pub const LARGE_IMAGE: &str = "https://raw.githubusercontent.com/tigamer20/launcher_mdcq/main/build/icon.png";
const RETRY: Duration = Duration::from_secs(20); // Discord started after the launcher: try again regularly
const POLL: Duration = Duration::from_millis(200);
/// stop() waits this long for the thread, then leaves it behind: a write stuck on a hung Discord must not hang the
/// launcher's exit (a Windows pipe write has no time limit).
const STOP_WAIT: Duration = Duration::from_secs(2);
// Discord's own messages are small; a huge length means a broken stream.
const MAX_FRAME: usize = 1024 * 1024;

pub mod op {
    pub const HANDSHAKE: i32 = 0;
    pub const FRAME: i32 = 1;
    pub const CLOSE: i32 = 2;
    pub const PING: i32 = 3;
    pub const PONG: i32 = 4;
}

/// What to show. `started_at` in milliseconds since 1970 (the "elapsed" timer).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatusInfo {
    pub details: Option<String>,
    pub state: Option<String>,
    pub started_at: Option<u64>,
    /// (online, max) from the last server check.
    pub players: Option<(i64, i64)>,
    /// Up to two (label, url) buttons.
    pub buttons: Vec<(String, String)>,
}

enum Cmd {
    Status(StatusInfo),
    Enabled(bool),
    Stop,
}

/// Handle to the Discord thread. Cheap to clone; the thread ends on stop() or when every handle is dropped.
#[derive(Clone)]
pub struct Discord {
    tx: Sender<Cmd>,
    /// The thread, and a channel that closes when it ends.
    thread: Arc<Mutex<Option<Thread>>>,
}

type Thread = (JoinHandle<()>, Receiver<()>);

impl Discord {
    pub fn start() -> Discord {
        Self::start_with(Box::new(candidates))
    }

    fn start_with(paths: Box<dyn Fn() -> Vec<PathBuf> + Send>) -> Discord {
        let (tx, rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("discord".into())
            .spawn(move || {
                // Dropped when the thread ends, even on a panic.
                let _done = done_tx;
                Worker::new(paths).run(rx);
            })
            .ok()
            .map(|handle| (handle, done_rx));
        Discord { tx, thread: Arc::new(Mutex::new(thread)) }
    }

    /// Shows a status on the player's Discord profile.
    pub fn set_status(&self, info: StatusInfo) {
        let _ = self.tx.send(Cmd::Status(info));
    }

    /// Settings > "Afficher mon activité sur Discord"
    pub fn set_enabled(&self, enabled: bool) {
        let _ = self.tx.send(Cmd::Enabled(enabled));
    }

    /// Closes the connection (Discord then removes the status) and ends the thread.
    /// Waits at most STOP_WAIT: a thread stuck writing to a hung Discord is left behind (it dies with the process).
    pub fn stop(&self) {
        let _ = self.tx.send(Cmd::Stop);
        let thread = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((handle, done)) = thread {
            match done.recv_timeout(STOP_WAIT) {
                Err(RecvTimeoutError::Timeout) => drop(handle), // detached
                _ => {
                    let _ = handle.join();
                }
            }
        }
    }
}

/// Discord listens on discord-ipc-0 to discord-ipc-9 (one per Discord app running: stable, PTB, Canary...).
#[cfg(windows)]
pub fn candidates() -> Vec<PathBuf> {
    (0..10).map(|i| PathBuf::from(format!(r"\\?\pipe\discord-ipc-{i}"))).collect()
}

#[cfg(not(windows))]
pub fn candidates() -> Vec<PathBuf> {
    let base = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .filter_map(|k| std::env::var_os(k).filter(|v| !v.is_empty()))
        .map(PathBuf::from)
        .next()
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    candidates_in(&base)
}

#[cfg(not(windows))]
fn candidates_in(base: &std::path::Path) -> Vec<PathBuf> {
    // Discord installed with Flatpak or Snap puts its socket in a subfolder.
    let dirs = [base.to_path_buf(), base.join("app/com.discordapp.Discord"), base.join("snap.discord"), base.join(".flatpak/dev.vencord.Vesktop/xdg-run")];
    dirs.iter().flat_map(|d| (0..10).map(move |i| d.join(format!("discord-ipc-{i}")))).collect()
}

/// A frame: op and length (little endian i32), then the JSON.
pub fn encode(op: i32, data: &Value) -> Vec<u8> {
    let body = data.to_string().into_bytes();
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(body.len() as i32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

/// Takes the complete frames off the front of `buf`. Err when the stream is broken (bad length).
/// A frame whose JSON doesn't parse comes out as Null (ignored, like the JS).
pub fn decode(buf: &mut Vec<u8>) -> Result<Vec<(i32, Value)>, ()> {
    let mut frames = Vec::new();
    let mut at = 0;
    while buf.len() - at >= 8 {
        let op = i32::from_le_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]]);
        let len = i32::from_le_bytes([buf[at + 4], buf[at + 5], buf[at + 6], buf[at + 7]]);
        if len < 0 || len as usize > MAX_FRAME {
            return Err(());
        }
        let end = at + 8 + len as usize;
        if buf.len() < end {
            break;
        }
        frames.push((op, serde_json::from_slice(&buf[at + 8..end]).unwrap_or(Value::Null)));
        at = end;
    }
    buf.drain(..at);
    Ok(frames)
}

// Discord refuses texts shorter than 2 or longer than 128 characters.
fn field(value: Option<&str>) -> Option<String> {
    let s = value?.trim();
    (s.chars().count() >= 2).then(|| s.chars().take(128).collect())
}

/// The "activity" object of SET_ACTIVITY, fields left out when empty like JSON.stringify drops undefined.
pub fn activity(info: &StatusInfo) -> Value {
    let mut a = serde_json::Map::new();
    let state = field(info.state.as_deref());
    if let Some(d) = field(info.details.as_deref()) {
        a.insert("details".into(), d.into());
    }
    if let Some(start) = info.started_at.filter(|s| *s > 0) {
        a.insert("timestamps".into(), json!({ "start": start }));
    }
    a.insert("assets".into(), json!({ "large_image": LARGE_IMAGE, "large_text": "ATM Launcher" }));
    // "(3 sur 10)" next to the state, only when there is a state to show it with and someone is online
    if let (Some(_), Some((online, max))) = (&state, info.players) {
        if online > 0 && max > 0 {
            a.insert("party".into(), json!({ "id": "atm-server", "size": [online, max] }));
        }
    }
    if let Some(s) = state {
        a.insert("state".into(), s.into());
    }
    let buttons: Vec<Value> = info
        .buttons
        .iter()
        .filter_map(|(label, url)| Some(json!({ "label": field(Some(label))?.chars().take(32).collect::<String>(), "url": url })))
        .take(2)
        .collect();
    if !buttons.is_empty() {
        a.insert("buttons".into(), buttons.into());
    }
    a.insert("instance".into(), false.into());
    Value::Object(a)
}

fn nonce() -> String {
    let mut b = [0u8; 16];
    let _ = getrandom::fill(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40; // UUID v4
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

pub fn set_activity_frame(activity: Option<&Value>) -> Vec<u8> {
    let mut args = json!({ "pid": std::process::id() });
    // No activity: Discord removes the status.
    if let Some(a) = activity {
        args["activity"] = a.clone();
    }
    encode(op::FRAME, &json!({ "cmd": "SET_ACTIVITY", "args": args, "nonce": nonce() }))
}

// ---------- connection ----------

#[cfg(not(windows))]
struct Conn(std::os::unix::net::UnixStream);

#[cfg(not(windows))]
impl Conn {
    fn open(path: &std::path::Path) -> io::Result<Conn> {
        let s = std::os::unix::net::UnixStream::connect(path)?;
        s.set_write_timeout(Some(Duration::from_secs(5)))?;
        s.set_read_timeout(Some(Duration::from_millis(1)))?;
        Ok(Conn(s))
    }

    /// Reads what has arrived without waiting. Err when Discord closed the connection.
    fn poll(&mut self, buf: &mut Vec<u8>) -> io::Result<()> {
        let mut chunk = [0u8; 4096];
        loop {
            match self.0.read(&mut chunk) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => return Ok(()),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    }

    fn send(&mut self, data: &[u8]) -> io::Result<()> {
        self.0.write_all(data)
    }
}

#[cfg(windows)]
struct Conn(std::fs::File);

#[cfg(windows)]
impl Conn {
    fn open(path: &std::path::Path) -> io::Result<Conn> {
        Ok(Conn(std::fs::OpenOptions::new().read(true).write(true).open(path)?))
    }

    /// A blocking read on a synchronous pipe would also block writes: only read what PeekNamedPipe says is there.
    fn poll(&mut self, buf: &mut Vec<u8>) -> io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::Pipes::PeekNamedPipe;
        loop {
            let mut available: u32 = 0;
            // SAFETY: valid pipe handle owned by self.0; only the "bytes available" count is written.
            let ok = unsafe { PeekNamedPipe(self.0.as_raw_handle(), std::ptr::null_mut(), 0, std::ptr::null_mut(), &mut available, std::ptr::null_mut()) };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            if available == 0 {
                return Ok(());
            }
            let mut chunk = vec![0u8; available.min(64 * 1024) as usize];
            let n = self.0.read(&mut chunk)?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            buf.extend_from_slice(&chunk[..n]);
        }
    }

    fn send(&mut self, data: &[u8]) -> io::Result<()> {
        self.0.write_all(data)?;
        self.0.flush()
    }
}

// ---------- worker ----------

struct Worker {
    paths: Box<dyn Fn() -> Vec<PathBuf> + Send>,
    enabled: bool,
    conn: Option<Conn>,
    ready: bool,
    buffer: Vec<u8>,
    /// The last status asked for, sent again after a reconnect.
    activity: Option<Value>,
    /// When to try connecting (None: not wanted yet, or disabled).
    connect_at: Option<Instant>,
    /// set_enabled(false) leaves 200 ms to remove the status before closing.
    disconnect_at: Option<Instant>,
}

impl Worker {
    fn new(paths: Box<dyn Fn() -> Vec<PathBuf> + Send>) -> Worker {
        Worker { paths, enabled: true, conn: None, ready: false, buffer: Vec::new(), activity: None, connect_at: None, disconnect_at: None }
    }

    fn run(mut self, rx: Receiver<Cmd>) {
        loop {
            match rx.recv_timeout(POLL) {
                Ok(Cmd::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(Cmd::Status(info)) => {
                    self.activity = Some(activity(&info));
                    self.connect();
                    self.send();
                }
                Ok(Cmd::Enabled(true)) => {
                    self.enabled = true;
                    self.disconnect_at = None;
                    self.connect();
                    self.send();
                }
                Ok(Cmd::Enabled(false)) => {
                    self.enabled = false;
                    if self.ready && self.conn.is_some() {
                        self.activity = None;
                        self.send(); // removes the status before leaving
                    }
                    self.connect_at = None;
                    self.disconnect_at = Some(Instant::now() + Duration::from_millis(200));
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            let now = Instant::now();
            if self.disconnect_at.is_some_and(|t| now >= t) {
                self.disconnect_at = None;
                self.disconnect();
            }
            self.read();
            if self.connect_at.is_some_and(|t| now >= t) {
                self.connect();
            }
        }
        self.disconnect();
    }

    fn connect(&mut self) {
        if !self.enabled || self.conn.is_some() {
            return;
        }
        self.connect_at = None;
        let Some(mut conn) = (self.paths)().iter().find_map(|p| Conn::open(p).ok()) else {
            self.connect_at = Some(Instant::now() + RETRY);
            return;
        };
        self.buffer.clear();
        if conn.send(&encode(op::HANDSHAKE, &json!({ "v": 1, "client_id": CLIENT_ID }))).is_err() {
            return self.lost();
        }
        self.conn = Some(conn);
    }

    fn disconnect(&mut self) {
        self.ready = false;
        self.conn = None;
        self.buffer.clear();
    }

    // Discord closed or restarted.
    fn lost(&mut self) {
        self.disconnect();
        if self.enabled && self.connect_at.is_none() {
            self.connect_at = Some(Instant::now() + RETRY);
        }
    }

    fn write(&mut self, data: &[u8]) {
        if let Some(conn) = self.conn.as_mut() {
            if conn.send(data).is_err() {
                self.lost();
            }
        }
    }

    fn send(&mut self) {
        if self.ready && self.conn.is_some() {
            let frame = set_activity_frame(self.activity.as_ref());
            self.write(&frame);
        }
    }

    fn read(&mut self) {
        let Some(conn) = self.conn.as_mut() else { return };
        if conn.poll(&mut self.buffer).is_err() {
            return self.lost();
        }
        let Ok(frames) = decode(&mut self.buffer) else { return self.lost() };
        for (code, data) in frames {
            match code {
                op::PING => self.write(&encode(op::PONG, &data)),
                // e.g. wrong application id: stay quiet
                op::CLOSE => return self.disconnect(),
                op::FRAME if data["cmd"] == "DISPATCH" && data["evt"] == "READY" => {
                    self.ready = true;
                    self.send();
                }
                _ => {}
            }
            if self.conn.is_none() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_encoding() {
        let f = encode(op::HANDSHAKE, &json!({ "v": 1, "client_id": CLIENT_ID }));
        let body = br#"{"client_id":"1570189924924264498","v":1}"#;
        assert_eq!(&f[0..4], &[0, 0, 0, 0]);
        assert_eq!(&f[4..8], &(body.len() as u32).to_le_bytes());
        assert_eq!(&f[8..], body);
        assert_eq!(encode(op::PONG, &json!({}))[..], [4, 0, 0, 0, 2, 0, 0, 0, b'{', b'}']);
    }

    #[test]
    fn frame_decoding() {
        let mut buf = encode(op::PING, &json!({"a": 1}));
        buf.extend(encode(op::FRAME, &json!("x")));
        let partial = encode(op::CLOSE, &json!({}));
        buf.extend_from_slice(&partial[..5]);
        let frames = decode(&mut buf).unwrap();
        assert_eq!(frames, vec![(op::PING, json!({"a": 1})), (op::FRAME, json!("x"))]);
        assert_eq!(buf, partial[..5]);
        buf.extend_from_slice(&partial[5..]);
        assert_eq!(decode(&mut buf).unwrap(), vec![(op::CLOSE, json!({}))]);
        assert!(buf.is_empty());
        let mut bad = vec![1, 0, 0, 0, 0xff, 0xff, 0xff, 0xff];
        assert!(decode(&mut bad).is_err());
        let mut broken = vec![1, 0, 0, 0, 1, 0, 0, 0, b'{'];
        assert_eq!(decode(&mut broken).unwrap(), vec![(1, Value::Null)]);
    }

    #[test]
    fn activity_fields() {
        let info = StatusInfo {
            details: Some("En jeu".into()),
            state: Some("  Saison 3 ".into()),
            started_at: Some(1_700_000_000_000),
            players: Some((3, 10)),
            buttons: vec![("Site".into(), "https://example.com".into())],
        };
        assert_eq!(
            activity(&info),
            json!({
                "details": "En jeu", "state": "Saison 3", "timestamps": { "start": 1_700_000_000_000u64 },
                "assets": { "large_image": LARGE_IMAGE, "large_text": "ATM Launcher" },
                "party": { "id": "atm-server", "size": [3, 10] },
                "buttons": [{ "label": "Site", "url": "https://example.com" }], "instance": false
            })
        );
        // No state: no party; too short texts left out; nobody online: no party.
        let a = activity(&StatusInfo { details: Some("x".into()), players: Some((3, 10)), ..Default::default() });
        assert_eq!(a, json!({ "assets": { "large_image": LARGE_IMAGE, "large_text": "ATM Launcher" }, "instance": false }));
        let a = activity(&StatusInfo { state: Some("ok".into()), players: Some((0, 10)), ..Default::default() });
        assert!(a.get("party").is_none());
        assert_eq!(field(Some(&"é".repeat(200))).map(|s| s.chars().count()), Some(128));
    }

    #[test]
    fn set_activity_payload() {
        let f = set_activity_frame(None);
        let mut buf = f.clone();
        let (code, v) = decode(&mut buf).unwrap().remove(0);
        assert_eq!(code, op::FRAME);
        assert_eq!(v["cmd"], "SET_ACTIVITY");
        assert_eq!(v["args"]["pid"], std::process::id());
        assert!(v["args"].get("activity").is_none());
        let n = v["nonce"].as_str().unwrap();
        assert_eq!((n.len(), &n[14..15]), (36, "4"));
    }

    #[cfg(not(windows))]
    #[test]
    fn socket_candidates() {
        let c = candidates_in(std::path::Path::new("/run/user/1000"));
        assert_eq!(c.len(), 40);
        assert_eq!(c[0], PathBuf::from("/run/user/1000/discord-ipc-0"));
        assert_eq!(c[19], PathBuf::from("/run/user/1000/app/com.discordapp.Discord/discord-ipc-9"));
        assert_eq!(c[39], PathBuf::from("/run/user/1000/.flatpak/dev.vencord.Vesktop/xdg-run/discord-ipc-9"));
    }

    #[cfg(not(windows))]
    fn read_frame(s: &mut std::os::unix::net::UnixStream) -> (i32, Value) {
        let mut head = [0u8; 8];
        s.read_exact(&mut head).unwrap();
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let mut body = vec![0u8; len];
        s.read_exact(&mut body).unwrap();
        (i32::from_le_bytes([head[0], head[1], head[2], head[3]]), serde_json::from_slice(&body).unwrap())
    }

    // A fake Discord: handshake, READY, then the status, a PING answered, and the status removed when disabled.
    #[cfg(not(windows))]
    #[test]
    fn talks_to_a_fake_discord() {
        let dir = std::env::temp_dir().join(format!("atm-discord-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("discord-ipc-3");
        let _ = std::fs::remove_file(&path);
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let candidates = vec![dir.join("discord-ipc-0"), path.clone()];
        let discord = Discord::start_with(Box::new(move || candidates.clone()));
        discord.set_status(StatusInfo { details: Some("Dans le launcher".into()), state: Some("Saison 3".into()), ..Default::default() });

        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let (code, hello) = read_frame(&mut s);
        assert_eq!((code, hello["client_id"].as_str()), (op::HANDSHAKE, Some(CLIENT_ID)));
        s.write_all(&encode(op::FRAME, &json!({ "cmd": "DISPATCH", "evt": "READY" }))).unwrap();
        let (code, set) = read_frame(&mut s);
        assert_eq!(code, op::FRAME);
        assert_eq!(set["args"]["activity"]["details"], "Dans le launcher");
        s.write_all(&encode(op::PING, &json!({ "n": 7 }))).unwrap();
        assert_eq!(read_frame(&mut s), (op::PONG, json!({ "n": 7 })));
        discord.set_enabled(false);
        let (_, cleared) = read_frame(&mut s);
        assert!(cleared["args"].get("activity").is_none());
        // Then the connection closes.
        let mut rest = Vec::new();
        assert_eq!(s.read_to_end(&mut rest).unwrap(), 0);
        discord.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(windows))]
    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("atm-discord-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(not(windows))]
    fn handshake(listener: &std::os::unix::net::UnixListener) -> std::os::unix::net::UnixStream {
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        assert_eq!(read_frame(&mut s).0, op::HANDSHAKE);
        s.write_all(&encode(op::FRAME, &json!({ "cmd": "DISPATCH", "evt": "READY" }))).unwrap();
        s
    }

    // CLOSE from Discord (e.g. wrong application id): disconnects and stays quiet, no retry.
    #[cfg(not(windows))]
    #[test]
    fn close_frame_disconnects_quietly() {
        let dir = test_dir("close");
        let path = dir.join("discord-ipc-0");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let candidates = vec![path.clone()];
        let discord = Discord::start_with(Box::new(move || candidates.clone()));
        discord.set_status(StatusInfo { details: Some("x".into()), ..Default::default() });
        let mut s = handshake(&listener);
        assert_eq!(read_frame(&mut s).0, op::FRAME);
        s.write_all(&encode(op::CLOSE, &json!({ "code": 4000, "message": "Invalid Client ID" }))).unwrap();
        let mut rest = Vec::new();
        assert_eq!(s.read_to_end(&mut rest).unwrap(), 0);
        discord.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    // Discord restarted: the worker reconnects (shortened retry here) and sends the last status again.
    #[cfg(not(windows))]
    #[test]
    fn reconnects_and_sends_the_status_again() {
        let dir = test_dir("reconnect");
        let path = dir.join("discord-ipc-0");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let (tx, rx) = mpsc::channel();
        let mut worker = Worker::new(Box::new(move || vec![path.clone()]));
        let thread = std::thread::spawn(move || {
            worker.activity = Some(activity(&StatusInfo { details: Some("Saison 3".into()), ..Default::default() }));
            worker.connect();
            // Drive the worker by hand so the 20 s retry can be skipped.
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if rx.try_recv().is_ok() {
                    break;
                }
                worker.read();
                if worker.conn.is_none() {
                    worker.connect_at = None;
                    worker.connect();
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let mut s = handshake(&listener);
        assert_eq!(read_frame(&mut s).1["args"]["activity"]["details"], "Saison 3");
        drop(s); // Discord quits
        let mut s = handshake(&listener);
        assert_eq!(read_frame(&mut s).1["args"]["activity"]["details"], "Saison 3");
        tx.send(()).unwrap();
        thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    // stop() returns even when the thread is stuck (as in a pipe write to a hung Discord; here a long sleep).
    #[cfg(not(windows))]
    #[test]
    fn stop_does_not_hang_on_a_stuck_thread() {
        let (tx, _rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let handle = std::thread::spawn(move || {
            let _done = done_tx;
            std::thread::sleep(Duration::from_secs(30));
        });
        let discord = Discord { tx, thread: Arc::new(Mutex::new(Some((handle, done_rx)))) };
        let started = Instant::now();
        discord.stop();
        let took = started.elapsed();
        assert!(took >= STOP_WAIT && took < STOP_WAIT + Duration::from_secs(1), "{took:?}");
    }
}
