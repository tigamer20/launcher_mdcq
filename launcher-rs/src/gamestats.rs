//! Stats for the admin website ("Stats" tab): reads the game's output while it runs and sends the deaths and
//! advancements of the player to the website. No mod needed: the game writes its chat in its log ("[CHAT] ...").
//! Only counted on the server of the launcher, not in singleplayer or on another server.
//! The messages are in the language of the player's game: English and French are recognized.
//! Never blocks or breaks the game: any error is ignored.
//!
//! Port of gamestats.js. The JS regexes are matched by hand (no regex crate): every pattern is anchored at the
//! start of the text, so they are prefix checks.
use serde::Serialize;
use std::io::Read;
use std::sync::mpsc::{self, RecvTimeoutError, SyncSender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// /^(?:has made the advancement|...) \[(.+)\]$/
const ADVANCEMENT: &[&str] = &[
    "has made the advancement",
    "has completed the challenge",
    "has reached the goal",
    "a obtenu le progrès",
    "a relevé le défi",
    "a atteint l'objectif",
];

/// /^(?:joined the game|left the game|a rejoint la partie|a quitté la partie)/
const NOT_DEATH: &[&str] = &["joined the game", "left the game", "a rejoint la partie", "a quitté la partie"];

/// The DEATH regex of gamestats.js: the message starts with one of these.
const DEATH: &[&str] = &[
    // English
    "was ", "died", "drowned", "blew up", "burned", "fell ", "hit the ground", "experienced kinetic energy",
    "froze to death", "starved to death", "suffocated", "withered away", "went up in flames", "went off with a bang",
    "walked into", "tried to swim in lava", "discovered the floor was lava", "didn't want to live", "left the confines",
    // French
    "est mort", "a été ", "s'est noyé", "a explosé", "a brûlé", "a péri", "est tombé", "a fait une chute",
    "s'est écrasé", "a heurté", "a percuté", "a suffoqué", "s'est desséché", "s'est flétri", "a gelé",
    "a essayé de nager", "a découvert que le sol", "a quitté les limites", "a succombé", "n'a pas voulu vivre",
];

/// / (?:using|avec|à l'aide de) .*$/ : the weapon part of a death message, cut off.
const WEAPON: &[&str] = &[" using ", " avec ", " à l'aide de "];

/// What a chat line says about the player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Death(String),
    Advancement(String),
}

/// Sent to the website: { deaths: [], advancements: [] }.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Report {
    pub deaths: Vec<String>,
    pub advancements: Vec<String>,
}

impl Report {
    pub fn is_empty(&self) -> bool {
        self.deaths.is_empty() && self.advancements.is_empty()
    }
}

/// `message.replace(/§./g, '')`: removes the Minecraft color codes (§ and the character after it).
fn strip_colors(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut chars = message.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            // `.` doesn't match line terminators: "§\n" keeps the "\n".
            match chars.next() {
                Some(n) if is_line_terminator(n) => {
                    out.push(c);
                    out.push(n);
                }
                Some(_) => {}
                None => out.push(c),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// What JS `.` refuses to match.
fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// JS String.prototype.trim(): whitespace and line terminators. Rust's whitespace has U+0085 (NEL) that JS keeps,
/// and lacks the BOM that JS trims.
fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}')
}

/// `.slice(0, 120)` counts UTF-16 units; a character that would be cut in half is left out.
pub(crate) fn slice_utf16(s: &str, max: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for c in s.chars() {
        units += c.len_utf16();
        if units > max {
            break;
        }
        out.push(c);
    }
    out
}

fn advancement(rest: &str) -> Option<&str> {
    for prefix in ADVANCEMENT {
        let Some(after) = rest.strip_prefix(prefix) else { continue };
        let Some(inner) = after.strip_prefix(" [").and_then(|s| s.strip_suffix(']')) else { continue };
        // (.+): at least one character, none of them a line terminator.
        if !inner.is_empty() && !inner.chars().any(is_line_terminator) {
            return Some(inner);
        }
    }
    None
}

/// What a chat line says about `name`: a death (its cause) or an advancement (its title), or nothing.
pub fn parse(message: &str, name: &str) -> Option<Found> {
    let stripped = strip_colors(message);
    let text = js_trim(&stripped);
    // Player chat starts with "<Name>", so it can't pretend.
    let rest = text.strip_prefix(name)?.strip_prefix(' ')?;
    if let Some(title) = advancement(rest) {
        return Some(Found::Advancement(title.to_string()));
    }
    if NOT_DEATH.iter().any(|p| rest.starts_with(p)) || !DEATH.iter().any(|p| rest.starts_with(p)) {
        return None;
    }
    // "was slain by Zombie using [Sword]" -> "was slain by Zombie". Like the regex, the leftmost occurrence
    // with no line terminator after it (`.*$`), not only the first occurrence of each word.
    let cut = WEAPON
        .iter()
        .flat_map(|w| rest.match_indices(w).map(|(at, _)| at))
        .filter(|&at| !rest[at..].chars().any(is_line_terminator))
        .min()
        .unwrap_or(rest.len());
    Some(Found::Death(slice_utf16(&rest[..cut], 120)))
}

/// `/Connecting to ([^,\s]+), ?\d+/`: the host the game connects to.
pub fn connecting_host(line: &str) -> Option<&str> {
    const NEEDLE: &str = "Connecting to ";
    let mut from = 0;
    while let Some(at) = line[from..].find(NEEDLE) {
        let start = from + at + NEEDLE.len();
        let tail = &line[start..];
        let end = tail.find(|c: char| c == ',' || c.is_whitespace()).unwrap_or(tail.len());
        if end > 0 {
            let after = &tail[end..];
            if let Some(after) = after.strip_prefix(',') {
                let after = after.strip_prefix(' ').unwrap_or(after);
                if after.starts_with(|c: char| c.is_ascii_digit()) {
                    return Some(&tail[..end]);
                }
            }
        }
        from += at + 1;
    }
    None
}

/// `/\[CHAT\] (.*)$/`: the chat message of a log line.
pub fn chat_message(line: &str) -> Option<&str> {
    const NEEDLE: &str = "[CHAT] ";
    let mut from = 0;
    while let Some(at) = line[from..].find(NEEDLE) {
        let rest = &line[from + at + NEEDLE.len()..];
        if !rest.chars().any(is_line_terminator) {
            return Some(rest);
        }
        from += at + 1;
    }
    None
}

/// The state of `line()` in gamestats.js: on the launcher's server or not.
pub struct LineReader {
    name: String,
    server_host: Option<String>,
    on_server: bool,
}

impl LineReader {
    pub fn new(name: &str, server_host: Option<&str>) -> Self {
        Self { name: name.to_string(), server_host: server_host.filter(|h| !h.is_empty()).map(str::to_string), on_server: false }
    }

    pub fn on_server(&self) -> bool {
        self.on_server
    }

    /// One line of the game's output: what it says about the player, only on the launcher's server.
    pub fn line(&mut self, text: &str) -> Option<Found> {
        if let Some(host) = connecting_host(text) {
            self.on_server = self.server_host.as_ref().is_some_and(|h| host.to_lowercase() == h.to_lowercase());
        }
        if text.contains("Starting integrated minecraft server") {
            self.on_server = false;
        }
        if !self.on_server {
            return None;
        }
        parse(chat_message(text)?, &self.name)
    }
}

/// Splits the game's output into lines like onData() in gamestats.js (chunks may end in the middle of a line).
#[derive(Default)]
pub struct LineSplitter {
    buffer: Vec<u8>,
}

impl LineSplitter {
    /// Adds a chunk, returns the complete lines (without "\n" / "\r\n").
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(chunk);
        // A game that never writes a newline can't fill the memory.
        if self.buffer.len() > 1_000_000 {
            let keep = self.buffer.len() - 100_000;
            self.buffer.drain(..keep);
        }
        let mut lines = Vec::new();
        let mut start = 0;
        while let Some(at) = self.buffer[start..].iter().position(|&b| b == b'\n') {
            let mut line = &self.buffer[start..start + at];
            if let [head @ .., b'\r'] = line {
                line = head;
            }
            lines.push(String::from_utf8_lossy(line).into_owned());
            start += at + 1;
        }
        self.buffer.drain(..start);
        lines
    }
}

/// Timings of watch(): a minute before sending, keepAlive every 5 minutes. Shorter in the tests.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub flush_after: Duration,
    pub keep_alive_every: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self { flush_after: Duration::from_secs(60), keep_alive_every: Duration::from_secs(5 * 60) }
    }
}

pub type SendFn = Box<dyn Fn(Report) + Send + Sync + 'static>;
pub type KeepAliveFn = Box<dyn Fn() + Send + Sync + 'static>;

enum Msg {
    Data(Vec<u8>),
    Exit,
}

/// Chunks waiting for the worker. A full queue makes `data()` wait (the game's pipe then fills up): with
/// 64 kB reads, at most about 1 MB is held, like the JS buffer.
const QUEUE_CHUNKS: usize = 16;

/// Feeds a `Watcher` from another thread (e.g. the thread reading the game's stdout), while the thread that
/// waits for the game calls `Watcher::exit()`. Data sent after the exit is ignored.
#[derive(Clone)]
pub struct Feeder {
    tx: SyncSender<Msg>,
}

impl Feeder {
    /// A chunk of the game's output.
    pub fn data(&self, chunk: &[u8]) {
        let _ = self.tx.send(Msg::Data(chunk.to_vec()));
    }
}

/// Follows a running game, fed with its output. Use `watch()` for a reader, or `Watcher` when the output is
/// already read elsewhere (e.g. also written to a log): call `data()` (or a `feeder()`) with each chunk and
/// `exit()` when the game process ends.
pub struct Watcher {
    tx: SyncSender<Msg>,
    worker: Option<JoinHandle<()>>,
}

impl Watcher {
    /// send(report) is called a minute after something happens and when the game closes; keep_alive() every
    /// 5 minutes while the game runs (the website stays awake). Both run on their own thread, never blocking.
    pub fn start(name: &str, server_host: Option<&str>, send: SendFn, keep_alive: Option<KeepAliveFn>) -> Self {
        Self::start_with(name, server_host, send, keep_alive, Timing::default())
    }

    pub fn start_with(name: &str, server_host: Option<&str>, send: SendFn, keep_alive: Option<KeepAliveFn>, timing: Timing) -> Self {
        let (tx, rx) = mpsc::sync_channel::<Msg>(QUEUE_CHUNKS);
        let mut reader = LineReader::new(name, server_host);
        let send = std::sync::Arc::new(send);
        let keep_alive = keep_alive.map(std::sync::Arc::new);
        let worker = std::thread::Builder::new()
            .name("gamestats".into())
            .spawn(move || {
                let mut splitter = LineSplitter::default();
                let mut queue = Report::default();
                let mut flush_at: Option<Instant> = None;
                let mut alive_at = Instant::now() + timing.keep_alive_every;
                let flush = |queue: &mut Report| {
                    if queue.is_empty() {
                        return;
                    }
                    let report = std::mem::take(queue);
                    let send = send.clone();
                    let _ = std::thread::Builder::new().name("gamestats-send".into()).spawn(move || send(report));
                };
                loop {
                    let next = flush_at.map_or(alive_at, |f| f.min(alive_at));
                    let wait = next.saturating_duration_since(Instant::now());
                    match rx.recv_timeout(wait) {
                        Ok(Msg::Data(chunk)) => {
                            for text in splitter.push(&chunk) {
                                match reader.line(&text) {
                                    Some(Found::Death(d)) => queue.deaths.push(d),
                                    Some(Found::Advancement(a)) => queue.advancements.push(a),
                                    None => continue,
                                }
                                if flush_at.is_none() {
                                    flush_at = Some(Instant::now() + timing.flush_after);
                                }
                            }
                        }
                        Ok(Msg::Exit) | Err(RecvTimeoutError::Disconnected) => {
                            flush(&mut queue);
                            return;
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                    }
                    // Checked after every message too, like setTimeout/setInterval: a game that writes all the
                    // time can't hold the report or the keep-alive back.
                    let now = Instant::now();
                    if flush_at.is_some_and(|f| f <= now) {
                        flush_at = None;
                        flush(&mut queue);
                    }
                    if alive_at <= now {
                        alive_at = now + timing.keep_alive_every;
                        if let Some(k) = keep_alive.clone() {
                            let _ = std::thread::Builder::new().name("gamestats-alive".into()).spawn(move || k());
                        }
                    }
                }
            })
            .ok();
        Self { tx, worker }
    }

    /// A chunk of the game's output.
    pub fn data(&self, chunk: &[u8]) {
        let _ = self.tx.send(Msg::Data(chunk.to_vec()));
    }

    /// A handle to feed the output from another thread.
    pub fn feeder(&self) -> Feeder {
        Feeder { tx: self.tx.clone() }
    }

    /// The game closed: sends what is left and stops. Returns when the report has been handed to `send`.
    pub fn exit(mut self) {
        let _ = self.tx.send(Msg::Exit);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Reads the game's stdout on a thread until it closes, then ends the watch.
/// Unlike gamestats.watch(child, ...), which ends on child 'exit', this ends when stdout closes: a helper
/// process that inherits the pipe keeps it open after the game exits. When the launch code knows the game
/// process (control::wait), prefer `Watcher::start` + `feed()` and call `Watcher::exit()` when it ends.
pub fn watch<R: Read + Send + 'static>(
    stdout: R,
    name: &str,
    server_host: Option<&str>,
    send: SendFn,
    keep_alive: Option<KeepAliveFn>,
) -> Option<JoinHandle<()>> {
    watch_with(stdout, name, server_host, send, keep_alive, Timing::default())
}

pub fn watch_with<R: Read + Send + 'static>(
    mut stdout: R,
    name: &str,
    server_host: Option<&str>,
    send: SendFn,
    keep_alive: Option<KeepAliveFn>,
    timing: Timing,
) -> Option<JoinHandle<()>> {
    let watcher = Watcher::start_with(name, server_host, send, keep_alive, timing);
    std::thread::Builder::new()
        .name("gamestats-read".into())
        .spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                match stdout.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => watcher.data(&buf[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            watcher.exit();
        })
        .ok()
}

/// Reads `stdout` on a thread into `watcher` until it closes, without ending the watch: the caller calls
/// `watcher.exit()` when the game process ends (child 'exit' in the JS), even if the pipe stays open.
pub fn feed<R: Read + Send + 'static>(mut stdout: R, watcher: &Watcher) -> Option<JoinHandle<()>> {
    let feeder = watcher.feeder();
    std::thread::Builder::new()
        .name("gamestats-read".into())
        .spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                match stdout.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => feeder.data(&buf[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn d(s: &str) -> Option<Found> {
        Some(Found::Death(s.into()))
    }
    fn a(s: &str) -> Option<Found> {
        Some(Found::Advancement(s.into()))
    }

    // Expected values were produced by running gamestats.js parse() on the same inputs (node).
    #[test]
    fn parse_table() {
        let cases: Vec<(&str, Option<Found>)> = vec![
            ("Steve has made the advancement [Stone Age]", a("Stone Age")),
            ("Steve has completed the challenge [How Did We Get Here?]", a("How Did We Get Here?")),
            ("Steve has reached the goal [Sky's the Limit]", a("Sky's the Limit")),
            ("Steve a obtenu le progrès [L'âge de pierre]", a("L'âge de pierre")),
            ("Steve a relevé le défi [Comment en est-on arrivé là ?]", a("Comment en est-on arrivé là ?")),
            ("Steve a atteint l'objectif [Vers l'infini]", a("Vers l'infini")),
            ("Steve has made the advancement [A [nested] one]", a("A [nested] one")),
            ("Steve has made the advancement []", None),
            ("Steve has made the advancement [Stone Age] extra", None),
            ("Steve has made the advancement Stone Age", None),
            ("§aSteve§r has made the advancement §a[Diamonds!]", a("Diamonds!")),
            ("  Steve has made the advancement [Padded]  ", a("Padded")),
            ("Steve was slain by Zombie", d("was slain by Zombie")),
            ("Steve was slain by Zombie using [Sword of Doom]", d("was slain by Zombie")),
            ("Steve was shot by Skeleton", d("was shot by Skeleton")),
            ("Steve was blown up by Creeper", d("was blown up by Creeper")),
            ("Steve was killed by magic", d("was killed by magic")),
            ("Steve died", d("died")),
            ("Steve died because of Wither", d("died because of Wither")),
            ("Steve drowned", d("drowned")),
            ("Steve drowned whilst trying to escape Drowned", d("drowned whilst trying to escape Drowned")),
            ("Steve blew up", d("blew up")),
            ("Steve burned to death", d("burned to death")),
            ("Steve fell from a high place", d("fell from a high place")),
            ("Steve fell out of the world", d("fell out of the world")),
            ("Steve hit the ground too hard", d("hit the ground too hard")),
            ("Steve experienced kinetic energy", d("experienced kinetic energy")),
            ("Steve froze to death", d("froze to death")),
            ("Steve starved to death", d("starved to death")),
            ("Steve suffocated in a wall", d("suffocated in a wall")),
            ("Steve withered away", d("withered away")),
            ("Steve went up in flames", d("went up in flames")),
            ("Steve went off with a bang", d("went off with a bang")),
            ("Steve walked into fire whilst fighting Blaze", d("walked into fire whilst fighting Blaze")),
            ("Steve walked into danger zone due to Magma Cube", d("walked into danger zone due to Magma Cube")),
            ("Steve tried to swim in lava", d("tried to swim in lava")),
            ("Steve tried to swim in lava to escape Zombie", d("tried to swim in lava to escape Zombie")),
            ("Steve discovered the floor was lava", d("discovered the floor was lava")),
            ("Steve didn't want to live in the same world as Alex", d("didn't want to live in the same world as Alex")),
            ("Steve left the confines of this world", d("left the confines of this world")),
            ("Steve was pricked to death", d("was pricked to death")),
            ("Steve was squashed by a falling anvil", d("was squashed by a falling anvil")),
            ("Steve was killed by Alex using [Excalibur] and more", d("was killed by Alex")),
            ("Steve was slain by Zombie using magic using [Sword]", d("was slain by Zombie")),
            ("Steve est mort", d("est mort")),
            ("Steve est mort de faim", d("est mort de faim")),
            ("Steve a été tué par Zombie", d("a été tué par Zombie")),
            ("Steve a été tué par Zombie avec [Épée]", d("a été tué par Zombie")),
            ("Steve a été tué par Alex à l'aide de [Arc]", d("a été tué par Alex")),
            ("Steve s'est noyé", d("s'est noyé")),
            ("Steve a explosé", d("a explosé")),
            ("Steve a brûlé vif", d("a brûlé vif")),
            ("Steve a péri dans les flammes", d("a péri dans les flammes")),
            ("Steve est tombé de trop haut", d("est tombé de trop haut")),
            ("Steve a fait une chute mortelle", d("a fait une chute mortelle")),
            ("Steve s'est écrasé au sol", d("s'est écrasé au sol")),
            ("Steve a heurté le sol trop fort", d("a heurté le sol trop fort")),
            ("Steve a percuté un mur", d("a percuté un mur")),
            ("Steve a suffoqué dans un mur", d("a suffoqué dans un mur")),
            ("Steve s'est desséché", d("s'est desséché")),
            ("Steve s'est flétri", d("s'est flétri")),
            ("Steve a gelé", d("a gelé")),
            ("Steve a essayé de nager dans la lave", d("a essayé de nager dans la lave")),
            ("Steve a découvert que le sol était de la lave", d("a découvert que le sol était de la lave")),
            ("Steve a quitté les limites de ce monde", d("a quitté les limites de ce monde")),
            ("Steve a succombé à ses blessures", d("a succombé à ses blessures")),
            ("Steve n'a pas voulu vivre dans le même monde que Alex", d("n'a pas voulu vivre dans le même monde que Alex")),
            ("Steve joined the game", None),
            ("Steve left the game", None),
            ("Steve a rejoint la partie", None),
            ("Steve a quitté la partie", None),
            ("Steve left the confines", d("left the confines")),
            ("<Steve> Steve was slain by Zombie", None),
            ("<Steve> was slain by Zombie", None),
            ("<Alex> Steve died", None),
            ("Alex was slain by Steve", None),
            ("Steven was slain by Zombie", None),
            ("Stevewas slain", None),
            ("Steve", None),
            ("Steve ", None),
            ("Steve says hello", None),
            ("Steve wasn't here", None),
            ("Steve was", None),
            ("Steve diedd", d("diedd")),
            ("steve died", None),
            ("Steve  died", None),
            ("§cSteve died", d("died")),
            ("Steve §cdied§r", d("died")),
            ("Steve died§", d("died§")),
            ("[Server] Steve died", None),
            ("Steve was slain by AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", d("was slain by AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")),
            ("Steve was slain by éééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééé", d("was slain by ééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééééé")),
            ("Steve was slain by 😀😀😀xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx", d("was slain by 😀😀😀xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx")),
            ("", None),
        ];
        for (input, expected) in &cases {
            assert_eq!(&parse(input, "Steve"), expected, "input: {input:?}");
        }
    }

    #[test]
    fn colors_and_slices() {
        assert_eq!(strip_colors("§aSteve§r"), "Steve");
        assert_eq!(strip_colors("x§"), "x§");
        assert_eq!(strip_colors("§§a"), "a");
        assert_eq!(strip_colors("§\nx"), "§\nx");
        assert_eq!(slice_utf16("ab😀", 3), "ab");
        assert_eq!(slice_utf16("ab😀", 4), "ab😀");
    }

    // Expected values from the JS regexes (node).
    #[test]
    fn connecting() {
        let cases: &[(&str, Option<&str>)] = &[
            ("[12:00:00] [Render thread/INFO]: Connecting to play.example.com, 25565", Some("play.example.com")),
            ("Connecting to play.example.com,25565", Some("play.example.com")),
            ("Connecting to 1.2.3.4, 25565", Some("1.2.3.4")),
            ("Connecting to play.example.com:25565", None),
            ("Connecting to , 25565", None),
            ("Connecting to host, abc", None),
            ("Connecting to a Connecting to host, 1", Some("host")),
            ("Connecting to host,  25565", None),
            ("Connecting to PLAY.Example.com, 1", Some("PLAY.Example.com")),
        ];
        for (input, expected) in cases {
            assert_eq!(connecting_host(input), *expected, "input: {input:?}");
        }
    }

    #[test]
    fn chat() {
        let cases: &[(&str, Option<&str>)] = &[
            ("[Render thread/INFO]: [System] [CHAT] Steve died", Some("Steve died")),
            ("[CHAT] ", Some("")),
            ("[CHAT]x", None),
            ("a [CHAT] b [CHAT] c", Some("b [CHAT] c")),
            ("[CHAT] a\rb [CHAT] c", Some("c")),
        ];
        for (input, expected) in cases {
            assert_eq!(chat_message(input), *expected, "input: {input:?}");
        }
    }

    #[test]
    fn only_on_the_launcher_server() {
        let mut r = LineReader::new("Steve", Some("Play.Example.com"));
        assert_eq!(r.line("[CHAT] Steve died"), None); // not connected yet
        r.line("[Render thread/INFO]: Connecting to play.example.com, 25565");
        assert!(r.on_server());
        assert_eq!(r.line("[Render thread/INFO]: [System] [CHAT] Steve died"), d("died"));
        assert_eq!(r.line("[Render thread/INFO]: [System] [CHAT] <Steve> Steve died"), None);
        r.line("Connecting to other.server.net, 25565");
        assert!(!r.on_server());
        assert_eq!(r.line("[CHAT] Steve died"), None);
        r.line("Connecting to play.example.com, 25565");
        r.line("[Server thread/INFO]: Starting integrated minecraft server version 1.21.1");
        assert!(!r.on_server()); // singleplayer
        let mut none = LineReader::new("Steve", None);
        none.line("Connecting to play.example.com, 25565");
        assert!(!none.on_server());
        let mut empty = LineReader::new("Steve", Some(""));
        empty.line("Connecting to play.example.com, 25565");
        assert!(!empty.on_server());
    }

    #[test]
    fn splitter() {
        let mut s = LineSplitter::default();
        assert!(s.push(b"abc").is_empty());
        assert_eq!(s.push(b"def\r\nghi\n\nj"), vec!["abcdef", "ghi", ""]);
        assert_eq!(s.push(b"k\n"), vec!["jk"]);
        let big = vec![b'x'; 1_200_000];
        assert!(s.push(&big).is_empty());
        assert_eq!(s.buffer.len(), 100_000);
        assert_eq!(s.push(b"\n")[0].len(), 100_000);
    }

    type Sent = Arc<Mutex<Vec<Report>>>;
    fn collector() -> (Sent, SendFn) {
        let sent: Sent = Arc::default();
        let s = sent.clone();
        (sent, Box::new(move |r| s.lock().unwrap().push(r)))
    }

    const LOG: &str = "[Render thread/INFO]: Connecting to play.example.com, 25565\n\
        [Render thread/INFO]: [System] [CHAT] Steve was slain by Zombie using [Sword]\n\
        [Render thread/INFO]: [System] [CHAT] <Steve> Steve died\n\
        [Render thread/INFO]: [System] [CHAT] Steve has made the advancement [Stone Age]\r\n\
        [Render thread/INFO]: [System] [CHAT] Alex died\n\
        [Render thread/INFO]: [System] [CHAT] Steve a été tué par Zombie avec [Épée]";

    fn expected() -> Report {
        Report {
            deaths: vec!["was slain by Zombie".into(), "a été tué par Zombie".into()],
            advancements: vec!["Stone Age".into()],
        }
    }

    #[test]
    fn watcher_sends_on_exit() {
        let (sent, send) = collector();
        let w = Watcher::start("Steve", Some("play.example.com"), send, None);
        // Chunks cut anywhere, even inside a UTF-8 character.
        for chunk in format!("{LOG}\n").as_bytes().chunks(7) {
            w.data(chunk);
        }
        w.exit();
        std::thread::sleep(Duration::from_millis(100)); // send runs on its own thread
        assert_eq!(*sent.lock().unwrap(), vec![expected()]);
    }

    #[test]
    fn watch_reader_last_line_without_newline() {
        // gamestats.js keeps a last line without "\n" in its buffer: it is never read.
        let (sent, send) = collector();
        let handle = watch(std::io::Cursor::new(LOG.as_bytes().to_vec()), "Steve", Some("play.example.com"), send, None).unwrap();
        handle.join().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let mut want = expected();
        want.deaths.pop();
        assert_eq!(*sent.lock().unwrap(), vec![want]);
    }

    #[test]
    fn watcher_nothing_to_send() {
        let (sent, send) = collector();
        let w = Watcher::start("Steve", None, send, None);
        w.data(format!("{LOG}\n").as_bytes());
        w.exit();
        std::thread::sleep(Duration::from_millis(50));
        assert!(sent.lock().unwrap().is_empty());
    }

    #[test]
    fn watcher_flushes_after_delay_and_keeps_alive() {
        let (sent, send) = collector();
        let alive = Arc::new(Mutex::new(0));
        let a2 = alive.clone();
        let timing = Timing { flush_after: Duration::from_millis(80), keep_alive_every: Duration::from_millis(40) };
        let w = Watcher::start_with("Steve", Some("play.example.com"), send, Some(Box::new(move || *a2.lock().unwrap() += 1)), timing);
        w.data(b"Connecting to play.example.com, 25565\n[CHAT] Steve died\n");
        std::thread::sleep(Duration::from_millis(30));
        w.data(b"[CHAT] Steve drowned\n"); // same report: the timer is already running
        assert!(sent.lock().unwrap().is_empty());
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(sent.lock().unwrap().len(), 1);
        assert_eq!(sent.lock().unwrap()[0].deaths, vec!["died", "drowned"]);
        w.data(b"[CHAT] Steve has reached the goal [Moon]\n");
        w.exit(); // flushed at once
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(sent.lock().unwrap().len(), 2);
        assert_eq!(sent.lock().unwrap()[1].advancements, vec!["Moon"]);
        let beats = *alive.lock().unwrap();
        assert!(beats >= 3, "keepAlive called {beats} times");
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(*alive.lock().unwrap(), beats); // stopped with the game
    }

    #[test]
    fn watcher_flushes_while_output_keeps_coming() {
        let (sent, send) = collector();
        let alive = Arc::new(Mutex::new(0));
        let a2 = alive.clone();
        let timing = Timing { flush_after: Duration::from_millis(50), keep_alive_every: Duration::from_millis(50) };
        let w = Watcher::start_with("Steve", Some("play.example.com"), send, Some(Box::new(move || *a2.lock().unwrap() += 1)), timing);
        w.data(b"Connecting to play.example.com, 25565\n[CHAT] Steve died\n");
        let until = Instant::now() + Duration::from_millis(400);
        while Instant::now() < until {
            w.data(b"[Render thread/INFO]: some noise\n");
        }
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(sent.lock().unwrap().len(), 1, "report held back by the output");
        assert!(*alive.lock().unwrap() >= 3, "keepAlive held back by the output");
        w.exit();
    }

    #[test]
    fn feed_exit_while_pipe_stays_open() {
        // A helper process keeps the pipe open: exit() still sends the report.
        struct Open(Vec<u8>, bool);
        impl Read for Open {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if !self.1 {
                    self.1 = true;
                    buf[..self.0.len()].copy_from_slice(&self.0);
                    return Ok(self.0.len());
                }
                std::thread::sleep(Duration::from_millis(20));
                Err(std::io::ErrorKind::Interrupted.into())
            }
        }
        let (sent, send) = collector();
        let w = Watcher::start("Steve", Some("play.example.com"), send, None);
        let _reader = feed(Open(b"Connecting to play.example.com, 25565\n[CHAT] Steve died\n".to_vec(), false), &w);
        std::thread::sleep(Duration::from_millis(100));
        w.exit();
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(sent.lock().unwrap().len(), 1);
        assert_eq!(sent.lock().unwrap()[0].deaths, vec!["died"]);
    }

    #[test]
    fn parse_regex_edge_cases() {
        // Checked with gamestats.js in node.
        assert_eq!(parse("Steve was slain\r using X\n using Y", "Steve"), d("was slain\r using X\n"));
        assert_eq!(parse("\u{85}Steve died", "Steve"), None);
        assert_eq!(parse("Steve died \u{85}", "Steve"), d("died \u{85}"));
        assert_eq!(parse("\u{feff}Steve died\u{a0}", "Steve"), d("died"));
    }
}
