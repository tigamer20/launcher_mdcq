//! Shared launcher state, the egui interface (app/*.rs) and the background workers it starts.
mod rebirth;
mod intro;
mod theme;
mod themes;
mod views;

use crate::{config, pack::ServerManifest, status::{self, PingOptions, ServerStatus}, sync};
use eframe::egui;
use std::{collections::{HashMap, HashSet}, sync::{atomic::{AtomicBool, Ordering}, mpsc::{self, Receiver, Sender}, Arc}, thread, time::Duration};

#[derive(Clone, Debug)]
pub enum Event {
    Manifest(Result<ServerManifest, String>),
    ServerStatus(ServerStatus),
    Progress(crate::events::Status),
    JobFinished(Result<(), String>),
    GameClosed(Option<String>),
    UpdateAvailable(Option<crate::updater::Release>),
    BetaChecked(Result<bool, String>),
    GameStarted(bool),
    PhotoSubmitted(Result<(), String>),
    /// Microsoft login finished: the player's name, or the error to show.
    LoggedIn(Result<String, String>),
    /// A gallery photo decoded off the UI thread: file, size, RGBA pixels.
    Photo(String, [usize; 2], Vec<u8>),
}

#[derive(Debug, Default)]
pub struct State {
    pub manifest: Option<ServerManifest>,
    pub server_status: Option<ServerStatus>,
    pub last_error: Option<String>,
    pub progress: Option<crate::events::Status>,
    pub busy: bool,
    pub update: Option<crate::updater::Release>,
    pub beta_message: Option<String>,
    pub photo_message: Option<String>,
}

pub struct LauncherApp {
    pub state: State,
    events: Receiver<Event>,
    sender: Sender<Event>,
    tab: Tab,
    settings: serde_json::Value,
    beta_key: String,
    discord: crate::discord::Discord,
    in_game: bool,
    /// What the job running now does (the button and the progress text depend on it).
    job: Job,
    account: Option<crate::account::Account>,
    login: Option<Arc<AtomicBool>>,
    login_error: Option<String>,
    /// Installed modpack in the season folder (None: never installed, the button says INSTALLER).
    installed: Option<crate::modpack::InstalledState>,
    /// Decoded gallery photos, and the ones being decoded.
    photos: HashMap<String, egui::TextureHandle>,
    loading_photos: HashSet<String>,
    carousel: Carousel,
    viewer: Option<usize>,
    intro: Option<Intro>,
    rebirth_started: Option<f64>,
    rebirth: intro::RebirthState,
    snow: themes::winter::SnowField,
    /// The other special themes (themes/seasonal.rs).
    fx: themes::seasonal::Field,
    /// Areas the theme layer leaves empty this frame (the home title).
    theme_exclude: Vec<egui::Rect>,
    /// Screen rectangles of the parts the tutorial points at.
    anchors: HashMap<&'static str, egui::Rect>,
    /// When the first manifest answer (or error) arrived: the launcher is "loaded".
    loaded_at: Option<f64>,
    started_at: Option<f64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Job { #[default] None, Install, Play }

#[derive(Default)]
struct Carousel { index: usize, since: f64, previous: Option<String> }

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab { Home, News, Photos, Me }

#[derive(Clone, Copy, PartialEq)]
enum Intro {
    /// First open after the Electron → Rust update: the launcher is shown but locked, the animation starts
    /// 3 s after it finished loading (owner request).
    Waiting,
    Rebirth,
    Tutorial(u8),
}

/// Seconds the launcher stays locked after loading before the rebirth animation starts.
const REBIRTH_DELAY: f64 = 3.0;
/// Longest wait for the server before counting the launcher as loaded (offline players get the animation too).
const LOAD_TIMEOUT: f64 = 10.0;
/// Seconds between two photos of the home carousel, and the crossfade.
const CAROUSEL_SECONDS: f64 = 9.0;
const CAROUSEL_FADE: f64 = 1.2;

impl LauncherApp {
    pub fn new(ctx: &egui::Context) -> Self {
        theme::install(ctx);
        themes::detect_reduced_motion();
        let (events, sender) = start_worker();
        let settings = crate::settings::load();
        let beta_key = settings.get("beta").and_then(|v| v.get("key")).and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let discord = crate::discord::Discord::start();
        discord.set_enabled(settings.get("discordStatus").and_then(serde_json::Value::as_bool).unwrap_or(true));
        let account = crate::account::load();
        if account.is_some() {
            thread::spawn(|| {
                if let Ok(account) = crate::auth::refresh(&config::get().azure_client_id) {
                    let player = crate::presence::Player { name: account.name, uuid: account.uuid, access_token: account.access_token, login_at: account.login_at.unwrap_or(0) };
                    crate::presence::report(&config::get().server_url, &player, "open", config::VERSION);
                }
            });
        }
        let flag = |key: &str| settings.get(key).and_then(serde_json::Value::as_bool).unwrap_or(false);
        let intro = if flag("rebirthPending") { Some(Intro::Waiting) } else if !flag("tutorialDone") { Some(Intro::Tutorial(0)) } else { None };
        Self {
            state: State::default(), events, sender, tab: Tab::Home, settings, beta_key, discord, in_game: false, job: Job::None,
            account, login: None, login_error: None, installed: None, photos: HashMap::new(), loading_photos: HashSet::new(),
            carousel: Carousel::default(), viewer: None, intro, rebirth_started: None, rebirth: Default::default(),
            snow: Default::default(), fx: Default::default(), theme_exclude: Vec::new(), anchors: HashMap::new(), loaded_at: None, started_at: None,
        }
    }

    fn play(&mut self, solo: bool) {
        if self.state.busy { return; }
        self.state.busy = true;
        self.job = Job::Play;
        self.state.last_error = None;
        self.state.progress = None;
        crate::control::begin();
        let tx = self.sender.clone();
        thread::spawn(move || {
            let result = prepare_and_launch(&tx, solo);
            crate::control::end();
            if let Err(error) = result { let _ = tx.send(Event::JobFinished(Err(error))); }
        });
    }

    fn install(&mut self) {
        if self.state.busy { return; }
        self.state.busy = true;
        self.job = Job::Install;
        self.state.last_error = None;
        self.state.progress = None;
        let tx = self.sender.clone();
        crate::control::begin();
        thread::spawn(move || {
            let result = prepare_only(&tx);
            crate::control::end();
            let _ = tx.send(Event::JobFinished(result));
        });
    }

    fn start_login(&mut self) {
        if self.login.is_some() { return; }
        let cancel = Arc::new(AtomicBool::new(false));
        self.login = Some(cancel.clone());
        self.login_error = None;
        let tx = self.sender.clone();
        thread::spawn(move || {
            let result = crate::auth::login(&config::get().azure_client_id, &cancel).map(|account| account.name).map_err(|e| e.to_string());
            if !cancel.load(Ordering::Relaxed) { let _ = tx.send(Event::LoggedIn(result)); }
        });
    }

    fn cancel_login(&mut self) {
        if let Some(cancel) = self.login.take() { cancel.store(true, Ordering::Relaxed); }
    }

    fn logout(&mut self) {
        crate::account::logout();
        self.account = None;
    }

    fn refresh_installed(&mut self) {
        self.installed = self.state.manifest.as_ref().and_then(|pack| crate::modpack::installed_state(&crate::paths::instance_dir(pack.season.as_deref())));
    }

    /// The published modpack differs from the installed one.
    fn modpack_update(&self) -> bool {
        let published = self.state.manifest.as_ref().and_then(|p| p.modpack.as_ref()).and_then(|m| m.version.as_deref());
        matches!((&self.installed, published), (Some(installed), Some(version)) if installed.version.as_deref() != Some(version))
    }

    fn setting_bool(&self, key: &str, default: bool) -> bool {
        self.settings.get(key).and_then(serde_json::Value::as_bool).unwrap_or(default)
    }

    /// News the player hasn't opened yet (amber dot on the Nouvelles tab).
    fn unread_news(&self) -> bool {
        let Some(pack) = &self.state.manifest else { return false };
        let Some(latest) = pack.news.first() else { return false };
        let key = latest.id.clone().unwrap_or_else(|| latest.title.clone());
        self.settings.get("newsSeen").and_then(serde_json::Value::as_str) != Some(key.as_str())
    }

    fn mark_news_read(&mut self) {
        if !self.unread_news() { return; }
        if let Some(latest) = self.state.manifest.as_ref().and_then(|p| p.news.first()) {
            let key = latest.id.clone().unwrap_or_else(|| latest.title.clone());
            save_setting(&mut self.settings, "newsSeen", serde_json::Value::String(key));
        }
    }

    /// The texture of a gallery photo, decoding it in the background the first time.
    fn photo_texture(&mut self, file: &str) -> Option<egui::TextureHandle> {
        if let Some(texture) = self.photos.get(file) { return Some(texture.clone()); }
        if self.loading_photos.insert(file.to_string()) {
            let tx = self.sender.clone();
            let file = file.to_string();
            thread::spawn(move || {
                let decoded = crate::api::gallery_image(&config::get().server_url, &file).and_then(|bytes| image::load_from_memory(&bytes).ok());
                if let Some(image) = decoded {
                    // Big photos are reduced: the window is at most a few thousand pixels wide.
                    let image = if image.width() > 2400 { image.resize(2400, 2400, image::imageops::FilterType::Triangle) } else { image };
                    let rgba = image.to_rgba8();
                    let _ = tx.send(Event::Photo(file, [rgba.width() as usize, rgba.height() as usize], rgba.into_raw()));
                }
            });
        }
        None
    }

    fn handle(&mut self, ctx: &egui::Context, event: Event) {
        match event {
            Event::GameStarted(hide) => {
                self.in_game = true;
                self.state.progress = None;
                ctx.send_viewport_cmd(if hide { egui::ViewportCommand::Visible(false) } else { egui::ViewportCommand::Minimized(true) });
            }
            Event::Progress(status) => self.state.progress = Some(status),
            Event::JobFinished(result) => {
                self.state.busy = false;
                self.job = Job::None;
                self.state.progress = None;
                match result { Ok(()) => {}, Err(error) => self.state.last_error = Some(error) }
                self.refresh_installed();
            }
            Event::GameClosed(error) => {
                self.in_game = false;
                self.state.busy = false;
                self.job = Job::None;
                self.state.last_error = error;
                self.refresh_installed();
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            Event::BetaChecked(Ok(true)) => {
                self.state.beta_message = Some(if crate::api::beta_set(true, &self.beta_key).is_ok() { "Clé valide. Le programme bêta est activé.".into() } else { "Impossible d'enregistrer les paramètres.".into() });
                self.settings = crate::settings::load();
            }
            Event::BetaChecked(Ok(false)) => self.state.beta_message = Some("Cette clé bêta n'est pas valide.".into()),
            Event::BetaChecked(Err(error)) => self.state.beta_message = Some(error),
            Event::PhotoSubmitted(Ok(())) => self.state.photo_message = Some("Merci! Ta photo sera visible quand un admin l'aura approuvée.".into()),
            Event::PhotoSubmitted(Err(error)) => self.state.photo_message = Some(error),
            Event::LoggedIn(result) => {
                self.login = None;
                match result {
                    Ok(_) => { self.account = crate::account::load(); self.login_error = None; }
                    Err(error) => self.login_error = Some(error),
                }
            }
            Event::Photo(file, size, pixels) => {
                self.loading_photos.remove(&file);
                let image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);
                let texture = ctx.load_texture(format!("photo-{file}"), image, egui::TextureOptions::LINEAR);
                self.photos.insert(file, texture);
            }
            Event::Manifest(result) => {
                let now = ctx.input(|i| i.time);
                self.loaded_at.get_or_insert(now);
                let first = self.state.manifest.is_none();
                self.state.apply(Event::Manifest(result));
                if first || !self.state.busy { self.refresh_installed(); }
                if let Some(pack) = &self.state.manifest {
                    let keep = pack.gallery_files();
                    self.photos.retain(|file, _| keep.contains(file));
                }
            }
            other => self.state.apply(other),
        }
    }
}

impl eframe::App for LauncherApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        while let Ok(event) = self.events.try_recv() { self.handle(&ctx, event); }
        let now = ctx.input(|i| i.time);
        if self.started_at.is_none() { crate::telemetry::send(crate::telemetry::Event::Start { startup_ms: crate::telemetry::since_start_ms() }); }
        let started = *self.started_at.get_or_insert(now);
        if self.loaded_at.is_none() && now - started > LOAD_TIMEOUT { self.loaded_at = Some(now); }
        let locked = self.intro_locks_input(now);
        if !locked && ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::D)) {
            let enabled = !self.setting_bool("devTab", false);
            save_setting(&mut self.settings, "devTab", serde_json::Value::Bool(enabled));
            if enabled { self.tab = Tab::Me; }
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let season = self.state.manifest.as_ref().map(|p| p.season_name().to_string());
        let players = self.state.server_status.as_ref().filter(|s| s.online).and_then(|s| s.players.as_ref()).map(|p| (p.online, p.max));
        self.discord.set_status(crate::discord::StatusInfo {
            details: Some(if self.in_game { "En jeu".into() } else { "Dans le launcher".into() }),
            state: season,
            players: if self.in_game { players } else { None },
            ..Default::default()
        });

        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, theme::BG);
        let bar = egui::Rect::from_min_size(full.min, egui::vec2(full.width(), 42.0));
        let body = egui::Rect::from_min_max(egui::pos2(full.left(), bar.bottom()), full.max);
        self.anchors.clear();
        self.view_body(ui, body, now);
        self.view_titlebar(ui, bar);
        if self.tab == Tab::Photos && !locked {
            if let Some(path) = ctx.input(|i| i.raw.dropped_files.iter().next().map(|file| file.path().to_path_buf())) { submit_photo(path, self.sender.clone()); }
        }
        self.view_intro(&ctx, now);
    }
}

impl LauncherApp {
    fn finish_intro(&mut self) {
        self.intro = None;
        let mut changes = serde_json::Map::new();
        changes.insert("rebirthPending".into(), serde_json::Value::Bool(false));
        changes.insert("tutorialDone".into(), serde_json::Value::Bool(true));
        let _ = crate::settings::save(&changes);
        if let serde_json::Value::Object(map) = &mut self.settings { map.extend(changes); }
    }
}

fn save_setting(settings: &mut serde_json::Value, key: &str, value: serde_json::Value) {
    let mut changes = serde_json::Map::new();
    changes.insert(key.to_string(), value.clone());
    if crate::settings::save(&changes).is_ok() {
        if let serde_json::Value::Object(map) = settings { map.insert(key.to_string(), value); }
    }
}

fn save_winter_setting(settings: &mut serde_json::Value, key: &str, value: serde_json::Value) {
    let mut winter = settings.get("winter").cloned().unwrap_or_else(|| crate::settings::defaults()["winter"].clone());
    if key == "amount" {
        if let Some(map) = winter.as_object_mut() { map.insert(key.into(), value); }
    } else if let Some(effects) = winter.get_mut("effects").and_then(serde_json::Value::as_object_mut) {
        effects.insert(key.into(), value);
    }
    save_setting(settings, "winter", winter);
}

fn rand_unit(state: &mut u32) -> f32 {
    if *state == 0 { *state = 0x91e1_0da5; }
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state as f32 / u32::MAX as f32
}

fn open_folder(path: &std::path::Path) {
    let _ = std::fs::create_dir_all(path);
    #[cfg(windows)]
    let (program, args) = ("explorer", vec![path.as_os_str()]);
    #[cfg(target_os = "macos")]
    let (program, args) = ("open", vec![path.as_os_str()]);
    #[cfg(all(unix, not(target_os = "macos")))]
    let (program, args) = ("xdg-open", vec![path.as_os_str()]);
    let mut command = std::process::Command::new(program);
    command.args(args);
    crate::minecraft::hide_console(&mut command);
    let _ = command.spawn();
}

fn submit_photo(path: std::path::PathBuf, tx: Sender<Event>) {
    thread::spawn(move || {
        let result = (|| -> Result<(), String> {
            let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
            if size == 0 || size > crate::api::MAX_PHOTO_BYTES as u64 { return Err("Photo trop grosse (10 Mo maximum)".into()); }
            let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
            let account = crate::auth::refresh(&config::get().azure_client_id).map_err(|e| e.to_string())?;
            let player = crate::presence::Player { name: account.name, uuid: account.uuid, access_token: account.access_token, login_at: account.login_at.unwrap_or(0) };
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("Photo");
            crate::api::gallery_submit(&config::get().server_url, &player, name, &bytes).map_err(|e| e.to_string())
        })();
        let _ = tx.send(Event::PhotoSubmitted(result));
    });
}

fn prepare_only(tx: &Sender<Event>) -> Result<(), String> {
    use crate::events::{Status, Step};
    let report = |status| { let _ = tx.send(Event::Progress(status)); };
    let base = &config::get().server_url;
    let pack = sync::fetch_manifest(base).map_err(crate::telemetry::fail("manifest"))?;
    if let Some(maintenance) = pack.active_maintenance() {
        return Err(if maintenance.message.is_empty() { "Le serveur est en maintenance.".into() } else { maintenance.message.clone() });
    }
    let published = pack.modpack.as_ref().ok_or("Le modpack n'est pas encore publié. Reviens un peu plus tard!")?;
    let url = published.manifest_url.as_deref().ok_or("Le modpack n'est pas encore publié. Reviens un peu plus tard!")?;
    let game_dir = crate::paths::instance_dir(pack.season.as_deref());
    std::fs::create_dir_all(&game_dir).map_err(crate::telemetry::fail("game_dir"))?;
    report(Status::new(Step::Modpack, "Lecture du modpack…"));
    let mp = crate::modpack::fetch_modpack_manifest(url).map_err(crate::telemetry::fail("modpack_manifest"))?;
    let mc = mp.minecraft.as_deref().or(published.minecraft.as_deref()).ok_or("Version Minecraft absente du modpack.")?;
    let neo = mp.neoforge.as_deref().or(published.neoforge.as_deref()).ok_or("Version NeoForge absente du modpack.")?;
    let version = crate::minecraft::install_neoforge(&crate::paths::root(), mc, neo, &report).map_err(crate::telemetry::fail("neoforge"))?;
    crate::minecraft::install(&crate::paths::root(), &version, &report).map_err(crate::telemetry::fail("minecraft"))?;
    crate::modpack::sync_modpack(&game_dir, &mp, &report).map_err(crate::telemetry::fail("modpack_sync"))?;
    sync::sync(&game_dir, base, &pack, &report).map_err(crate::telemetry::fail("server_sync"))?;
    Ok(())
}

/// Starts manifest and server polling away from the UI thread. The UI owns the receiver and applies events.
pub fn start_worker() -> (Receiver<Event>, Sender<Event>) {
    let (tx, rx) = mpsc::channel();
    let worker_tx = tx.clone();
    thread::Builder::new().name("atm-polling".into()).spawn(move || polling_loop(worker_tx))
        .unwrap_or_else(|e| panic!("could not start launcher worker: {e}"));
    (rx, tx)
}

fn install_update(release: crate::updater::Release, tx: Sender<Event>) {
    thread::spawn(move || {
        let progress = |state: crate::updater::UpdateState| {
            let text = match state.phase {
                crate::updater::Phase::Preparing => "Préparation de la mise à jour…".to_string(),
                crate::updater::Phase::Downloading(p) => format!("Téléchargement de la mise à jour… {:.0}%", p.fraction() * 100.0),
                crate::updater::Phase::Installing => "Installation de la mise à jour…".to_string(),
            };
            let _ = tx.send(Event::Progress(crate::events::Status::new(crate::events::Step::Done, text)));
        };
        match crate::updater::install_update(&release, &progress) {
            Ok(path) => {
                if crate::updater::relaunch(&path, &[]).is_ok() { std::process::exit(0); }
                crate::telemetry::report_error("update_relaunch", "relaunch failed");
                let _ = tx.send(Event::JobFinished(Err("La mise à jour est installée, mais le launcher n'a pas pu redémarrer.".into())));
            }
            Err(error) => { let _ = tx.send(Event::JobFinished(Err(crate::telemetry::fail("update")(error)))); }
        }
    });
}

fn return_to_electron(tx: Sender<Event>) {
    thread::spawn(move || {
        let result = (|| -> Result<(), String> {
            let repo = &config::get().update_repo;
            let url = format!("{}/repos/{repo}/releases?per_page=30", config::github_api());
            let releases: Vec<crate::updater::Release> = crate::http::get_json(&url).map_err(|e| e.to_string())?;
            let (binary_name, checksum_name) = if cfg!(windows) { ("ATM-Electron-Setup.exe", "ATM-Electron-Setup.exe.sha256") }
                else if cfg!(target_os = "linux") { ("ATM-Electron.AppImage", "ATM-Electron.AppImage.sha256") }
                else { return Err("Le retour à Electron est uniquement pris en charge sous Windows et Linux.".into()); };
            let (binary, checksum) = find_electron_assets(&releases, binary_name, checksum_name).ok_or("Aucun installateur Electron signé par SHA-256 n'est disponible dans les releases.")?;
            let dir = crate::paths::user_data().join("rust-migration");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let target = dir.join(binary_name);
            let progress = |p: crate::progress::Progress| { let _ = tx.send(Event::Progress(crate::events::Status::download(crate::events::Step::Done, "Téléchargement d’Electron…", &p))); };
            crate::updater::download_verified(&binary, &checksum, &target, &progress).map_err(|e| e.to_string())?;
            let mut change = serde_json::Map::new(); change.insert("stayOnElectron".into(), serde_json::Value::Bool(true));
            crate::settings::save(&change).map_err(|e| e.to_string())?;
            #[cfg(windows)]
            {
                let mut command = std::process::Command::new(&target);
                command.args(["/S", "--force-run"]);
                crate::minecraft::hide_console(&mut command);
                command.spawn().map_err(|e| e.to_string())?;
            }
            #[cfg(target_os = "linux")]
            {
                let running = crate::updater::current_target().map_err(|e| e.to_string())?;
                let name = running.file_name().ok_or("Nom du launcher introuvable.")?.to_string_lossy();
                let backup = running.with_file_name(format!("{name}.rust-old"));
                let replacement = running.with_file_name(format!("{name}.electron-new"));
                std::fs::copy(&target, &replacement).map_err(|e| e.to_string())?;
                std::fs::copy(&running, &backup).map_err(|e| e.to_string())?;
                crate::updater::swap_unix(&running, &replacement).map_err(|e| e.to_string())?;
                let mut command = std::process::Command::new(&running);
                command.env("APPIMAGE", &running);
                crate::minecraft::hide_console(&mut command);
                if let Err(error) = command.spawn() {
                    let restore = running.with_file_name(format!("{name}.rust-restore"));
                    if std::fs::copy(&backup, &restore).is_ok() { let _ = crate::updater::swap_unix(&running, &restore); }
                    return Err(error.to_string());
                }
            }
            std::process::exit(0);
        })();
        if let Err(error) = result { let _ = tx.send(Event::JobFinished(Err(error))); }
    });
}

fn find_electron_assets(releases: &[crate::updater::Release], binary_name: &str, checksum_name: &str) -> Option<(crate::updater::Asset, crate::updater::Asset)> {
    releases.iter().filter(|release| !release.draft).find_map(|release| {
        let binary = release.assets.iter().find(|asset| asset.name == binary_name)?.clone();
        let checksum = release.assets.iter().find(|asset| asset.name == checksum_name)?.clone();
        Some((binary, checksum))
    })
}

#[cfg(test)]
mod reverse_bridge_tests {
    use super::*;

    #[test]
    fn requires_the_matching_checksum_and_skips_drafts() {
        let release = |draft, assets: &[&str]| crate::updater::Release {
            draft,
            assets: assets.iter().map(|name| crate::updater::Asset { name: (*name).into(), ..Default::default() }).collect(),
            ..Default::default()
        };
        let releases = [
            release(false, &["ATM-Electron-Setup.exe"]),
            release(true, &["ATM-Electron-Setup.exe", "ATM-Electron-Setup.exe.sha256"]),
            release(false, &["ATM-Electron-Setup.exe", "ATM-Electron-Setup.exe.sha256"]),
        ];
        let (binary, checksum) = find_electron_assets(&releases, "ATM-Electron-Setup.exe", "ATM-Electron-Setup.exe.sha256").expect("complete release assets");
        assert_eq!(binary.name, "ATM-Electron-Setup.exe");
        assert_eq!(checksum.name, "ATM-Electron-Setup.exe.sha256");
        assert!(find_electron_assets(&releases[..1], "ATM-Electron-Setup.exe", "ATM-Electron-Setup.exe.sha256").is_none());
    }
}

fn polling_loop(tx: Sender<Event>) {
    let mut next_manifest = std::time::Instant::now();
    let mut next_server = std::time::Instant::now();
    let mut manifest: Option<ServerManifest> = None;
    let mut last_online: Option<ServerStatus> = None;
    let mut failures = 0u8;
    let mut next_update: Option<std::time::Instant> = None;
    let mut update_interval = Duration::from_secs(5 * 60);
    loop {
        let now = std::time::Instant::now();
        if now >= next_manifest {
            next_manifest = now + Duration::from_secs(15);
            match sync::fetch_manifest(&config::get().server_url) {
                Ok(found) => {
                    crate::api::gallery_clean(&found.gallery_files());
                    for file in found.gallery_files() {
                        let _ = crate::api::gallery_image(&config::get().server_url, &file);
                    }
                    manifest = Some(found.clone());
                    if tx.send(Event::Manifest(Ok(found))).is_err() { return; }
                }
                Err(error) => if tx.send(Event::Manifest(Err(error.to_string()))).is_err() { return; },
            }
        }
        if now >= next_server {
            next_server = now + Duration::from_secs(10);
            if let Some(server) = manifest.as_ref().and_then(ServerManifest::game_server) {
                let mut answer = status::ping_server(&server.host, server.port_or_default(), &PingOptions {
                    minecraft_version: manifest.as_ref().and_then(ServerManifest::minecraft_version).map(str::to_owned),
                    ..Default::default()
                });
                if answer.online { failures = 0; last_online = Some(answer.clone()); }
                else if failures == 0 { failures = 1; if let Some(previous) = &last_online { answer = previous.clone(); } }
                else { failures = failures.saturating_add(1); }
                if tx.send(Event::ServerStatus(answer)).is_err() { return; }
            }
        }
        if next_update.is_none_or(|deadline| now >= deadline) {
            next_update = Some(now + update_interval);
            update_interval = Duration::from_secs(8 * 60);
            let update_tx = tx.clone();
            thread::spawn(move || {
                let release = crate::updater::startup_check().ok().and_then(|check| check.beta_offer.or(check.official));
                let _ = update_tx.send(Event::UpdateAvailable(release));
            });
        }
        thread::sleep(Duration::from_millis(250));
    }
}

impl State {
    pub fn apply(&mut self, event: Event) {
        match event {
            Event::Manifest(Ok(value)) => { self.manifest = Some(value); self.last_error = None; }
            Event::Manifest(Err(error)) => self.last_error = Some(error),
            Event::ServerStatus(value) => self.server_status = Some(value),
            Event::UpdateAvailable(value) => self.update = value,
            Event::BetaChecked(_) => {},
            Event::PhotoSubmitted(_) | Event::LoggedIn(_) | Event::Photo(..) | Event::GameStarted(_) | Event::Progress(_) | Event::JobFinished(_) | Event::GameClosed(_) => {}
        }
    }
}

fn prepare_and_launch(tx: &Sender<Event>, solo: bool) -> Result<(), String> {
    use crate::events::{Status, Step};
    let report = |status| { let _ = tx.send(Event::Progress(status)); };
    let prep_started = std::time::Instant::now();
    let base = &config::get().server_url;
    let pack = sync::fetch_manifest(base).map_err(crate::telemetry::fail("manifest"))?;
    if let Some(maintenance) = pack.active_maintenance() {
        return Err(if maintenance.message.is_empty() { "Le serveur est en maintenance.".into() } else { maintenance.message.clone() });
    }
    let published = pack.modpack.as_ref().ok_or("Le modpack n'est pas encore publié. Reviens un peu plus tard!")?;
    let manifest_url = published.manifest_url.as_deref().ok_or("Le modpack n'est pas encore publié. Reviens un peu plus tard!")?;
    let game_dir = crate::paths::instance_dir(pack.season.as_deref());
    std::fs::create_dir_all(&game_dir).map_err(crate::telemetry::fail("game_dir"))?;
    report(Status::new(Step::Modpack, "Lecture du modpack…"));
    let mp = crate::modpack::fetch_modpack_manifest(manifest_url).map_err(crate::telemetry::fail("modpack_manifest"))?;
    crate::control::checkpoint().map_err(|e| e.to_string())?;
    let minecraft_version = mp.minecraft.as_deref().or(published.minecraft.as_deref()).ok_or("Version Minecraft absente du modpack.")?;
    let neoforge_version = mp.neoforge.as_deref().or(published.neoforge.as_deref()).ok_or("Version NeoForge absente du modpack.")?;
    let version_id = crate::minecraft::install_neoforge(&crate::paths::root(), minecraft_version, neoforge_version, &report).map_err(crate::telemetry::fail("neoforge"))?;
    let installed = crate::minecraft::install(&crate::paths::root(), &version_id, &report).map_err(crate::telemetry::fail("minecraft"))?;
    crate::modpack::sync_modpack(&game_dir, &mp, &report).map_err(crate::telemetry::fail("modpack_sync"))?;
    sync::sync(&game_dir, base, &pack, &report).map_err(crate::telemetry::fail("server_sync"))?;
    crate::control::checkpoint().map_err(|e| e.to_string())?;

    report(Status::new(Step::Launch, "Connexion au compte…"));
    crate::account::load().ok_or("Connecte-toi avec ton compte Microsoft.")?;
    let account = crate::auth::refresh(&config::get().azure_client_id).map_err(crate::telemetry::fail("auth"))?;
    let player = crate::presence::Player { name: account.name.clone(), uuid: account.uuid.clone(), access_token: account.access_token.clone(), login_at: account.login_at.unwrap_or(0) };
    if crate::presence::logged_out(base, &player) { return Err(crate::api::LOGGED_OUT_MESSAGE.into()); }
    crate::presence::report(base, &player, "play", config::VERSION);
    let settings = crate::settings::load();
    let ram_mb = settings.get("ramMb").and_then(serde_json::Value::as_u64).unwrap_or(6144).clamp(1024, u32::MAX as u64) as u32;
    let server = if pack.auto_connect && !solo { pack.game_server().map(|s| crate::minecraft::Server { host: s.host.clone(), port: s.port }) } else { None };
    report(Status::new(Step::Launch, "Lancement du jeu (le premier démarrage de NeoForge peut prendre quelques minutes)…"));
    let mut game = crate::minecraft::launch(&crate::paths::root(), &installed, &crate::minecraft::LaunchOptions {
        account: crate::minecraft::Account { name: account.name, uuid: account.uuid, access_token: account.access_token },
        ram_mb, server, game_dir: Some(game_dir),
    }).map_err(crate::telemetry::fail("launch"))?;
    let hide = crate::settings::load().get("hideOnLaunch").and_then(serde_json::Value::as_bool).unwrap_or(false);
    let _ = tx.send(Event::GameStarted(hide));
    let prep_ms = prep_started.elapsed().as_millis().min(u64::MAX as u128) as u64;
    crate::telemetry::send(crate::telemetry::Event::Launch { prep_ms: Some(prep_ms), solo: Some(solo) });
    let watcher = crate::gamestats::Watcher::start(
        &player.name,
        pack.game_server().map(|server| server.host.as_str()),
        Box::new({ let player = player.clone(); let base = base.clone(); move |report| crate::presence::report_stats(&base, &player, &report) }),
        Some(Box::new({ let base = base.clone(); move || crate::presence::keep_awake(&base) })),
    );
    let result = loop {
        match game.lines.recv_timeout(Duration::from_millis(500)) {
            Ok(line) => watcher.data(line.as_bytes()),
            Err(mpsc::RecvTimeoutError::Timeout | mpsc::RecvTimeoutError::Disconnected) => {}
        }
        if let Some(status) = game.child.try_wait().map_err(|e| e.to_string())? { break status; }
    };
    watcher.exit();
    let error = if result.success() { None } else { Some(format!("Le jeu s'est arrêté avec une erreur (code {}). Voir logs/launcher-latest.log", result.code().map_or_else(|| "inconnu".into(), |n| n.to_string()))) };
    if let Some(error) = &error { crate::telemetry::report_error("game_exit", error); }
    let _ = tx.send(Event::GameClosed(error.clone()));
    if let Some(error) = error { Err(error) } else { Ok(()) }
}
