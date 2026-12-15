//! The four tabs and the title bar (design/home-photo.html, option 2 "photo plein écran").
use super::theme::{self, font, CtaKind, Weight};
use super::{save_setting, save_winter_setting, Event, Job, LauncherApp, Tab, CAROUSEL_FADE, CAROUSEL_SECONDS};
use crate::config;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke};
use std::thread;

/// What the big home button does right now.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cta { Wait, Busy, InGame, Maintenance, Install, Update, Unavailable, Login, Solo, Play }

impl LauncherApp {
    // ---------- title bar ----------

    pub(super) fn view_titlebar(&mut self, ui: &mut egui::Ui, bar: Rect) {
        let ctx = ui.ctx().clone();
        let drag = ui.interact(bar, ui.scope_id().with("titlebar-drag"), Sense::click_and_drag());
        if drag.drag_started() { ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag); }
        if drag.double_clicked() { toggle_maximized(&ctx); }
        let painter = ui.painter().clone();
        painter.rect_filled(bar, 0.0, theme::BAR);
        painter.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0, theme::LINE));

        // mark + name
        let mark = Rect::from_min_size(pos2(bar.left() + 18.0, bar.center().y - 11.0), vec2(22.0, 22.0));
        theme::gradient_rect(&painter, mark, 6.0, theme::GO, theme::GO_DARK);
        painter.text(mark.center(), Align2::CENTER_CENTER, "A", font(12.0, Weight::Black), theme::GO_INK);
        let name = painter.text(pos2(mark.right() + 9.0, bar.center().y), Align2::LEFT_CENTER, "All the Mod", font(15.0, Weight::Semi), theme::INK);
        // Where the rebirth animation's logo lands.
        self.anchors.insert("mark", mark);
        self.anchors.insert("wordmark", name);

        // tabs
        let mut x = name.right() + 22.0;
        let unread = self.unread_news();
        for (tab, label, key) in [(Tab::Home, "Accueil", "tab-home"), (Tab::News, "Nouvelles", "tab-news"), (Tab::Photos, "Photos", "tab-photos"), (Tab::Me, "Moi", "tab-me")] {
            let galley = painter.layout_no_wrap(label.into(), font(14.0, Weight::Medium), theme::MUTED);
            let dot = tab == Tab::News && unread;
            let width = galley.size().x + 24.0 + if dot { 12.0 } else { 0.0 };
            let rect = Rect::from_min_size(pos2(x, bar.top()), vec2(width, bar.height()));
            let response = ui.interact(rect, ui.scope_id().with(key), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = self.tab == tab;
            let color = if on { Color32::WHITE } else if response.hovered() { theme::SOFT } else { theme::MUTED };
            painter.galley_with_override_text_color(pos2(x + 12.0, bar.center().y - galley.size().y / 2.0), galley.clone(), color);
            if dot { painter.circle_filled(pos2(x + 12.0 + galley.size().x + 9.0, bar.center().y - 5.0), 3.0, theme::AMBER); }
            if on {
                let line = Rect::from_min_max(pos2(rect.left() + 12.0, bar.bottom() - 2.0), pos2(rect.right() - 12.0, bar.bottom()));
                painter.rect_filled(line, CornerRadius::same(1), theme::GO);
            }
            if response.clicked() { self.open_tab(tab); }
            self.anchors.insert(key, rect);
            x += width + 4.0;
        }

        // window controls
        let mut right = bar.right();
        for (i, symbol) in ["close", "max", "min"].into_iter().enumerate() {
            let rect = Rect::from_min_max(pos2(right - 44.0, bar.top()), pos2(right, bar.bottom() - 1.0));
            right -= 44.0;
            let response = ui.interact(rect, ui.scope_id().with(("win", i)), Sense::click());
            if response.hovered() { painter.rect_filled(rect, 0.0, if symbol == "close" { Color32::from_rgb(196, 43, 28) } else { theme::S2 }); }
            let c = rect.center();
            let stroke = Stroke::new(1.2, if response.hovered() { Color32::WHITE } else { theme::MUTED });
            match symbol {
                "close" => { painter.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], stroke); painter.line_segment([c + vec2(5.0, -5.0), c + vec2(-5.0, 5.0)], stroke); }
                "max" => { painter.rect_stroke(Rect::from_center_size(c, vec2(10.0, 10.0)), 1.5, stroke, egui::StrokeKind::Inside); }
                _ => { painter.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], stroke); }
            }
            if response.clicked() {
                match symbol {
                    "close" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    "max" => toggle_maximized(&ctx),
                    _ => ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)),
                }
            }
        }

        // the player (opens Moi)
        let label = self.account.as_ref().map(|a| a.name.clone());
        let text = label.clone().unwrap_or_else(|| "Se connecter".into());
        let galley = painter.layout_no_wrap(text, font(13.0, Weight::Medium), theme::SOFT);
        let width = galley.size().x + 32.0 + 16.0;
        let rect = Rect::from_min_size(pos2(right - width - 8.0, bar.top() + 7.0), vec2(width, bar.height() - 14.0));
        let response = ui.interact(rect, ui.scope_id().with("me-chip"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.hovered() { painter.rect_filled(rect, CornerRadius::same(8), theme::S2); }
        let face = Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - 12.0), vec2(24.0, 24.0));
        match &label {
            Some(name) => theme::face(&painter, face, name),
            None => { painter.rect_filled(face, CornerRadius::same(7), theme::S3); }
        }
        painter.galley(pos2(face.right() + 8.0, rect.center().y - galley.size().y / 2.0), galley, theme::SOFT);
        if response.clicked() {
            if self.account.is_some() { self.open_tab(Tab::Me) } else { self.start_login() }
        }
    }

    fn open_tab(&mut self, tab: Tab) {
        self.tab = tab;
        if tab == Tab::News { self.mark_news_read(); }
    }

    // ---------- body ----------

    pub(super) fn view_body(&mut self, ui: &mut egui::Ui, body: Rect, now: f64) {
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
        child.set_clip_rect(body);
        match self.tab {
            Tab::Home => self.view_home(&mut child, body, now),
            Tab::News => { self.snow_layer(&child, body); self.page(&mut child, body, |app, ui| app.view_news(ui)); }
            Tab::Photos => { self.snow_layer(&child, body); self.page(&mut child, body, |app, ui| app.view_photos(ui)); }
            Tab::Me => { self.snow_layer(&child, body); self.page(&mut child, body, |app, ui| app.view_me(ui)); }
        }
        if self.tab == Tab::Photos { self.view_photo_viewer(ui, body); }
    }

    fn snow_layer(&mut self, ui: &egui::Ui, rect: Rect) {
        let painter = ui.painter().with_clip_rect(rect);
        let ctx = ui.ctx().clone();
        let exclude = std::mem::take(&mut self.theme_exclude);
        self.draw_theme(&ctx, &painter, &exclude);
    }

    /// A scrolling page with a centered column (Nouvelles, Photos, Moi).
    fn page(&mut self, ui: &mut egui::Ui, body: Rect, content: impl FnOnce(&mut Self, &mut egui::Ui)) {
        let width = (body.width() - 80.0).min(760.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(30.0);
            ui.horizontal(|ui| {
                ui.add_space(((body.width() - width) / 2.0).max(0.0));
                ui.vertical(|ui| {
                    ui.set_width(width);
                    content(self, ui);
                    ui.add_space(40.0);
                });
            });
        });
    }

    // ---------- Accueil ----------

    fn view_home(&mut self, ui: &mut egui::Ui, body: Rect, now: f64) {
        let painter = ui.painter().with_clip_rect(body);
        self.draw_carousel(&painter, body, now);
        // scrims (design .shade)
        let top = Rect::from_min_max(body.min, pos2(body.right(), body.top() + body.height() * 0.18));
        theme::vertical_band(&painter, top, Color32::from_black_alpha(140), Color32::TRANSPARENT);
        let low = body.bottom() - body.height() * 0.42;
        let mid = body.bottom() - body.height() * 0.20;
        theme::vertical_band(&painter, Rect::from_min_max(pos2(body.left(), low), pos2(body.right(), mid)), Color32::TRANSPARENT, Color32::from_rgba_premultiplied(7, 7, 9, 153));
        theme::vertical_band(&painter, Rect::from_min_max(pos2(body.left(), mid), body.max), Color32::from_rgba_premultiplied(7, 7, 9, 153), Color32::from_rgba_premultiplied(10, 11, 14, 235));
        theme::horizontal_band(&painter, Rect::from_min_max(body.min, pos2(body.left() + body.width() * 0.45, body.bottom())), Color32::from_black_alpha(140), Color32::TRANSPARENT);

        // hero layout first: the theme layer keeps away from the title and the button
        let left = body.left() + 40.0;
        let bottom = body.bottom() - 38.0;
        let pack = self.state.manifest.clone();
        // no hard-coded season word: "Hiver" would be wrong under another special theme (Electron shows the season only)
        let kicker = pack.as_ref().map(|p| match p.subtitle.as_deref().filter(|s| !s.is_empty()) { Some(sub) => format!("{} · {sub}", p.season_name()), None => p.season_name().to_string() }).unwrap_or_else(|| "Saison 3".into());
        let title = pack.as_ref().and_then(|p| p.name.clone()).filter(|s| !s.is_empty()).unwrap_or_else(|| "All the Mod".into());
        let status_y = bottom - 10.0;
        let title_size = painter.layout_no_wrap(title.clone(), font(54.0, Weight::Black), Color32::WHITE).size();
        let title_box = Rect::from_min_max(pos2(left - 2.0, status_y - 26.0 - title_size.y - 22.0), pos2(left - 2.0 + title_size.x, status_y - 26.0));
        let button = Rect::from_min_size(pos2(body.right() - 40.0 - 260.0, bottom - 72.0 - 26.0), vec2(260.0, 72.0));
        // the whole hero column (kicker, title, status line) and the button with its line
        let hero = Rect::from_min_max(title_box.min, pos2(title_box.right().max(left + 260.0), body.bottom()));
        self.theme_exclude = vec![hero.expand(10.0), Rect::from_min_max(button.min, pos2(button.right(), body.bottom())).expand(8.0)];
        self.snow_layer(ui, body);

        // credit pill
        if let Some(by) = self.current_photo().and_then(|(_, by)| by) {
            theme::pill(&painter, pos2(body.right() - 20.0, body.top() + 16.0), &[("Photo de ", false), (&by, true)]);
        }
        self.view_banners(ui, body);

        // hero (left)
        let title_rect = painter.text(pos2(left - 2.0, status_y - 26.0), Align2::LEFT_BOTTOM, &title, font(54.0, Weight::Black), Color32::WHITE);
        let accent = super::themes::accent(self.active_theme()).unwrap_or(theme::MINT);
        painter.text(pos2(left, title_rect.top() - 4.0), Align2::LEFT_BOTTOM, kicker.to_uppercase(), font(12.0, Weight::Semi), accent);
        self.draw_status_line(&painter, pos2(left, status_y));

        // call to action (right)
        self.anchors.insert("cta", button.expand(6.0));
        self.view_cta(ui, button);
    }

    fn current_photo(&self) -> Option<(String, Option<String>)> {
        let pack = self.state.manifest.as_ref()?;
        let photos: Vec<_> = pack.gallery.iter().filter(|p| crate::pack::is_photo_file(&p.file)).collect();
        if photos.is_empty() { return None; }
        let photo = photos[self.carousel.index % photos.len()];
        Some((photo.file.clone(), photo.by.clone().filter(|s| !s.is_empty())))
    }

    fn draw_carousel(&mut self, painter: &egui::Painter, rect: Rect, now: f64) {
        let files = self.state.manifest.as_ref().map(|p| p.gallery_files()).unwrap_or_default();
        if files.is_empty() { draw_default_sky(painter, rect); return; }
        if now - self.carousel.since > CAROUSEL_SECONDS {
            let next = (self.carousel.index + 1) % files.len();
            // only move on once the next photo is decoded, so the fade never shows an empty frame
            if self.photo_texture(&files[next]).is_some() {
                self.carousel.previous = files.get(self.carousel.index % files.len()).cloned();
                self.carousel.index = next;
                self.carousel.since = now;
            }
        }
        let current = files[self.carousel.index % files.len()].clone();
        let fade = ((now - self.carousel.since) / CAROUSEL_FADE).clamp(0.0, 1.0) as f32;
        let previous = self.carousel.previous.clone().filter(|_| fade < 1.0);
        match self.photo_texture(&current) {
            Some(texture) => {
                if let Some(texture) = previous.and_then(|p| self.photos.get(&p).cloned()) { paint_cover(painter, rect, &texture, Color32::WHITE); }
                else if fade < 1.0 { draw_default_sky(painter, rect); }
                paint_cover(painter, rect, &texture, Color32::from_white_alpha((fade * 255.0) as u8));
                if fade < 1.0 { painter.ctx().request_repaint(); }
            }
            None => { draw_default_sky(painter, rect); self.carousel.since = now; }
        }
        // preload the next photo
        let next = files[(self.carousel.index + 1) % files.len()].clone();
        let _ = self.photo_texture(&next);
    }

    fn draw_status_line(&self, painter: &egui::Painter, start: Pos2) {
        let maintenance = self.state.manifest.as_ref().and_then(|p| p.active_maintenance()).is_some();
        let status = self.state.server_status.as_ref();
        let (dot, label) = if maintenance { (theme::AMBER, "Maintenance") }
            else { match status { Some(s) if s.online => (theme::GO, "En ligne"), Some(_) => (theme::RED, "Serveur hors ligne"), None => (theme::MUTED, "Vérification du serveur…") } };
        let y = start.y;
        painter.circle_filled(pos2(start.x + 4.5, y), 8.5, dot.gamma_multiply(0.2));
        painter.circle_filled(pos2(start.x + 4.5, y), 4.5, dot);
        let mut x = start.x + 19.0;
        let r = painter.text(pos2(x, y), Align2::LEFT_CENTER, label, font(15.0, Weight::Semi), Color32::WHITE);
        x = r.right();
        let Some(players) = status.filter(|s| s.online && !maintenance).and_then(|s| s.players.as_ref()) else { return };
        let r = painter.text(pos2(x + 10.0, y), Align2::LEFT_CENTER, "·", font(15.0, Weight::Regular), Color32::from_rgb(91, 97, 110));
        x = r.right() + 10.0;
        if players.online <= 0 {
            painter.text(pos2(x, y), Align2::LEFT_CENTER, "Personne en ligne pour l'instant", font(15.0, Weight::Regular), theme::SOFT);
            return;
        }
        for (i, name) in players.list.iter().take(3).enumerate() {
            let face = Rect::from_min_size(pos2(x + i as f32 * 14.0, y - 10.0), vec2(20.0, 20.0));
            painter.rect_filled(face.expand(2.0), CornerRadius::same(7), Color32::from_rgb(18, 20, 24));
            theme::face(painter, face, name);
        }
        if !players.list.is_empty() { x += 14.0 * players.list.len().min(3) as f32 + 16.0; }
        let mut job = egui::text::LayoutJob::default();
        let plain = egui::TextFormat::simple(font(15.0, Weight::Regular), theme::SOFT);
        job.append(&players.online.to_string(), 0.0, egui::TextFormat::simple(font(15.0, Weight::Semi), Color32::WHITE));
        job.append(if players.online == 1 { " joueur" } else { " joueurs" }, 0.0, plain.clone());
        if !players.list.is_empty() { job.append(&format!(" : {}", names_sentence(&players.list, players.online)), 0.0, plain); }
        let galley = painter.layout_job(job);
        painter.galley(pos2(x, y - galley.size().y / 2.0), galley, theme::SOFT);
    }

    fn cta_state(&self) -> Cta {
        let pack = self.state.manifest.as_ref();
        if self.in_game { return Cta::InGame; }
        if self.state.busy { return Cta::Busy; }
        let Some(pack) = pack else { return Cta::Wait };
        if pack.active_maintenance().is_some() { return Cta::Maintenance; }
        let published = pack.modpack.as_ref().is_some_and(|m| m.manifest_url.is_some()) && !pack.modpack_hidden;
        if self.installed.is_none() { return if published { Cta::Install } else { Cta::Unavailable }; }
        if published && self.modpack_update() { return Cta::Update; }
        if !published { return Cta::Unavailable; }
        if self.account.is_none() { return Cta::Login; }
        if self.state.server_status.as_ref().is_some_and(|s| !s.online) { return Cta::Solo; }
        Cta::Play
    }

    fn view_cta(&mut self, ui: &mut egui::Ui, button: Rect) {
        let cta = self.cta_state();
        let progress = self.state.progress.clone();
        let percent = progress.as_ref().and_then(|p| p.progress).map(|f| (f * 100.0).round() as u32);
        let paused = crate::control::state().paused;
        let label = match cta {
            Cta::Wait => "CONNEXION…".to_string(),
            Cta::Busy if self.job == Job::Install || progress.as_ref().is_some_and(|p| p.step != crate::events::Step::Launch) => match (paused, percent) {
                (true, _) => "EN PAUSE".into(),
                (false, Some(p)) => format!("PRÉPARATION {p} %"),
                (false, None) => "PRÉPARATION…".into(),
            },
            Cta::Busy => "LANCEMENT…".into(),
            Cta::InGame => "EN JEU".into(),
            Cta::Maintenance => "MAINTENANCE".into(),
            Cta::Install => "INSTALLER".into(),
            Cta::Update => "METTRE À JOUR".into(),
            Cta::Unavailable => "INDISPONIBLE".into(),
            Cta::Login if self.login.is_some() => "CONNEXION…".into(),
            Cta::Login => "SE CONNECTER".into(),
            Cta::Solo => "JOUER EN SOLO".into(),
            Cta::Play => "JOUER".into(),
        };
        let kind = match cta { Cta::Update => CtaKind::Amber, Cta::Solo => CtaKind::Muted, _ => CtaKind::Go };
        let enabled = matches!(cta, Cta::Install | Cta::Update | Cta::Solo | Cta::Play) || (cta == Cta::Login && self.login.is_none());
        let play_icon = matches!(cta, Cta::Play | Cta::Solo);
        if theme::big_button(ui, button, &label, play_icon, kind, enabled || cta == Cta::Busy && false).clicked() {
            match cta {
                Cta::Install | Cta::Update => self.install(),
                Cta::Login => self.start_login(),
                Cta::Solo => self.play(true),
                Cta::Play => self.play(false),
                _ => {}
            }
        }
        let painter = ui.painter().clone();
        let mut y = button.bottom() + 12.0;
        // progress bar during installation
        if cta == Cta::Busy {
            let track = Rect::from_min_size(pos2(button.left() + 8.0, y), vec2(button.width() - 16.0, 4.0));
            painter.rect_filled(track, CornerRadius::same(2), Color32::from_white_alpha(30));
            let fraction = progress.as_ref().and_then(|p| p.progress);
            let fill = match fraction {
                Some(f) => Rect::from_min_size(track.min, vec2(track.width() * f.clamp(0.0, 1.0), 4.0)),
                None => { // indeterminate: a sliding segment
                    let t = (ui.ctx().input(|i| i.time) * 0.6).fract() as f32;
                    let x = track.left() + (track.width() + 60.0) * t - 60.0;
                    Rect::from_min_max(pos2(x.max(track.left()), track.top()), pos2((x + 60.0).min(track.right()), track.bottom()))
                }
            };
            painter.rect_filled(fill, CornerRadius::same(2), if paused { theme::AMBER } else { theme::GO });
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            y += 12.0;
        }
        let (sub, color) = self.cta_subline(cta, progress.as_ref());
        let galley = painter.layout_job(centered_job(sub, font(12.0, Weight::Regular), color, button.width() + 40.0));
        let x = (button.center().x - galley.size().x / 2.0).min(ui.clip_rect().right() - 16.0 - galley.size().x);
        let sub_rect = Rect::from_min_size(pos2(x, y), galley.size());
        let offset = galley.rect.min.to_vec2(); // centered rows start left of the origin
        painter.galley(sub_rect.min - offset, galley, color);
        y = sub_rect.bottom() + 6.0;
        // small actions under the button
        let actions: Vec<(&str, u8)> = match cta {
            Cta::Busy if self.job == Job::Install || progress.as_ref().is_some_and(|p| p.step != crate::events::Step::Launch) => vec![(if paused { "Reprendre" } else { "Pause" }, 0), ("Annuler", 1)],
            Cta::Solo => vec![("Rejoindre le serveur quand même", 2)],
            Cta::Login if self.login.is_some() => vec![("Annuler", 3)],
            _ if self.state.last_error.is_some() && !self.state.busy && self.installed.is_some() => vec![("Réparer l'installation", 4)],
            _ => vec![],
        };
        if !actions.is_empty() {
            let galleys: Vec<_> = actions.iter().map(|(t, _)| painter.layout_no_wrap(t.to_string(), font(12.0, Weight::Semi), theme::SKY)).collect();
            let total: f32 = galleys.iter().map(|g| g.size().x).sum::<f32>() + 18.0 * (galleys.len() as f32 - 1.0);
            let mut x = button.center().x - total / 2.0;
            for ((_, action), galley) in actions.iter().zip(galleys) {
                let rect = Rect::from_min_size(pos2(x, y), galley.size());
                let response = ui.interact(rect.expand(3.0), ui.scope_id().with(("cta-action", *action)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                let color = if response.hovered() { Color32::WHITE } else { theme::SKY };
                painter.galley_with_override_text_color(rect.min, galley, color);
                if response.clicked() {
                    match action {
                        0 => if paused { crate::control::resume() } else { crate::control::pause() },
                        1 => crate::control::cancel(),
                        2 => self.play(false),
                        3 => self.cancel_login(),
                        _ => self.install(),
                    }
                }
                x = rect.right() + 18.0;
            }
        }
    }

    fn cta_subline(&self, cta: Cta, progress: Option<&crate::events::Status>) -> (String, Color32) {
        if let Some(error) = &self.login_error { if cta == Cta::Login { return (error.clone(), theme::RED); } }
        if let Some(error) = &self.state.last_error { if !self.state.busy { return (error.clone(), theme::RED); } }
        let version = self.state.manifest.as_ref().and_then(|p| p.modpack.as_ref()).and_then(|m| m.version.clone());
        let text = match cta {
            Cta::Busy => progress.map(|p| match &p.detail { Some(detail) if !detail.is_empty() => format!("{} · {detail}", p.text), _ => p.text.clone() }).unwrap_or_else(|| "Préparation…".into()),
            Cta::Wait => "Connexion au serveur…".into(),
            Cta::InGame => "Bonne partie! Le launcher revient quand le jeu se ferme.".into(),
            Cta::Maintenance => self.state.manifest.as_ref().and_then(|p| p.active_maintenance()).map(|m| m.message.clone()).filter(|m| !m.is_empty()).unwrap_or_else(|| "Le serveur est en maintenance".into()),
            Cta::Install => match &version { Some(v) => format!("Modpack {v} · premier téléchargement"), None => "Télécharge le modpack pour jouer".into() },
            Cta::Update => match &version { Some(v) => format!("Nouvelle version du modpack : {v}"), None => "Une mise à jour du modpack est prête".into() },
            Cta::Unavailable => "Le modpack n'est pas encore publié. Reviens un peu plus tard!".into(),
            Cta::Login if self.login.is_some() => "Termine la connexion dans ton navigateur".into(),
            Cta::Login => "Connecte-toi avec ton compte Microsoft pour jouer".into(),
            Cta::Solo => "Le serveur ne répond pas : le monde solo reste disponible".into(),
            Cta::Play => match &version { Some(v) => format!("Modpack {v} à jour"), None => "Prêt à jouer".into() },
        };
        (text, Color32::from_rgb(167, 173, 185))
    }

    /// Maintenance, live event and launcher update notices at the top left of the home screen.
    fn view_banners(&mut self, ui: &mut egui::Ui, body: Rect) {
        let mut y = body.top() + 16.0;
        let x = body.left() + 20.0;
        let painter = ui.painter().clone();
        if let Some(live) = self.state.manifest.as_ref().and_then(|p| p.active_live()).cloned() {
            let text = if live.message.is_empty() { "Événement en direct".to_string() } else { live.message.clone() };
            let rect = chip(&painter, pos2(x, y), "EN DIRECT", &text, theme::RED);
            y = rect.bottom() + 8.0;
        }
        if let Some(release) = self.state.update.clone() {
            let text = format!("Launcher {} disponible", crate::updater::version_of(&release));
            let rect = chip(&painter, pos2(x, y), "MISE À JOUR", &text, theme::SKY);
            let install = Rect::from_min_size(pos2(rect.right() + 8.0, rect.top()), vec2(84.0, rect.height()));
            let response = ui.interact(install, ui.scope_id().with("launcher-update"), if self.state.busy { Sense::hover() } else { Sense::click() }).on_hover_cursor(egui::CursorIcon::PointingHand);
            painter.rect_filled(install, CornerRadius::same(14), if response.hovered() { theme::GO_LIGHT } else { theme::GO });
            painter.text(install.center(), Align2::CENTER_CENTER, "Installer", font(12.0, Weight::Semi), theme::GO_INK);
            if response.clicked() && !self.state.busy { self.state.busy = true; super::install_update(release, self.sender.clone()); }
        }
    }

    // ---------- Nouvelles ----------

    fn view_news(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::kicker("Quoi de neuf"));
        ui.label(egui::RichText::new("Nouvelles").font(font(34.0, Weight::Black)).color(Color32::WHITE));
        ui.add_space(14.0);
        let pack = self.state.manifest.clone();
        let Some(pack) = pack else {
            ui.label(egui::RichText::new("Connexion au serveur…").color(theme::MUTED));
            return;
        };
        if let Some(maintenance) = pack.active_maintenance() {
            notice(ui, theme::AMBER, "Maintenance", if maintenance.message.is_empty() { "Le serveur est en maintenance." } else { &maintenance.message });
        }
        if let Some(live) = pack.active_live() {
            let title = if live.by.is_empty() { "En direct".to_string() } else { format!("En direct · {}", live.by) };
            notice(ui, theme::RED, &title, &live.message);
        }
        if pack.news.is_empty() {
            theme::card().show(ui, |ui| { ui.set_width(ui.available_width()); ui.label(egui::RichText::new("Aucune nouvelle pour l'instant.").color(theme::MUTED)); });
        }
        for item in &pack.news {
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut meta = format_date(&item.date);
                if let Some(author) = item.author.as_deref().filter(|a| !a.is_empty() && *a != "admin") { meta = format!("{meta} · par {author}"); }
                if !meta.is_empty() { ui.label(egui::RichText::new(meta).font(font(12.0, Weight::Medium)).color(theme::MUTED)); }
                ui.label(egui::RichText::new(&item.title).font(font(19.0, Weight::Semi)).color(Color32::WHITE));
                if !item.body.is_empty() { ui.label(egui::RichText::new(&item.body).color(theme::SOFT)); }
                if let Some(url) = item.url.as_deref().filter(|u| u.starts_with("https://")) {
                    if ui.link("Lire la suite").clicked() { let _ = crate::auth::open_url(url); }
                }
            });
            ui.add_space(10.0);
        }
    }

    // ---------- Photos ----------

    fn view_photos(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(theme::kicker("Communauté"));
                ui.label(egui::RichText::new("Photos").font(font(34.0, Weight::Black)).color(Color32::WHITE));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can = self.account.is_some();
                let button = ui.add_enabled(can, theme::primary("Proposer une photo"));
                let button = if can { button } else { button.on_disabled_hover_text("Connecte-toi pour proposer une photo") };
                if button.clicked() { pick_photo(self.sender.clone()); }
            });
        });
        ui.label(egui::RichText::new("Les photos approuvées défilent sur l'écran d'accueil. Tu peux aussi glisser une image dans cette page.").color(theme::MUTED));
        if let Some(message) = &self.state.photo_message { ui.label(egui::RichText::new(message).color(theme::MINT)); }
        ui.add_space(12.0);
        let photos: Vec<_> = self.state.manifest.as_ref().map(|p| p.gallery.iter().filter(|g| crate::pack::is_photo_file(&g.file)).cloned().collect()).unwrap_or_default();
        if photos.is_empty() {
            theme::card().show(ui, |ui| { ui.set_width(ui.available_width()); ui.label(egui::RichText::new("Aucune photo pour l'instant. Sois le premier!").color(theme::MUTED)); });
            return;
        }
        let columns = 3;
        let gap = 12.0;
        let width = (ui.available_width() - gap * (columns as f32 - 1.0)) / columns as f32;
        let height = width * 10.0 / 16.0;
        for row in photos.chunks(columns).enumerate() {
            let (r, items) = row;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (c, photo) in items.iter().enumerate() {
                    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
                    let painter = ui.painter();
                    painter.rect_filled(rect, CornerRadius::same(12), theme::S1);
                    if let Some(texture) = self.photo_texture(&photo.file) { paint_cover(painter, rect, &texture, Color32::WHITE); }
                    else { painter.text(rect.center(), Align2::CENTER_CENTER, "…", font(18.0, Weight::Semi), theme::MUTED); }
                    let border = if response.hovered() { Stroke::new(2.0, theme::GO) } else { Stroke::new(1.0, theme::LINE) };
                    painter.rect_stroke(rect, CornerRadius::same(12), border, egui::StrokeKind::Inside);
                    if let Some(by) = photo.by.as_deref().filter(|b| !b.is_empty()) {
                        let band = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 34.0), rect.max);
                        theme::vertical_band(painter, band, Color32::TRANSPARENT, Color32::from_black_alpha(170));
                        painter.text(pos2(rect.left() + 10.0, rect.bottom() - 10.0), Align2::LEFT_BOTTOM, by, font(12.0, Weight::Semi), Color32::WHITE);
                    }
                    if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() { self.viewer = Some(r * columns + c); }
                }
            });
            ui.add_space(gap - 8.0);
        }
    }

    fn view_photo_viewer(&mut self, ui: &mut egui::Ui, body: Rect) {
        let Some(index) = self.viewer else { return };
        let photos: Vec<_> = self.state.manifest.as_ref().map(|p| p.gallery.iter().filter(|g| crate::pack::is_photo_file(&g.file)).cloned().collect()).unwrap_or_default();
        if photos.is_empty() { self.viewer = None; return; }
        let index = index % photos.len();
        let ctx = ui.ctx().clone();
        egui::Area::new(egui::Id::unique("photo-viewer")).order(egui::Order::Foreground).fixed_pos(body.min).show(&ctx, |ui| {
            let (rect, backdrop) = ui.allocate_exact_size(body.size(), Sense::click());
            let painter = ui.painter();
            painter.rect_filled(rect, 0.0, Color32::from_black_alpha(235));
            let area = rect.shrink2(vec2(80.0, 40.0));
            if let Some(texture) = self.photo_texture(&photos[index].file) {
                let size = texture.resolution_vec2();
                let scale = (area.width() / size.x).min(area.height() / size.y);
                let image = Rect::from_center_size(area.center(), size * scale);
                painter.image(texture.id(), image, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
            }
            if let Some(by) = photos[index].by.as_deref().filter(|b| !b.is_empty()) {
                theme::pill(painter, pos2(rect.right() - 20.0, rect.top() + 14.0), &[("Photo de ", false), (by, true)]);
            }
            painter.text(pos2(rect.center().x, rect.bottom() - 18.0), Align2::CENTER_CENTER, format!("{} / {}", index + 1, photos.len()), font(12.0, Weight::Medium), theme::MUTED);
            let mut step = 0i32;
            for (dir, center) in [(-1, pos2(rect.left() + 40.0, rect.center().y)), (1, pos2(rect.right() - 40.0, rect.center().y))] {
                let button = Rect::from_center_size(center, vec2(44.0, 44.0));
                let response = ui.interact(button, ui.scope_id().with(("viewer", dir)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                ui.painter().circle_filled(center, 22.0, if response.hovered() { theme::S3 } else { theme::S2 });
                let s = Stroke::new(2.0, Color32::WHITE);
                let d = dir as f32;
                ui.painter().line_segment([center + vec2(3.0 * d, -7.0), center + vec2(-4.0 * d, 0.0)], s);
                ui.painter().line_segment([center + vec2(-4.0 * d, 0.0), center + vec2(3.0 * d, 7.0)], s);
                if response.clicked() { step = dir; }
            }
            let keys = ui.input(|i| (i.key_pressed(egui::Key::ArrowLeft), i.key_pressed(egui::Key::ArrowRight), i.key_pressed(egui::Key::Escape)));
            if keys.0 { step = -1; }
            if keys.1 { step = 1; }
            if step != 0 { self.viewer = Some((index as i32 + step).rem_euclid(photos.len() as i32) as usize); }
            else if keys.2 || (backdrop.clicked() && !area.contains(backdrop.interact_pointer_pos().unwrap_or(Pos2::ZERO))) { self.viewer = None; }
        });
    }

    // ---------- Moi ----------

    fn view_me(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::kicker("Ton compte"));
        ui.label(egui::RichText::new("Moi").font(font(34.0, Weight::Black)).color(Color32::WHITE));
        ui.add_space(14.0);

        theme::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
                match &self.account { Some(account) => theme::face(ui.painter(), rect, &account.name), None => { ui.painter().rect_filled(rect, CornerRadius::same(12), theme::S3); } }
                ui.vertical(|ui| {
                    match &self.account {
                        Some(account) => {
                            ui.label(egui::RichText::new(&account.name).font(font(22.0, Weight::Black)).color(Color32::WHITE));
                            ui.label(egui::RichText::new("Connecté avec Microsoft").color(theme::MUTED));
                        }
                        None => {
                            ui.label(egui::RichText::new("Pas connecté").font(font(22.0, Weight::Black)).color(Color32::WHITE));
                            ui.label(egui::RichText::new(self.login_error.clone().unwrap_or_else(|| "Connecte-toi pour jouer sur le serveur".into())).color(if self.login_error.is_some() { theme::RED } else { theme::MUTED }));
                        }
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.account.is_some() {
                        if ui.add(theme::secondary("Se déconnecter")).clicked() { self.logout(); }
                    } else if self.login.is_some() {
                        if ui.add(theme::secondary("Annuler")).clicked() { self.cancel_login(); }
                        ui.label(egui::RichText::new("Navigateur ouvert…").color(theme::MUTED));
                    } else if ui.add(theme::primary("Se connecter avec Microsoft")).clicked() { self.start_login(); }
                });
            });
        });
        ui.add_space(12.0);

        section(ui, "Jeu", |ui| {
            let max = (crate::settings::total_memory() / 1024 / 1024).max(4096) as u32;
            let mut ram = self.settings.get("ramMb").and_then(serde_json::Value::as_u64).unwrap_or(6144).min(u32::MAX as u64) as u32;
            ui.horizontal(|ui| {
                ui.label("Mémoire pour le jeu");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new(format!("{:.1} Go", ram as f32 / 1024.0)).font(font(14.0, Weight::Semi)).color(theme::MINT));
                    if ui.add(egui::Slider::new(&mut ram, 2048..=max).step_by(512.0).show_value(false)).changed() { save_setting(&mut self.settings, "ramMb", serde_json::json!(ram)); }
                });
            });
            let mut hide = self.setting_bool("hideOnLaunch", false);
            if ui.checkbox(&mut hide, "Cacher le launcher pendant que je joue").changed() { save_setting(&mut self.settings, "hideOnLaunch", serde_json::json!(hide)); }
            let mut discord = self.setting_bool("discordStatus", true);
            if ui.checkbox(&mut discord, "Afficher mon statut sur Discord").changed() { save_setting(&mut self.settings, "discordStatus", serde_json::json!(discord)); self.discord.set_enabled(discord); }
            ui.horizontal(|ui| {
                if ui.add(theme::secondary("Ouvrir le dossier du jeu")).clicked() {
                    if let Some(pack) = &self.state.manifest { super::open_folder(&crate::paths::instance_dir(pack.season.as_deref())); }
                }
                if ui.add_enabled(!self.state.busy && self.installed.is_some(), theme::secondary("Réparer l'installation")).clicked() { self.tab = Tab::Home; self.install(); }
            });
        });

        self.view_theme_settings(ui);

        section(ui, "Launcher", |ui| {
            ui.label(egui::RichText::new(format!("Version {}", config::VERSION)).color(theme::MUTED));
            ui.horizontal(|ui| {
                if ui.add(theme::secondary("Rechercher une mise à jour")).clicked() {
                    let tx = self.sender.clone();
                    thread::spawn(move || { let release = crate::updater::startup_check().ok().and_then(|check| check.beta_offer.or(check.official)); let _ = tx.send(Event::UpdateAvailable(release)); });
                }
                if ui.add(theme::secondary("Revoir le tutoriel")).clicked() { self.tab = Tab::Home; self.intro = Some(super::Intro::Tutorial(0)); }
            });
            let beta = self.settings.get("beta").and_then(|v| v.get("enabled")).and_then(serde_json::Value::as_bool).unwrap_or(false);
            ui.add_space(6.0);
            if beta {
                ui.label(egui::RichText::new("Programme bêta activé : tu reçois les versions de test.").color(theme::MINT));
                if ui.add(theme::secondary("Quitter le programme bêta")).clicked() && crate::updater::leave_beta().is_ok() && crate::updater::relaunch_self().is_ok() { std::process::exit(0); }
            } else {
                ui.horizontal(|ui| {
                    ui.label("Clé bêta");
                    ui.add(egui::TextEdit::singleline(&mut self.beta_key).desired_width(220.0).hint_text("ATM-XXXX"));
                    if ui.add(theme::secondary("Vérifier")).clicked() {
                        let key = self.beta_key.trim().to_string(); let tx = self.sender.clone();
                        thread::spawn(move || { let result = crate::updater::check_beta_key(&key).map_err(|e| e.to_string()); let _ = tx.send(Event::BetaChecked(result)); });
                    }
                });
            }
            if let Some(message) = &self.state.beta_message { ui.label(egui::RichText::new(message).color(theme::SOFT)); }
        });

        if self.setting_bool("devTab", false) {
            section(ui, "Développeur", |ui| {
                ui.label(egui::RichText::new("Ctrl+Maj+D cache cette section.").color(theme::MUTED));
                ui.horizontal_wrapped(|ui| {
                    if ui.add(theme::secondary("Rejouer l'animation")).clicked() { self.replay_rebirth(false, ui.ctx().input(|i| i.time)); }
                    if ui.add(theme::secondary("Rejouer l'arrivée complète")).clicked() { self.replay_rebirth(true, ui.ctx().input(|i| i.time)); }
                    if ui.add(theme::secondary("Rejouer le tutoriel")).clicked() { self.tab = Tab::Home; self.intro = Some(super::Intro::Tutorial(0)); }
                    if ui.add_enabled(!self.state.busy && self.installed.is_some(), theme::secondary("Jouer sans serveur")).clicked() { self.tab = Tab::Home; self.play(true); }
                });
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(!self.state.busy && self.installed.is_some(), theme::danger("Supprimer le modpack")).clicked() {
                        if let Some(pack) = &self.state.manifest { let _ = crate::modpack::delete_modpack(&crate::paths::instance_dir(pack.season.as_deref()), true); }
                        self.refresh_installed();
                    }
                    if ui.add_enabled(!self.state.busy, theme::danger("Revenir à Electron")).on_hover_text("Télécharge et installe l'ancien launcher Electron").clicked() { self.state.busy = true; super::return_to_electron(self.sender.clone()); }
                });
                if let Some(progress) = &self.state.progress { ui.label(egui::RichText::new(&progress.text).color(theme::MUTED)); }
                if let Some(error) = &self.state.last_error { ui.label(egui::RichText::new(error).color(theme::RED)); }
            });
        }
    }
}

impl LauncherApp {
    /// « Thème spécial »: the themes the admin turned on, the density, and the winter effects when winter shows.
    fn view_theme_settings(&mut self, ui: &mut egui::Ui) {
        use crate::themes::{self, Choice};
        let enabled = self.state.manifest.as_ref().map(|p| p.themes).unwrap_or_default();
        let available = enabled.list();
        let active = self.active_theme();
        section(ui, "Thème spécial", |ui| {
            if available.is_empty() {
                ui.label(egui::RichText::new("Aucun thème spécial en ce moment").color(theme::MUTED));
                return;
            }
            // A pick the admin turned off counts as Automatique (crate::themes::select).
            let choice = match themes::choice(&self.settings) { Choice::Pick(t) if !enabled.is_on(t) => Choice::Auto, other => other };
            let mut picked = None;
            ui.horizontal_wrapped(|ui| {
                let options = std::iter::once((Choice::Auto, "Automatique")).chain(available.iter().map(|t| (Choice::Pick(*t), t.label()))).chain(std::iter::once((Choice::Off, "Aucun")));
                for (option, label) in options {
                    if ui.selectable_label(choice == option, label).clicked() && choice != option { picked = Some(option); }
                }
            });
            if let Some(option) = picked { self.save_special_theme(option); }
            let active = if picked.is_some() { self.active_theme() } else { active };
            if picked.unwrap_or(choice) == Choice::Auto {
                let text = match active { Some(t) => format!("En ce moment : {}", t.label()), None => "Aucun thème en ce moment".into() };
                ui.label(egui::RichText::new(text).color(theme::MUTED));
            }
            let Some(active) = active else { return };
            let winter = self.settings.get("winter").cloned().unwrap_or_default();
            ui.add_space(4.0);
            let mut amount = winter.get("amount").and_then(serde_json::Value::as_u64).unwrap_or(1).min(2) as u32;
            // same words as Electron: "Tempête" only fits the snowy themes
            let snowy = matches!(active, themes::Theme::Winter | themes::Theme::Christmas);
            // label centred on the row of buttons (a plain horizontal puts it at the top)
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 30.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(if snowy { "Quantité de neige" } else { "Quantité d'effets" });
                for (value, label) in [(0, "Légère"), (1, "Normale"), (2, if snowy { "Tempête" } else { "Beaucoup" })] {
                    if ui.selectable_label(amount == value, label).clicked() { amount = value; save_winter_setting(&mut self.settings, "amount", serde_json::json!(amount)); }
                }
            });
            if active != themes::Theme::Winter { return; }
            let effect = |key: &str| winter.get("effects").and_then(|v| v.get(key)).and_then(serde_json::Value::as_bool).unwrap_or(true);
            egui::Grid::new("winter-effects").num_columns(2).spacing(vec2(24.0, 6.0)).show(ui, |ui| {
                for (i, (key, label)) in [("snow", "Neige"), ("physics", "Rebondir contre le curseur"), ("pile", "Accumulation au sol"), ("wind", "Vent du curseur"), ("aurora", "Aurore boréale"), ("frost", "Givre autour du curseur"), ("gold", "Flocons dorés")].into_iter().enumerate() {
                    let mut value = effect(key);
                    if ui.checkbox(&mut value, label).changed() { save_winter_setting(&mut self.settings, key, serde_json::Value::Bool(value)); }
                    if i % 2 == 1 { ui.end_row(); }
                }
            });
            let gold = winter.get("gold").and_then(serde_json::Value::as_u64).unwrap_or(0);
            ui.label(egui::RichText::new(format!("Flocons dorés attrapés : {gold}")).color(theme::AMBER));
        });
    }

    /// Saves `specialTheme`, and keeps the old `winter.style` in step for launchers that only know it.
    fn save_special_theme(&mut self, choice: crate::themes::Choice) {
        save_setting(&mut self.settings, "specialTheme", serde_json::json!(choice.key()));
        let style = if choice == crate::themes::Choice::Off { "base" } else { "winter" };
        let mut winter = self.settings.get("winter").cloned().unwrap_or_else(|| crate::settings::defaults()["winter"].clone());
        if let Some(map) = winter.as_object_mut() { map.insert("style".into(), serde_json::json!(style)); }
        save_setting(&mut self.settings, "winter", winter);
    }
}

fn section(ui: &mut egui::Ui, title: &str, content: impl FnOnce(&mut egui::Ui)) {
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new(title).font(font(16.0, Weight::Semi)).color(Color32::WHITE));
        ui.add_space(4.0);
        content(ui);
    });
    ui.add_space(12.0);
}

fn notice(ui: &mut egui::Ui, color: Color32, title: &str, body: &str) {
    egui::Frame::new().fill(color.gamma_multiply(0.12)).stroke(Stroke::new(1.0, color.gamma_multiply(0.5))).corner_radius(CornerRadius::same(14)).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new(title).font(font(15.0, Weight::Semi)).color(color));
        if !body.is_empty() { ui.label(egui::RichText::new(body).color(theme::SOFT)); }
    });
    ui.add_space(10.0);
}

/// A small dark chip with a colored tag ("EN DIRECT · ...").
fn chip(painter: &egui::Painter, left_top: Pos2, tag: &str, text: &str, color: Color32) -> Rect {
    let tag_g = painter.layout_no_wrap(tag.into(), font(11.0, Weight::Black), color);
    let text_g = painter.layout_no_wrap(text.into(), font(12.0, Weight::Medium), Color32::WHITE);
    let rect = Rect::from_min_size(left_top, vec2(tag_g.size().x + text_g.size().x + 34.0, 28.0));
    painter.rect(rect, CornerRadius::same(14), Color32::from_black_alpha(160), Stroke::new(1.0, color.gamma_multiply(0.4)), egui::StrokeKind::Inside);
    painter.circle_filled(pos2(rect.left() + 12.0, rect.center().y), 3.5, color);
    let tag_w = tag_g.size().x;
    painter.galley(pos2(rect.left() + 21.0, rect.center().y - tag_g.size().y / 2.0), tag_g, color);
    painter.galley(pos2(rect.left() + 27.0 + tag_w, rect.center().y - text_g.size().y / 2.0), text_g, Color32::WHITE);
    rect
}

/// Text wrapped at `width` with each line centered (the sub-line under the big button).
fn centered_job(text: String, font: egui::FontId, color: Color32, width: f32) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::simple(text, font, color, width);
    job.halign = egui::Align::Center;
    job
}

fn toggle_maximized(ctx: &egui::Context) {
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
}

/// Draws a texture covering `rect` (cropped, like CSS background-size: cover).
fn paint_cover(painter: &egui::Painter, rect: Rect, texture: &egui::TextureHandle, tint: Color32) {
    let size = texture.resolution_vec2();
    if size.x <= 0.0 || size.y <= 0.0 { return; }
    let (ra, ia) = (rect.width() / rect.height(), size.x / size.y);
    let uv = if ia > ra {
        let w = ra / ia;
        Rect::from_min_max(pos2((1.0 - w) / 2.0, 0.0), pos2((1.0 + w) / 2.0, 1.0))
    } else {
        let h = ia / ra;
        Rect::from_min_max(pos2(0.0, (1.0 - h) / 2.0), pos2(1.0, (1.0 + h) / 2.0))
    };
    painter.image(texture.id(), rect, uv, tint);
}

/// Background without photos: the winter dusk of the design.
fn draw_default_sky(painter: &egui::Painter, rect: Rect) {
    let stops = [(0.0, Color32::from_rgb(15, 22, 48)), (0.30, Color32::from_rgb(31, 44, 82)), (0.55, Color32::from_rgb(75, 88, 136)), (0.72, Color32::from_rgb(201, 142, 122)), (1.0, Color32::from_rgb(233, 176, 136))];
    for pair in stops.windows(2) {
        let (a, ca) = pair[0];
        let (b, cb) = pair[1];
        let band = Rect::from_min_max(pos2(rect.left(), rect.top() + rect.height() * a), pos2(rect.right(), rect.top() + rect.height() * b));
        theme::vertical_band(painter, band, ca, cb);
    }
    // warm glow (radial-gradient at 560px 300px)
    let center = pos2(rect.left() + rect.width() * 0.56, rect.top() + rect.height() * 0.52);
    for i in 0..26 {
        let r = 260.0 - i as f32 * 9.6;
        painter.circle_filled(center, r, Color32::from_rgba_unmultiplied(255, 170, 110, 6));
    }
}

/// "A, B et C", "A, B, C et 4 autres"
fn names_sentence(names: &[String], online: i64) -> String {
    let shown: Vec<&str> = names.iter().take(3).map(String::as_str).collect();
    let others = online - shown.len() as i64;
    match (shown.len(), others) {
        (0, _) => String::new(),
        (1, o) if o <= 0 => shown[0].to_string(),
        (n, o) if o <= 0 => format!("{} et {}", shown[..n - 1].join(", "), shown[n - 1]),
        (_, 1) => format!("{} et 1 autre", shown.join(", ")),
        (_, o) => format!("{} et {o} autres", shown.join(", ")),
    }
}

/// "2026-12-10" → "10 décembre 2026" (other formats are shown as they are).
fn format_date(date: &str) -> String {
    const MONTHS: [&str; 12] = ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"];
    let parts: Vec<&str> = date.get(..10).unwrap_or(date).split('-').collect();
    if let [y, m, d] = parts[..] {
        if let (Ok(m), Ok(d)) = (m.parse::<usize>(), d.parse::<u32>()) {
            if (1..=12).contains(&m) { return format!("{d} {} {y}", MONTHS[m - 1]); }
        }
    }
    date.to_string()
}

/// "Proposer une photo": the system file dialog on Windows; elsewhere the player drops the file in the page.
fn pick_photo(tx: std::sync::mpsc::Sender<Event>) {
    #[cfg(windows)]
    thread::spawn(move || {
        if let Some(path) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg", "webp"]).pick_file() { super::submit_photo(path, tx); }
    });
    #[cfg(not(windows))]
    { let _ = tx.send(Event::PhotoSubmitted(Err("Glisse ton image (PNG, JPG ou WebP) dans cette page pour l'envoyer.".into()))); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_names_read_naturally() {
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(names_sentence(&names(&["Tigamer"]), 1), "Tigamer");
        assert_eq!(names_sentence(&names(&["A", "B", "C"]), 3), "A, B et C");
        assert_eq!(names_sentence(&names(&["A", "B"]), 2), "A et B");
        assert_eq!(names_sentence(&names(&["A", "B", "C"]), 4), "A, B, C et 1 autre");
        assert_eq!(names_sentence(&names(&["A", "B", "C"]), 9), "A, B, C et 6 autres");
    }

    #[test]
    fn dates_are_in_french() {
        assert_eq!(format_date("2026-12-10"), "10 décembre 2026");
        assert_eq!(format_date("2026-01-05T10:00:00Z"), "5 janvier 2026");
        assert_eq!(format_date("bientôt"), "bientôt");
    }
}
