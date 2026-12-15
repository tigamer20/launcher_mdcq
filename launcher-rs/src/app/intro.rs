//! First open after the update: locked launcher (3 s after loading), rebirth animation, then the guided tour.
use super::theme::{self, font, Weight};
use super::{Intro, LauncherApp, Tab, REBIRTH_DELAY};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Rect, Sense, Stroke};

/// Time (s) at which the rebirth animation reaches its final title card.
pub(super) const REBIRTH_END_CARD: f64 = 10.0;

const TOUR: [(&str, &str, &str); 4] = [
    ("cta", "Ton bouton principal", "Il s'adapte à ta situation : installer, mettre à jour ou jouer. Un seul clic suffit."),
    ("tab-news", "Nouvelles", "Les annonces et les événements du serveur. Un point orange veut dire qu'il y a du nouveau."),
    ("tab-photos", "Photos", "Les plus belles captures de la communauté défilent à l'accueil. Propose les tiennes!"),
    ("tab-me", "Moi", "Ton compte, la mémoire du jeu, les effets d'hiver et le programme bêta."),
];

impl LauncherApp {
    /// True while the launcher must ignore the player (waiting before the animation, the animation itself).
    pub(super) fn intro_locks_input(&mut self, now: f64) -> bool {
        if self.intro == Some(Intro::Waiting) {
            if self.loaded_at.is_some_and(|loaded| now - loaded >= REBIRTH_DELAY) {
                self.intro = Some(Intro::Rebirth);
                self.rebirth_started = None;
            }
            return true;
        }
        matches!(self.intro, Some(Intro::Rebirth | Intro::Tutorial(_)))
    }

    pub(super) fn view_intro(&mut self, ctx: &egui::Context, now: f64) {
        let Some(intro) = self.intro else { return };
        let rect = ctx.content_rect();
        match intro {
            Intro::Waiting => {
                // An invisible layer over everything: no click, drag or key reaches the launcher.
                egui::Area::new(egui::Id::unique("intro-lock")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
                    ui.allocate_rect(rect, Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Progress);
                });
                ctx.memory_mut(|m| m.stop_text_input());
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
            Intro::Rebirth => self.view_rebirth(ctx, rect, now),
            Intro::Tutorial(step) => {
                self.tab = Tab::Home;
                self.view_tour(ctx, rect, step);
            }
        }
    }

    fn view_rebirth(&mut self, ctx: &egui::Context, rect: Rect, now: f64) {
        if self.rebirth_frames.is_empty() { self.load_rebirth_frames(ctx); }
        let start = *self.rebirth_started.get_or_insert(now);
        let t = (now - start).max(0.0);
        egui::Area::new(egui::Id::unique("rebirth-stage")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
            ui.allocate_rect(rect, Sense::click_and_drag());
            let painter = ui.painter().clone();
            painter.rect_filled(rect, 0.0, Color32::from_rgb(5, 7, 12));
            if !self.rebirth_frames.is_empty() {
                let frame = [0.0, 0.35, 2.0, 3.35, 4.72, 5.75, 6.42, 8.6].iter().rposition(|time| t >= *time).unwrap_or(0).min(self.rebirth_frames.len() - 1);
                painter.image(self.rebirth_frames[frame].id(), rect, Rect::from_min_max(egui::Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
            }
            // The end card never closes by itself: the player chooses between the tour and "Non merci".
            if t >= REBIRTH_END_CARD {
                let appear = ((t - REBIRTH_END_CARD) / 0.8).clamp(0.0, 1.0) as f32;
                let ease = 1.0 - (1.0 - appear).powi(3);
                let alpha = (ease * 255.0) as u8;
                let center = rect.center() + vec2(0.0, 120.0 + (1.0 - ease) * 16.0);
                theme::vertical_band(&painter, Rect::from_min_max(pos2(rect.left(), rect.bottom() - 260.0), rect.max), Color32::TRANSPARENT, Color32::from_black_alpha((ease * 200.0) as u8));
                painter.text(center + vec2(0.0, -34.0), Align2::CENTER_CENTER, "Bienvenue dans le nouveau launcher", font(30.0, Weight::Black), Color32::from_white_alpha(alpha));
                painter.text(center + vec2(0.0, 0.0), Align2::CENTER_CENTER, "Plus rapide, plus léger, et tout beau tout neuf.", font(15.0, Weight::Regular), theme::SOFT.gamma_multiply(ease));
                if appear >= 0.6 {
                    let tour = Rect::from_center_size(center + vec2(-112.0, 58.0), vec2(250.0, 48.0));
                    let no = Rect::from_center_size(center + vec2(138.0, 58.0), vec2(140.0, 48.0));
                    if theme::big_button(ui, tour.shrink2(vec2(0.0, 0.0)), "Faire le tour des nouveautés", false, theme::CtaKind::Go, true).clicked() {
                        self.intro = Some(Intro::Tutorial(0));
                    }
                    let response = ui.interact(no, ui.scope_id().with("rebirth-no"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    painter.rect(no, CornerRadius::same(18), if response.hovered() { theme::S3 } else { Color32::from_white_alpha(18) }, Stroke::new(1.0, Color32::from_white_alpha(40)), egui::StrokeKind::Inside);
                    painter.text(no.center(), Align2::CENTER_CENTER, "Non merci", font(16.0, Weight::Semi), Color32::WHITE);
                    if response.clicked() { self.finish_intro(); }
                }
            } else {
                let skip = Rect::from_min_size(pos2(rect.right() - 160.0, rect.bottom() - 46.0), vec2(140.0, 28.0));
                let response = ui.interact(skip, ui.scope_id().with("rebirth-skip"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                painter.text(skip.right_center(), Align2::RIGHT_CENTER, "Passer l'animation ›", font(13.0, Weight::Medium), if response.hovered() { Color32::WHITE } else { Color32::from_white_alpha(120) });
                if response.clicked() { self.rebirth_started = Some(now - REBIRTH_END_CARD); }
            }
        });
        ctx.request_repaint();
    }

    fn view_tour(&mut self, ctx: &egui::Context, rect: Rect, step: u8) {
        let (key, title, body) = TOUR[(step as usize).min(TOUR.len() - 1)];
        let Some(target) = self.anchors.get(key).copied() else { return };
        let hole = target.expand(4.0);
        egui::Area::new(egui::Id::unique("tour")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
            ui.allocate_rect(rect, Sense::click_and_drag());
            let painter = ui.painter().clone();
            let dim = Color32::from_black_alpha(175);
            painter.rect_filled(Rect::from_min_max(rect.min, pos2(rect.right(), hole.top())), 0.0, dim);
            painter.rect_filled(Rect::from_min_max(pos2(rect.left(), hole.bottom()), rect.max), 0.0, dim);
            painter.rect_filled(Rect::from_min_max(pos2(rect.left(), hole.top()), pos2(hole.left(), hole.bottom())), 0.0, dim);
            painter.rect_filled(Rect::from_min_max(pos2(hole.right(), hole.top()), pos2(rect.right(), hole.bottom())), 0.0, dim);
            let pulse = ((ctx.input(|i| i.time) * 2.4).sin() * 0.5 + 0.5) as f32;
            painter.rect_stroke(hole.expand(2.0 + pulse * 3.0), CornerRadius::same(14), Stroke::new(2.0, theme::GO.gamma_multiply(0.5 + 0.5 * pulse)), egui::StrokeKind::Outside);

            let size = vec2(320.0, 150.0);
            let below = hole.bottom() + 16.0 + size.y < rect.bottom();
            let x = (hole.center().x - size.x / 2.0).clamp(rect.left() + 16.0, rect.right() - size.x - 16.0);
            let y = if below { hole.bottom() + 16.0 } else { hole.top() - 16.0 - size.y };
            let card = Rect::from_min_size(pos2(x, y), size);
            theme::shadow(&painter, card, 16, Color32::from_black_alpha(140), 8, 30);
            painter.rect(card, CornerRadius::same(16), theme::S1, Stroke::new(1.0, Color32::from_white_alpha(20)), egui::StrokeKind::Inside);
            painter.text(card.left_top() + vec2(18.0, 16.0), Align2::LEFT_TOP, format!("{} / {}", step + 1, TOUR.len()), font(12.0, Weight::Semi), theme::MINT);
            painter.text(card.left_top() + vec2(18.0, 34.0), Align2::LEFT_TOP, title, font(19.0, Weight::Black), Color32::WHITE);
            let galley = painter.layout(body.to_string(), font(13.0, Weight::Regular), theme::SOFT, size.x - 36.0);
            painter.galley(card.left_top() + vec2(18.0, 62.0), galley, theme::SOFT);
            let last = step as usize + 1 >= TOUR.len();
            let next = Rect::from_min_size(pos2(card.right() - 18.0 - 104.0, card.bottom() - 46.0), vec2(104.0, 32.0));
            let response = ui.interact(next, ui.scope_id().with("tour-next"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            painter.rect_filled(next, CornerRadius::same(10), if response.hovered() { theme::GO_LIGHT } else { theme::GO });
            painter.text(next.center(), Align2::CENTER_CENTER, if last { "Terminer" } else { "Suivant" }, font(14.0, Weight::Semi), theme::GO_INK);
            let skip = Rect::from_min_size(pos2(card.left() + 18.0, card.bottom() - 46.0), vec2(70.0, 32.0));
            let skip_response = ui.interact(skip, ui.scope_id().with("tour-skip"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            painter.text(skip.left_center(), Align2::LEFT_CENTER, "Passer", font(13.0, Weight::Medium), if skip_response.hovered() { Color32::WHITE } else { theme::MUTED });
            if response.clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if last { self.finish_intro(); } else { self.intro = Some(Intro::Tutorial(step + 1)); }
            } else if skip_response.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.finish_intro();
            }
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }

    fn load_rebirth_frames(&mut self, ctx: &egui::Context) {
        const STORYBOARD: &[u8] = include_bytes!("../../design/anim-final-frames.png");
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
}
