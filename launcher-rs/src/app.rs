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
    rebirth_started: Option<f64>,
    rebirth_frames: Vec<egui::TextureHandle>,
    snow: SnowField,
}

/// Time (s) at which the rebirth animation reaches its final title card.
const REBIRTH_END_CARD: f64 = 10.0;

#[derive(Clone, Copy, PartialEq)]
enum Tab { Home, News, Photos, Me }
#[derive(Clone, Copy)]
enum Intro { Rebirth, Tutorial(u8) }

#[derive(Clone, Copy)]
struct Flake { x: f32, y: f32, vx: f32, vy: f32, radius: f32, phase: f32, gold: bool }

#[derive(Default)]
struct SnowField { flakes: Vec<Flake>, pile: Vec<f32>, rng: u32, last: Option<f64>, size: egui::Vec2 }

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
        Self { state: State::default(), events, sender, tab: Tab::Home, settings, photo: None, beta_key, discord, in_game: false, intro, rebirth_started: None, rebirth_frames: Vec::new(), snow: SnowField::default() }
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
        if self.tab == Tab::Home {
            if let Some(pack) = &self.state.manifest {
                let files = pack.gallery_files();
                if !files.is_empty() {
                    let index = ((ctx.input(|i| i.time) / 8.0) as usize) % files.len();
                    let file = &files[index];
                    if self.photo.as_ref().is_none_or(|(name, _)| name != file) {
                        if let Some(bytes) = crate::api::gallery_image(&config::get().server_url, file) {
                            if let Ok(decoded) = image::load_from_memory(&bytes) {
                                let rgba = decoded.to_rgba8(); let size = [rgba.width() as usize, rgba.height() as usize];
                                let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                                self.photo = Some((file.clone(), ctx.load_texture(file, color, egui::TextureOptions::LINEAR)));
                            }
                        }
                    }
                }
            }
        }
        egui::Frame::new().fill(egui::Color32::from_rgb(11, 12, 15)).show(ui, |ui| {
            let background = ui.available_rect_before_wrap();
            if self.tab == Tab::Home {
                if let Some((_, texture)) = &self.photo {
                    ui.painter().image(texture.id(), background, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    for line in 0..16 { let y = background.bottom() - 230.0 + line as f32 * 15.0; let alpha = (line as u8).saturating_mul(14); ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(background.left(), y), egui::pos2(background.right(), y + 16.0)), 0.0, egui::Color32::from_black_alpha(alpha)); }
                }
            }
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
                    let mut snow = self.settings.get("winter").and_then(|v| v.get("effects")).and_then(|v| v.get("snow")).and_then(serde_json::Value::as_bool).unwrap_or(true);
                    if ui.checkbox(&mut snow, "Effet de neige").changed() {
                        save_winter_setting(&mut self.settings, "snow", serde_json::Value::Bool(snow));
                    }
                    let mut amount = self.settings.get("winter").and_then(|v| v.get("amount")).and_then(serde_json::Value::as_u64).unwrap_or(1).min(2) as u32;
                    if ui.add(egui::Slider::new(&mut amount, 0..=2).text("Quantité de neige")).changed() { save_winter_setting(&mut self.settings, "amount", serde_json::json!(amount)); }
                    for (key, label) in [("physics", "Rebondir contre le curseur"), ("pile", "Accumulation et glissement"), ("wind", "Vent du curseur"), ("aurora", "Aurore boréale"), ("frost", "Givre autour du curseur"), ("gold", "Flocons dorés") ] {
                        let mut value = self.settings.get("winter").and_then(|v| v.get("effects")).and_then(|v| v.get(key)).and_then(serde_json::Value::as_bool).unwrap_or(true);
                        if ui.checkbox(&mut value, label).changed() { save_winter_setting(&mut self.settings, key, serde_json::Value::Bool(value)); }
                    }
                    let gold_count = self.settings.get("winter").and_then(|v| v.get("gold")).and_then(serde_json::Value::as_u64).unwrap_or(0);
                    ui.label(format!("Flocons dorés attrapés : {gold_count}"));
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
                    if ui.button("Quitter le programme bêta").clicked() && crate::updater::leave_beta().is_ok() && crate::updater::relaunch_self().is_ok() { std::process::exit(0); }
                    if ui.button("Ouvrir le dossier de la saison").clicked() {
                        if let Some(pack) = &self.state.manifest { open_folder(&crate::paths::instance_dir(pack.season.as_deref())); }
                    }
                    if self.settings.get("devTab").and_then(serde_json::Value::as_bool).unwrap_or(false) {
                        ui.separator(); ui.heading("Développeur");
                        if ui.button("Rejouer l’animation de renaissance").clicked() { self.intro = Some(Intro::Rebirth); self.rebirth_started = None; }
                        if ui.button("Rejouer le tutoriel").clicked() { self.intro = Some(Intro::Tutorial(0)); }
                        if ui.button("Vérifier les mises à jour").clicked() {
                            let tx = self.sender.clone();
                            thread::spawn(move || { let release = crate::updater::startup_check().ok().and_then(|check| check.beta_offer.or(check.official)); let _ = tx.send(Event::UpdateAvailable(release)); });
                        }
                        if ui.button("Supprimer les fichiers du modpack").clicked() {
                            if let Some(pack) = &self.state.manifest { let _ = crate::modpack::delete_modpack(&crate::paths::instance_dir(pack.season.as_deref()), true); }
                        }
                        if ui.button("Quitter le launcher Rust").clicked() { ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close); }
                        if ui.add_enabled(!self.state.busy, egui::Button::new("Revenir à Electron")).clicked() { self.state.busy = true; return_to_electron(self.sender.clone()); }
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
        self.draw_winter(&ctx);
        if matches!(self.intro, Some(Intro::Rebirth)) {
            if self.rebirth_frames.is_empty() { self.load_rebirth_frames(&ctx); }
            let elapsed = *self.rebirth_started.get_or_insert_with(|| ctx.input(|i| i.time));
            let t = (ctx.input(|i| i.time) - elapsed).max(0.0);
            if !self.rebirth_frames.is_empty() {
                let frame = [0.0, 0.35, 2.0, 3.35, 4.72, 5.75, 6.42, 8.6].iter().rposition(|time| t >= *time).unwrap_or(0).min(self.rebirth_frames.len() - 1);
                let rect = ctx.content_rect();
                egui::Area::new(egui::Id::unique("rebirth-stage")).order(egui::Order::Foreground).fixed_pos(rect.min).show(&ctx, |ui| {
                    ui.set_min_size(rect.size());
                    let image_rect = egui::Rect::from_min_size(ui.min_rect().min, rect.size());
                    ui.painter().image(self.rebirth_frames[frame].id(), image_rect, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    ui.scope_builder(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(egui::pos2(image_rect.left(), image_rect.bottom() - 78.0), egui::vec2(rect.width(), 70.0))), |ui| {
                        ui.vertical_centered(|ui| {
                            // The end card never closes by itself: the player chooses between the tour and "Non merci".
                            if t >= REBIRTH_END_CARD {
                                ui.label(egui::RichText::new("Bienvenue dans le nouveau launcher").size(24.0).strong().color(egui::Color32::WHITE));
                                ui.horizontal(|ui| {
                                    if ui.button("Faire le tour des nouveautés").clicked() { self.intro = Some(Intro::Tutorial(0)); }
                                    if ui.button("Non merci").clicked() { self.finish_intro(); }
                                });
                            } else if ui.button("Passer l’animation").clicked() {
                                self.rebirth_started = Some(ctx.input(|i| i.time) - REBIRTH_END_CARD);
                            }
                        });
                    });
                });
                ctx.request_repaint_after(Duration::from_millis(16));
            }
        } else if let Some(intro) = self.intro {
            egui::Window::new("ATM · Bienvenue").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO).show(&ctx, |ui| {
                match intro {
                    Intro::Rebirth => {}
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
    fn draw_winter(&mut self, ctx: &egui::Context) {
        let winter = self.settings.get("winter").cloned();
        if winter.as_ref().and_then(|v| v.get("style")).and_then(serde_json::Value::as_str) != Some("winter") { return; }
        let effects = winter.as_ref().and_then(|v| v.get("effects"));
        let enabled = |key: &str| effects.and_then(|v| v.get(key)).and_then(serde_json::Value::as_bool).unwrap_or(true);
        let rect = ctx.content_rect();
        let now = ctx.input(|i| i.time);
        let dt = self.snow.last.replace(now).map_or(1.0 / 60.0, |last| (now - last).clamp(0.0, 0.05)) as f32;
        let amount = winter.as_ref().and_then(|v| v.get("amount")).and_then(serde_json::Value::as_u64).unwrap_or(1).min(2) as usize;
        let counts = [70, 200, 380];
        let gold = enabled("gold");
        let snow_on = enabled("snow");
        let cell = 4.0;
        let columns = (rect.width() / cell).ceil().max(1.0) as usize;
        if self.snow.size != rect.size() {
            self.snow.size = rect.size();
            self.snow.pile.resize(columns, 0.0);
            if self.snow.rng == 0 { self.snow.rng = 0x91e1_0da5; }
        }
        let target = if snow_on { counts[amount] } else { 0 };
        while self.snow.flakes.len() < target {
            let x = rect.left() + rand_unit(&mut self.snow.rng) * rect.width();
            let y = rect.top() + rand_unit(&mut self.snow.rng) * rect.height();
            let radius = 1.0 + rand_unit(&mut self.snow.rng) * 2.2;
            let is_gold = gold && rand_unit(&mut self.snow.rng) < 0.012;
            self.snow.flakes.push(Flake { x, y, vx: 0.0, vy: 0.5, radius: if is_gold { 3.0 } else { radius }, phase: rand_unit(&mut self.snow.rng) * std::f32::consts::TAU, gold: is_gold });
        }
        self.snow.flakes.truncate(target);
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let pointer_delta = ctx.input(|i| i.pointer.delta());
        let mut caught_gold = 0u64;
        let mut landed = Vec::new();
        for flake in &mut self.snow.flakes {
            if let Some(mouse) = pointer {
                let dx = flake.x - mouse.x; let dy = flake.y - mouse.y; let distance = (dx * dx + dy * dy).sqrt();
                if flake.gold && distance < 24.0 { caught_gold += 1; flake.y = rect.bottom() + 100.0; continue; }
                if enabled("wind") && !flake.gold && distance < 85.0 {
                    let k = (85.0 - distance) / 85.0;
                    flake.vx += dx / distance.max(1.0) * k * 30.0 * dt + pointer_delta.x * 0.02 * k;
                    flake.vy += dy / distance.max(1.0) * k * 18.0 * dt;
                }
                if enabled("physics") && !flake.gold && distance < 26.0 && distance > 0.01 {
                    let nx = dx / distance; let ny = dy / distance;
                    flake.x = mouse.x + nx * 26.0; flake.y = mouse.y + ny * 26.0;
                    let vn = flake.vx * nx + flake.vy * ny;
                    if vn < 0.0 { flake.vx -= 1.35 * vn * nx; flake.vy -= 1.35 * vn * ny; }
                    flake.vx = (flake.vx + pointer_delta.x * 0.15) * 0.96;
                    flake.vy += pointer_delta.y * 0.15;
                }
            }
            flake.phase += dt * 1.2;
            flake.vx *= 0.96_f32.powf(dt * 60.0);
            flake.vy += (0.45 + flake.radius * 0.12 - flake.vy) * (1.0 - (-2.4 * dt).exp());
            flake.x += flake.vx * dt * 60.0 + flake.phase.sin() * 0.35;
            flake.y += flake.vy * dt * 60.0;
            if flake.y > rect.bottom() - 1.0 && !flake.gold && enabled("pile") {
                let index = ((flake.x - rect.left()) / cell).floor().max(0.0) as usize;
                if let Some(pile) = self.snow.pile.get_mut(index) { *pile = (*pile + flake.radius * 0.7).min(18.0); }
                landed.push(flake.x);
            }
            if flake.y > rect.bottom() + 10.0 || flake.x < rect.left() - 10.0 || flake.x > rect.right() + 10.0 { landed.push(flake.x); }
        }
        if !landed.is_empty() {
            for flake in &mut self.snow.flakes {
                if flake.y > rect.bottom() - 1.0 || flake.x < rect.left() - 10.0 || flake.x > rect.right() + 10.0 {
                    flake.x = rect.left() + rand_unit(&mut self.snow.rng) * rect.width(); flake.y = rect.top() - 8.0; flake.vy = 0.5; flake.vx = 0.0;
                    flake.gold = gold && rand_unit(&mut self.snow.rng) < 0.012;
                }
            }
        }
        if enabled("pile") {
            for _ in 0..3 { for i in 0..self.snow.pile.len().saturating_sub(1) {
                let d = self.snow.pile[i] - self.snow.pile[i + 1];
                if d.abs() > 1.8 { let slide = ((d.abs() - 1.8) * 0.15).min(self.snow.pile[if d > 0.0 { i } else { i + 1 }]);
                    if d > 0.0 { self.snow.pile[i] -= slide; self.snow.pile[i + 1] += slide; }
                    else { self.snow.pile[i + 1] -= slide; self.snow.pile[i] += slide; }
                }
            } }
        } else { self.snow.pile.fill(0.0); }
        if caught_gold > 0 {
            let total = self.settings.get("winter").and_then(|v| v.get("gold")).and_then(serde_json::Value::as_u64).unwrap_or(0) + caught_gold;
            let mut updated = self.settings["winter"].clone(); if let Some(map) = updated.as_object_mut() { map.insert("gold".into(), serde_json::json!(total)); }
            save_setting(&mut self.settings, "winter", updated);
        }
        ctx.request_repaint_after(Duration::from_millis(16));
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("winter")));
        let time = now as f32;
        if enabled("aurora") {
            for band in 0..4 { let points = (0..=32).map(|i| { let x = rect.left() + rect.width() * i as f32 / 32.0; let y = rect.top() + 80.0 + band as f32 * 17.0 + (x * 0.008 + time * 0.25 + band as f32).sin() * 24.0; egui::pos2(x,y) }).collect();
                painter.add(egui::Shape::line(points, egui::Stroke::new(14.0, egui::Color32::from_rgba_unmultiplied(45, 220, 160, 12)))); }
        }
        if enabled("pile") && self.snow.pile.iter().any(|height| *height > 0.1) {
            let mut points = Vec::with_capacity(self.snow.pile.len() + 2); points.push(egui::pos2(rect.left(), rect.bottom()));
            for (i, height) in self.snow.pile.iter().enumerate() { points.push(egui::pos2(rect.left() + i as f32 * cell, rect.bottom() - height)); }
            points.push(egui::pos2(rect.right(), rect.bottom()));
            painter.add(egui::Shape::convex_polygon(points, egui::Color32::from_rgb(220, 235, 248), egui::Stroke::NONE));
        }
        for flake in &self.snow.flakes {
            if flake.gold { let color = egui::Color32::from_rgb(255, 179, 92); painter.circle_filled(egui::pos2(flake.x, flake.y), 4.0 + (time * 4.0).sin().abs(), color); }
            else { painter.circle_filled(egui::pos2(flake.x, flake.y), flake.radius, egui::Color32::from_white_alpha(160)); }
        }
        if enabled("frost") { if let Some(mouse) = pointer { painter.circle_stroke(mouse, 26.0, egui::Stroke::new(1.5, egui::Color32::from_rgba_unmultiplied(190, 230, 255, 90))); } }
    }

    fn load_rebirth_frames(&mut self, ctx: &egui::Context) {
        const STORYBOARD: &[u8] = include_bytes!("../design/anim-final-frames.png");
        let Ok(sheet) = image::load_from_memory(STORYBOARD) else { return; };
        let (width, height) = (sheet.width(), sheet.height());
        let (cell_w, cell_h) = (width / 2, height / 4);
        if cell_w == 0 || cell_h == 0 { return; }
        for row in 0..4 {
            for col in 0..2 {
                let rgba = image::imageops::crop_imm(&sheet, col * cell_w, row * cell_h, cell_w, cell_h).to_image();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                self.rebirth_frames.push(ctx.load_texture(format!("rebirth-{row}-{col}"), color, egui::TextureOptions::LINEAR));
            }
        }
    }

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
