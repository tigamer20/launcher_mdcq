//! Shared launcher state and the polling worker consumed by the egui interface.
use crate::{config, pack::ServerManifest, status::{self, PingOptions, ServerStatus}, sync};
use eframe::egui;
use std::{sync::mpsc::{self, Receiver, Sender}, thread, time::Duration};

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
    photo: Option<(String, egui::TextureHandle)>,
    beta_key: String,
    discord: crate::discord::Discord,
    in_game: bool,
    intro: Option<Intro>,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab { Home, News, Photos, Me }
#[derive(Clone, Copy)]
enum Intro { Rebirth, Tutorial(u8) }

impl LauncherApp {
    pub fn new() -> Self {
        let (events, sender) = start_worker();
        let settings = crate::settings::load();
        let beta_key = settings.get("beta").and_then(|v| v.get("key")).and_then(serde_json::Value::as_str).unwrap_or("").to_string();
        let discord = crate::discord::Discord::start();
        discord.set_enabled(settings.get("discordStatus").and_then(serde_json::Value::as_bool).unwrap_or(true));
        if crate::account::load().is_some() {
            thread::spawn(|| {
                if let Ok(account) = crate::auth::refresh(&config::get().azure_client_id) {
                    let player = crate::presence::Player { name: account.name, uuid: account.uuid, access_token: account.access_token, login_at: account.login_at.unwrap_or(0) };
                    crate::presence::report(&config::get().server_url, &player, "open", config::VERSION);
                }
            });
        }
        let intro = if settings.get("rebirthPending").and_then(serde_json::Value::as_bool).unwrap_or(false) { Some(Intro::Rebirth) }
            else if !settings.get("tutorialDone").and_then(serde_json::Value::as_bool).unwrap_or(false) { Some(Intro::Tutorial(0)) } else { None };
        Self { state: State::default(), events, sender, tab: Tab::Home, settings, photo: None, beta_key, discord, in_game: false, intro }
    }

    fn play(&mut self) {
        if self.state.busy { return; }
        self.state.busy = true;
        self.state.last_error = None;
        crate::control::begin();
        let tx = self.sender.clone();
        thread::spawn(move || {
            let result = prepare_and_launch(&tx);
            crate::control::end();
            if let Err(error) = result { let _ = tx.send(Event::JobFinished(Err(error))); }
        });
    }

    fn install(&mut self) {
        if self.state.busy { return; }
        self.state.busy = true;
        let tx = self.sender.clone();
        crate::control::begin();
        thread::spawn(move || {
            let result = prepare_only(&tx);
            crate::control::end();
            let _ = tx.send(Event::JobFinished(result));
        });
    }

}

impl eframe::App for LauncherApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::GameStarted(hide) => { self.in_game = true; ui.ctx().send_viewport_cmd(if hide { egui::ViewportCommand::Visible(false) } else { egui::ViewportCommand::Minimized(true) }); }
                Event::Progress(status) => self.state.progress = Some(status),
                Event::JobFinished(result) => {
                    self.state.busy = false;
                    match result { Ok(()) => self.state.progress = Some(crate::events::Status::new(crate::events::Step::Done, "Installation terminée!")), Err(error) => self.state.last_error = Some(error) }
                }
                Event::GameClosed(error) => { self.in_game = false; self.state.busy = false; self.state.last_error = error; ui.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(true)); ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(false)); }
                Event::UpdateAvailable(value) => self.state.update = value,
                Event::BetaChecked(Ok(true)) => {
                    let mut beta = serde_json::Map::new();
                    beta.insert("enabled".into(), serde_json::Value::Bool(true));
                    beta.insert("key".into(), serde_json::Value::String(self.beta_key.clone()));
                    let mut changes = serde_json::Map::new();
                    changes.insert("beta".into(), serde_json::Value::Object(beta));
                    self.state.beta_message = Some(if crate::settings::save(&changes).is_ok() { "Clé valide. Le programme bêta est activé.".into() } else { "Impossible d'enregistrer les paramètres.".into() });
                }
                Event::BetaChecked(Ok(false)) => self.state.beta_message = Some("Cette clé bêta n'est pas valide.".into()),
                Event::BetaChecked(Err(error)) => self.state.beta_message = Some(error),
                Event::PhotoSubmitted(Ok(())) => self.state.photo_message = Some("Photo envoyée pour approbation.".into()),
                Event::PhotoSubmitted(Err(error)) => self.state.photo_message = Some(error),
                other => self.state.apply(other),
            }
        }
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::D)) {
            let enabled = !self.settings.get("devTab").and_then(serde_json::Value::as_bool).unwrap_or(false);
            save_setting(&mut self.settings, "devTab", serde_json::Value::Bool(enabled));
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
        egui::Frame::new().fill(egui::Color32::from_rgb(11, 12, 15)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("ATM Launcher {}", config::VERSION)).color(egui::Color32::GRAY));
                let drag_width = (ui.available_width() - 120.0).max(0.0);
                if ui.allocate_response(egui::vec2(drag_width, 24.0), egui::Sense::drag()).dragged() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag); }
                if ui.button("—").clicked() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true)); }
                if ui.button("□").clicked() { let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false)); ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized)); }
                if ui.button("×").clicked() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close); }
            });
            ui.horizontal(|ui| {
                for (tab, label) in [(Tab::Home, "Accueil"), (Tab::News, "Nouvelles"), (Tab::Photos, "Photos"), (Tab::Me, "Moi")] {
                    if ui.selectable_label(self.tab == tab, label).clicked() { self.tab = tab; }
                }
            });
            ui.separator();
            ui.vertical_centered(|ui| {
                ui.add_space(55.0);
                ui.heading(egui::RichText::new("All the Mod").size(42.0).color(egui::Color32::WHITE));
                ui.label(egui::RichText::new("SAISON 3 · HIVER").color(egui::Color32::from_rgb(61, 220, 132)));
                ui.add_space(24.0);
                match self.tab {
                Tab::Home => match &self.state.manifest {
                    Some(pack) => {
                        ui.label(egui::RichText::new(pack.season_name()).size(19.0));
                        if let Some(live) = pack.active_live() { ui.label(format!("En direct · {}", live.message)); }
                        if let Some(maintenance) = pack.active_maintenance() { ui.label(format!("Maintenance · {}", maintenance.message)); }
                        let files = pack.gallery_files();
                        let index = if files.is_empty() { 0 } else { ((ctx.input(|i| i.time) / 8.0) as usize) % files.len() };
                        if let Some(file) = files.get(index) {
                            if self.photo.as_ref().is_none_or(|(name, _)| name != file) {
                                if let Some(bytes) = crate::api::gallery_image(&config::get().server_url, file) {
                                    if let Ok(decoded) = image::load_from_memory(&bytes) {
                                        let rgba = decoded.to_rgba8(); let size = [rgba.width() as usize, rgba.height() as usize];
                                        let image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                                        self.photo = Some((file.clone(), ui.ctx().load_texture(file, image, egui::TextureOptions::LINEAR)));
                                    }
                                }
                            }
                        }
                        if let Some((_, texture)) = &self.photo { ui.add(egui::Image::new(texture).max_size(egui::vec2(760.0, 330.0))); }
                    }
                    None => { ui.label("Connexion au serveur…"); }
                },
                Tab::News => {
                    ui.heading("Nouvelles");
                    if let Some(pack) = &self.state.manifest { for item in &pack.news {
                        ui.label(egui::RichText::new(&item.title).strong()); ui.label(&item.body);
                        if let Some(url) = item.url.as_deref() { if ui.link("Lire la suite").clicked() { let _ = crate::auth::open_url(url); } }
                        ui.add_space(10.0);
                    } }
                },
                Tab::Photos => {
                    ui.heading("Photos de la communauté");
                    if let Some(pack) = &self.state.manifest {
                        let files = pack.gallery_files();
                        ui.label(format!("{} photos disponibles", files.len()));
                        let index = if files.is_empty() { 0 } else { ((ctx.input(|i| i.time) / 8.0) as usize) % files.len() };
                        if let Some(file) = files.get(index) {
                            if self.photo.as_ref().is_none_or(|(name, _)| name != file) {
                                if let Some(bytes) = crate::api::gallery_image(&config::get().server_url, file) {
                                    if let Ok(decoded) = image::load_from_memory(&bytes) {
                                        let rgba = decoded.to_rgba8();
                                        let size = [rgba.width() as usize, rgba.height() as usize];
                                        let image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                                        self.photo = Some((file.clone(), ui.ctx().load_texture(file, image, egui::TextureOptions::LINEAR)));
                                    }
                                }
                            }
                        }
                        if let Some((_, texture)) = &self.photo { ui.add(egui::Image::new(texture).max_size(egui::vec2(700.0, 360.0))); }
                    }
                    #[cfg(windows)]
                    if ui.button("Proposer une photo").clicked() {
                        if let Some(path) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "webp"]).pick_file() { submit_photo(path, self.sender.clone()); }
                    }
                    #[cfg(not(windows))]
                    ui.label("Pour proposer une photo, dépose son fichier ici.");
                    if let Some(message) = &self.state.photo_message { ui.label(message); }
                },
                Tab::Me => {
                    ui.heading("Paramètres");
                    let max = (crate::settings::total_memory() / 1024 / 1024).max(4096) as u32;
                    let mut ram = self.settings.get("ramMb").and_then(serde_json::Value::as_u64).unwrap_or(6144).min(u32::MAX as u64) as u32;
                    if ui.add(egui::Slider::new(&mut ram, 2048..=max).text("Mémoire Java (Mo)")).changed() { save_setting(&mut self.settings, "ramMb", serde_json::json!(ram)); }
                    let mut hide = self.settings.get("hideOnLaunch").and_then(serde_json::Value::as_bool).unwrap_or(false);
                    if ui.checkbox(&mut hide, "Masquer le launcher au démarrage du jeu").changed() { save_setting(&mut self.settings, "hideOnLaunch", serde_json::json!(hide)); }
                    let mut discord = self.settings.get("discordStatus").and_then(serde_json::Value::as_bool).unwrap_or(true);
                    if ui.checkbox(&mut discord, "Statut Discord").changed() { save_setting(&mut self.settings, "discordStatus", serde_json::json!(discord)); self.discord.set_enabled(discord); }
                    if ui.button("Revoir le tutoriel").clicked() { self.intro = Some(Intro::Tutorial(0)); }
                    ui.horizontal(|ui| {
                        ui.label("Clé bêta");
                        ui.text_edit_singleline(&mut self.beta_key);
                        if ui.button("Vérifier").clicked() {
                            let key = self.beta_key.clone(); let tx = self.sender.clone();
                            thread::spawn(move || { let result = crate::updater::check_beta_key(&key).map_err(|e| e.to_string()); let _ = tx.send(Event::BetaChecked(result)); });
                        }
                    });
                    if let Some(message) = &self.state.beta_message { ui.label(message); }
                    if ui.button("Quitter le programme bêta").clicked() { let _ = crate::updater::leave_beta(); }
                    if ui.button("Ouvrir le dossier de la saison").clicked() {
                        if let Some(pack) = &self.state.manifest { open_folder(&crate::paths::instance_dir(pack.season.as_deref())); }
                    }
                    if self.settings.get("devTab").and_then(serde_json::Value::as_bool).unwrap_or(false) {
                        ui.separator(); ui.heading("Développeur");
                        if ui.button("Rejouer l’animation de renaissance").clicked() { self.intro = Some(Intro::Rebirth); }
                        if ui.button("Rejouer le tutoriel").clicked() { self.intro = Some(Intro::Tutorial(0)); }
                        if ui.button("Vérifier les mises à jour").clicked() {
                            let tx = self.sender.clone();
                            thread::spawn(move || { let release = crate::updater::startup_check().ok().and_then(|check| check.beta_offer.or(check.official)); let _ = tx.send(Event::UpdateAvailable(release)); });
                        }
                        if ui.button("Supprimer les fichiers du modpack").clicked() {
                            if let Some(pack) = &self.state.manifest { let _ = crate::modpack::delete_modpack(&crate::paths::instance_dir(pack.season.as_deref()), true); }
                        }
                        if ui.button("Quitter le launcher Rust").clicked() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close); }
                    }
                    if let Some(account) = crate::account::load() { ui.label(format!("Connecté comme {}", account.name)); if ui.button("Se déconnecter").clicked() { crate::account::logout(); } }
                    if let Some(error) = &self.state.last_error { ui.label(egui::RichText::new(error).color(egui::Color32::LIGHT_RED)); }
                    if let Some(progress) = &self.state.progress { ui.label(&progress.text); }
                }
                }
                if let Some(release) = self.state.update.clone() {
                    if ui.button(format!("Installer la mise à jour {}", crate::updater::version_of(&release))).clicked() { install_update(release, self.sender.clone()); }
                }
                if let Some(error) = &self.state.last_error { ui.label(egui::RichText::new(error).color(egui::Color32::LIGHT_RED)); }
                ui.add_space(26.0);
                if let Some(status) = &self.state.server_status {
                    if status.online {
                        let count = status.players.as_ref().map(|p| p.online).unwrap_or_default();
                        ui.label(format!("● En ligne · {count} joueurs"));
                    } else { ui.label("Serveur hors ligne"); }
                }
                ui.add_space(28.0);
                let account = crate::account::load();
                if self.tab == Tab::Home { if let Some(account) = account {
                    ui.label(format!("Connecté comme {}", account.name));
                    if ui.add_enabled(!self.state.busy, egui::Button::new(if self.state.busy { "PRÉPARATION…" } else { "JOUER" })).clicked() { self.play(); }
                    if ui.button("Se déconnecter").clicked() { crate::account::logout(); }
                    if let Some(progress) = &self.state.progress { ui.label(&progress.text); }
                } else if ui.button("Se connecter avec Microsoft").clicked() {
                    std::thread::spawn(|| {
                        let cancel = std::sync::atomic::AtomicBool::new(false);
                        let _ = crate::auth::login(&crate::config::get().azure_client_id, &cancel);
                    });
                }
                if !self.state.busy && ui.button("Installer le modpack").clicked() { self.install(); }
                if self.state.busy {
                    ui.horizontal(|ui| {
                        if ui.button("Pause").clicked() { crate::control::pause(); }
                        if ui.button("Reprendre").clicked() { crate::control::resume(); }
                        if ui.button("Annuler").clicked() { crate::control::cancel(); }
                    });
                    if let Some(progress) = &self.state.progress { ui.label(&progress.text); }
                }
                }
            });
        });
        if self.settings.get("winter").and_then(|v| v.get("effects")).and_then(|v| v.get("snow")).and_then(serde_json::Value::as_bool).unwrap_or(true) {
            let rect = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("snow")));
            let time = ctx.input(|i| i.time) as f32;
            for i in 0..72 { let seed = i as f32; let speed = 18.0 + (seed * 19.31).sin().abs() * 42.0;
                let x = rect.left() + ((seed * 67.7 + (time * (0.25 + seed * 0.001)).sin() * 14.0).rem_euclid(rect.width().max(1.0)));
                let y = rect.top() + ((seed * 43.9 + time * speed).rem_euclid(rect.height().max(1.0)));
                painter.circle_filled(egui::pos2(x, y), 1.0 + (seed * 7.3).sin().abs() * 2.0, egui::Color32::from_white_alpha(125));
            }
        }
        if let Some(intro) = self.intro {
            egui::Window::new("ATM · Bienvenue").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(&ctx, |ui| {
                match intro {
                    Intro::Rebirth => { ui.heading("La renaissance d’All the Mod"); ui.label("Un nouveau launcher, une nouvelle aventure. Ton compte et tes mondes restent avec toi."); }
                    Intro::Tutorial(step) => { let (title, body) = match step { 0 => ("Jouer", "Installe le modpack puis lance la partie depuis Accueil."), 1 => ("Nouvelles", "Suis les annonces et activités du serveur."), 2 => ("Photos", "Retrouve les images de la communauté."), _ => ("Moi", "Gère ton compte et les paramètres du launcher.") }; ui.heading(title); ui.label(body); }
                }
                ui.horizontal(|ui| {
                    if ui.button("Passer").clicked() { self.finish_intro(); }
                    if ui.button(if matches!(intro, Intro::Rebirth) { "Continuer" } else { "Suivant" }).clicked() {
                        self.intro = match intro { Intro::Rebirth => Some(Intro::Tutorial(0)), Intro::Tutorial(i) if i < 3 => Some(Intro::Tutorial(i + 1)), Intro::Tutorial(_) => None };
                        if self.intro.is_none() { self.finish_intro(); }
                    }
                });
            });
        }
        if self.tab == Tab::Photos {
            if let Some(path) = ctx.input(|i| i.raw.dropped_files.iter().find_map(|file| Some(file.path().to_path_buf()))) { submit_photo(path, self.sender.clone()); }
        }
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
    let pack = sync::fetch_manifest(base).map_err(|e| e.to_string())?;
    if let Some(maintenance) = pack.active_maintenance() {
        return Err(if maintenance.message.is_empty() { "Le serveur est en maintenance.".into() } else { maintenance.message.clone() });
    }
    let published = pack.modpack.as_ref().ok_or("Le modpack n'est pas encore publié. Reviens un peu plus tard!")?;
    let url = published.manifest_url.as_deref().ok_or("Le modpack n'est pas encore publié. Reviens un peu plus tard!")?;
    let game_dir = crate::paths::instance_dir(pack.season.as_deref());
    std::fs::create_dir_all(&game_dir).map_err(|e| e.to_string())?;
    report(Status::new(Step::Modpack, "Lecture du modpack…"));
    let mp = crate::modpack::fetch_modpack_manifest(url).map_err(|e| e.to_string())?;
    let mc = mp.minecraft.as_deref().or(published.minecraft.as_deref()).ok_or("Version Minecraft absente du modpack.")?;
    let neo = mp.neoforge.as_deref().or(published.neoforge.as_deref()).ok_or("Version NeoForge absente du modpack.")?;
    let version = crate::minecraft::install_neoforge(&crate::paths::root(), mc, neo, &report).map_err(|e| e.to_string())?;
    crate::minecraft::install(&crate::paths::root(), &version, &report).map_err(|e| e.to_string())?;
    crate::modpack::sync_modpack(&game_dir, &mp, &report).map_err(|e| e.to_string())?;
    sync::sync(&game_dir, base, &pack, &report).map_err(|e| e.to_string())?;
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
                let _ = tx.send(Event::JobFinished(Err("La mise à jour est installée, mais le launcher n'a pas pu redémarrer.".into())));
            }
            Err(error) => { let _ = tx.send(Event::JobFinished(Err(error.to_string()))); }
        }
    });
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
            Event::PhotoSubmitted(_) | Event::GameStarted(_) | Event::Progress(_) | Event::JobFinished(_) | Event::GameClosed(_) => {}
        }
    }
}

fn prepare_and_launch(tx: &Sender<Event>) -> Result<(), String> {
    use crate::events::{Status, Step};
    let report = |status| { let _ = tx.send(Event::Progress(status)); };
    let base = &config::get().server_url;
    let pack = sync::fetch_manifest(base).map_err(|e| e.to_string())?;
    if let Some(maintenance) = pack.active_maintenance() {
        return Err(if maintenance.message.is_empty() { "Le serveur est en maintenance.".into() } else { maintenance.message.clone() });
    }
    let published = pack.modpack.as_ref().ok_or("Le modpack n'est pas encore publié. Reviens un peu plus tard!")?;
    let manifest_url = published.manifest_url.as_deref().ok_or("Le modpack n'est pas encore publié. Reviens un peu plus tard!")?;
    let game_dir = crate::paths::instance_dir(pack.season.as_deref());
    std::fs::create_dir_all(&game_dir).map_err(|e| e.to_string())?;
    report(Status::new(Step::Modpack, "Lecture du modpack…"));
    let mp = crate::modpack::fetch_modpack_manifest(manifest_url).map_err(|e| e.to_string())?;
    crate::control::checkpoint().map_err(|e| e.to_string())?;
    let minecraft_version = mp.minecraft.as_deref().or(published.minecraft.as_deref()).ok_or("Version Minecraft absente du modpack.")?;
    let neoforge_version = mp.neoforge.as_deref().or(published.neoforge.as_deref()).ok_or("Version NeoForge absente du modpack.")?;
    let version_id = crate::minecraft::install_neoforge(&crate::paths::root(), minecraft_version, neoforge_version, &report).map_err(|e| e.to_string())?;
    let installed = crate::minecraft::install(&crate::paths::root(), &version_id, &report).map_err(|e| e.to_string())?;
    crate::modpack::sync_modpack(&game_dir, &mp, &report).map_err(|e| e.to_string())?;
    sync::sync(&game_dir, base, &pack, &report).map_err(|e| e.to_string())?;
    crate::control::checkpoint().map_err(|e| e.to_string())?;

    report(Status::new(Step::Launch, "Connexion au compte…"));
    crate::account::load().ok_or("Connecte-toi avec ton compte Microsoft.")?;
    let account = crate::auth::refresh(&config::get().azure_client_id).map_err(|e| e.to_string())?;
    let player = crate::presence::Player { name: account.name.clone(), uuid: account.uuid.clone(), access_token: account.access_token.clone(), login_at: account.login_at.unwrap_or(0) };
    if crate::presence::logged_out(base, &player) { return Err(crate::api::LOGGED_OUT_MESSAGE.into()); }
    crate::presence::report(base, &player, "play", config::VERSION);
    let settings = crate::settings::load();
    let ram_mb = settings.get("ramMb").and_then(serde_json::Value::as_u64).unwrap_or(6144).clamp(1024, u32::MAX as u64) as u32;
    let server = if pack.auto_connect { pack.game_server().map(|s| crate::minecraft::Server { host: s.host.clone(), port: s.port }) } else { None };
    report(Status::new(Step::Launch, "Lancement du jeu (le premier démarrage de NeoForge peut prendre quelques minutes)…"));
    let mut game = crate::minecraft::launch(&crate::paths::root(), &installed, &crate::minecraft::LaunchOptions {
        account: crate::minecraft::Account { name: account.name, uuid: account.uuid, access_token: account.access_token },
        ram_mb, server, game_dir: Some(game_dir),
    }).map_err(|e| e.to_string())?;
    let hide = crate::settings::load().get("hideOnLaunch").and_then(serde_json::Value::as_bool).unwrap_or(false);
    let _ = tx.send(Event::GameStarted(hide));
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
    let _ = tx.send(Event::GameClosed(error.clone()));
    if let Some(error) = error { Err(error) } else { Ok(()) }
}
