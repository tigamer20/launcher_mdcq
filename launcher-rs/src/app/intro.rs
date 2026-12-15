//! First open after the update: locked launcher (3 s after loading), rebirth animation, then the guided tour.
use super::rebirth::{self, canvas::{Canvas, Paint, Sprite}, common::{col, H, T_DIM, T_END, T_HOLD, T_OUT, W}, scene::Scene, tex, Assets, Frame, Hit, HitId};
use super::theme::{self, font, Weight};
use super::{Intro, LauncherApp, Tab, REBIRTH_DELAY};
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Rect, Sense, Stroke};
use std::sync::mpsc::{self, Receiver};

const OLD_PNG: &[u8] = include_bytes!("../../design/old-launcher.png");
/// JS 718: the timeline advances by the frame time clamped to 0.1 s, so a stall (texture upload, window drag or
/// minimise, driver hitch) slows the animation down instead of skipping part of it.
const MAX_DT: f64 = 0.1;

const TOUR: [(&str, &str, &str); 4] = [
    ("cta", "Ton bouton principal", "Il s'adapte à ta situation : installer, mettre à jour ou jouer. Un seul clic suffit."),
    ("tab-news", "Nouvelles", "Les annonces et les événements du serveur. Un point orange veut dire qu'il y a du nouveau."),
    ("tab-photos", "Photos", "Les plus belles captures de la communauté défilent à l'accueil. Propose les tiennes!"),
    ("tab-me", "Moi", "Ton compte, la mémoire du jeu, les effets d'hiver et le programme bêta."),
];

impl LauncherApp {
    /// True while the launcher must ignore the player (waiting before the animation, the animation itself).
    pub(super) fn intro_locks_input(&mut self, _now: f64) -> bool {
        if self.intro == Some(Intro::Waiting) {
            // JS waitT: counted (clamped frame time) once the launcher is loaded and the animation is ready
            if self.rebirth.wait_t >= REBIRTH_DELAY {
                self.intro = Some(Intro::Rebirth);
                self.rebirth_started = None;
            }
            return true;
        }
        matches!(self.intro, Some(Intro::Rebirth | Intro::Tutorial(_)))
    }

    /// Dev settings: replay the animation (`full`: with the 3 s locked wait first, like the first open).
    pub(super) fn replay_rebirth(&mut self, full: bool, now: f64) {
        self.tab = Tab::Home;
        self.intro = Some(if full { Intro::Waiting } else { Intro::Rebirth });
        self.rebirth_started = None;
        self.rebirth.wait_t = 0.0;
        self.rebirth.last_now = None;
        if full { self.loaded_at = Some(now); }
    }

    pub(super) fn view_intro(&mut self, ctx: &egui::Context, now: f64) {
        let Some(intro) = self.intro else { return };
        let rect = ctx.content_rect();
        match intro {
            Intro::Waiting => {
                self.ensure_rebirth_assets(ctx);
                let dt = self.rebirth.tick(now);
                if self.loaded_at.is_some() && self.rebirth.assets.is_some() { self.rebirth.wait_t += dt; }
                if self.rebirth.assets.is_none() && self.rebirth.early_old.is_none() {
                    // The old launcher must cover the new one from the first frame (JS phase 'wait' draws render(0)).
                    let handle = ctx.load_texture("rebirth-old-early", tex::old_image(OLD_PNG), egui::TextureOptions::LINEAR);
                    self.rebirth.early_old = Some(handle);
                }
                // An invisible layer over everything: no click, drag or key reaches the launcher. It shows the
                // animation's first frame (the old launcher, about to freeze).
                egui::Area::new(egui::Id::unique("intro-lock")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
                    ui.allocate_rect(rect, Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Progress);
                    let mut cv = Canvas::new(ctx, rect);
                    if let Some(assets) = &self.rebirth.assets {
                        let frame = Frame { t: 0.0, lt: 0.0, interactive: false, hover: None, land: [29.0, 20.0], wordmark: [40.0, 6.0, 110.0, 28.0] };
                        rebirth::render(&mut cv, assets, &frame);
                    } else if let Some(handle) = &self.rebirth.early_old {
                        let [w, h] = handle.resolution();
                        let old = Sprite { id: handle.id(), uv: Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), w: w as f32, h: h as f32 };
                        cv.fill_rect(-80.0, -80.0, W + 160.0, H + 160.0, &Paint::Solid(col::NIGHT));
                        cv.draw_image(&old, 0.0, 0.0, W, H);
                    }
                    ui.painter().extend(cv.finish());
                });
                ctx.memory_mut(|m| m.stop_text_input());
                if self.rebirth.assets.is_some() { ctx.request_repaint(); } else { ctx.request_repaint_after(std::time::Duration::from_millis(50)); }
            }
            Intro::Rebirth => {
                self.ensure_rebirth_assets(ctx);
                self.view_rebirth(ctx, rect, now);
            }
            Intro::Tutorial(step) => {
                self.rebirth = RebirthState::default();
                self.tab = Tab::Home;
                self.view_tour(ctx, rect, step);
            }
        }
    }

    /// Build the animation's textures and scene on a background thread (about 0.2 s in release), upload when done.
    fn ensure_rebirth_assets(&mut self, ctx: &egui::Context) {
        if self.rebirth.assets.is_some() { return; }
        if let Some(receiver) = &self.rebirth.loading {
            match receiver.try_recv() {
                Ok((images, scene)) => {
                    let assets = Assets { tex: tex::upload(ctx, images), scene };
                    prewarm_text(ctx, &assets);
                    self.rebirth.assets = Some(assets);
                    self.rebirth.loading = None;
                    self.rebirth.early_old = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => self.rebirth.loading = None,
            }
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let repaint = ctx.clone();
        let max_side = ctx.input(|i| i.max_texture_side);
        let spawned = std::thread::Builder::new().name("rebirth-assets".into()).spawn(move || {
            let scene = Scene::build();
            let images = tex::build(OLD_PNG, &scene.shards, max_side);
            let _ = sender.send((images, scene));
            repaint.request_repaint();
        });
        if spawned.is_ok() { self.rebirth.loading = Some(receiver); }
    }

    /// Stage coordinates of the real title-bar mark centre and wordmark rect (where the logo lands).
    fn rebirth_targets(&self, cv: &Canvas) -> ([f32; 2], [f32; 4]) {
        let land = self.anchors.get("mark").map(|r| { let (x, y) = cv.to_stage(r.center()); [x, y] }).unwrap_or([29.0, 20.0]);
        let wordmark = self.anchors.get("wordmark").map(|r| {
            let (x, y) = cv.to_stage(r.min);
            [x, y, r.width() / cv.scale(), r.height() / cv.scale()]
        }).unwrap_or([40.0, 6.0, 110.0, 28.0]);
        (land, wordmark)
    }

    fn view_rebirth(&mut self, ctx: &egui::Context, rect: Rect, now: f64) {
        ctx.memory_mut(|m| m.stop_text_input());
        ctx.request_repaint();
        let dt = self.rebirth.tick(now) as f32;
        let Some(assets) = self.rebirth.assets.take() else {
            // Still building: keep the launcher locked until the first frame can be drawn.
            egui::Area::new(egui::Id::unique("intro-lock")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
                ui.allocate_rect(rect, Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::Progress);
            });
            return;
        };
        if self.rebirth_started.is_none() {
            // A new run (first time, or replayed from the dev settings): JS playT = 0 (LT keeps running in the JS;
            // here it restarts with the run, it only drives ambient motion).
            self.rebirth_started = Some(now);
            self.rebirth.play_t = 0.0;
            self.rebirth.lt = 0.0;
            self.rebirth.exit = None;
            self.rebirth.hover = None;
        } else {
            self.rebirth.play_t += dt;
            self.rebirth.lt += dt;
        }
        // JS frame(): 'anim' clamps the timeline on the card, 'exit' runs from T_OUT to T_END + .4.
        let play_t = self.rebirth.play_t;
        let (mut t, choosing) = match self.rebirth.exit {
            None => (play_t.min(T_HOLD), true),
            Some((at, _)) => ((T_OUT + (play_t - at).max(0.0)).min(T_END + 0.4), false),
        };
        let mut lt = self.rebirth.lt;
        if let Some(freeze) = freeze_time() { t = freeze; lt = freeze; }

        let perf = perf_enabled().then(std::time::Instant::now);
        let mut cv = Canvas::new(ctx, rect);
        let (land, wordmark) = self.rebirth_targets(&cv);
        let frame = Frame { t, lt, interactive: choosing, hover: self.rebirth.hover, land, wordmark };
        let hits = rebirth::render(&mut cv, &assets, &frame);
        // Hover is used on the next frame, like the JS (hit boxes are rebuilt every frame).
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        self.rebirth.hover = pointer.and_then(|p| { let (x, y) = cv.to_stage(p); hit_at(&hits, x, y) });
        let shapes = cv.finish();
        if let Some(begin) = perf {
            let atlas = ctx.fonts(|f| f.font_image_resolution());
            self.rebirth.perf.add(begin.elapsed().as_secs_f64() * 1000.0, shapes.len(), atlas);
        }

        let mut clicked = None;
        egui::Area::new(egui::Id::unique("rebirth-stage")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
            let response = ui.allocate_rect(rect, Sense::click_and_drag());
            ui.painter().extend(shapes);
            let response = if self.rebirth.hover.is_some() { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response };
            if response.clicked() { clicked = response.interact_pointer_pos(); }
        });
        let clicked = clicked.and_then(|p| {
            let cv = Canvas::new(ctx, rect);
            let (x, y) = cv.to_stage(p);
            hit_at(&hits, x, y)
        });
        match clicked {
            Some(HitId::Skip) if choosing => self.rebirth.play_t = T_DIM,
            Some(choice @ (HitId::Tour | HitId::No)) if choosing => self.rebirth.exit = Some((self.rebirth.play_t, choice)),
            _ => {}
        }
        self.rebirth.assets = Some(assets);
        // The animation never closes by itself: only the player's choice ends it, after the logo has landed.
        if let Some((at, choice)) = self.rebirth.exit {
            if T_OUT + (self.rebirth.play_t - at) >= T_END + 0.4 {
                self.rebirth = RebirthState::default();
                if choice == HitId::Tour { self.intro = Some(Intro::Tutorial(0)); } else { self.finish_intro(); }
            }
        }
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
}

/// State of the native rebirth animation (assets are dropped once the intro moves on).
#[derive(Default)]
pub(super) struct RebirthState {
    assets: Option<Assets>,
    loading: Option<Receiver<(tex::TexImages, Scene)>>,
    /// The old launcher screenshot, shown during the wait until `assets` are ready.
    early_old: Option<egui::TextureHandle>,
    /// `now` of the previous frame (per-frame time step, clamped to MAX_DT).
    last_now: Option<f64>,
    /// JS waitT: locked wait before the animation starts.
    wait_t: f64,
    /// JS playT: timeline clock ("Passer l'animation" sets it to T_DIM).
    play_t: f32,
    /// JS LT: live clock (stars, snow, breathing), not moved by the skip.
    lt: f32,
    /// play_t when the player chose, and what (JS exitAt, phase 'exit').
    exit: Option<(f32, HitId)>,
    hover: Option<HitId>,
    perf: Perf,
}

impl RebirthState {
    /// Frame time since the previous call, clamped to MAX_DT (0 on the first frame, like the JS `last = 0`).
    fn tick(&mut self, now: f64) -> f64 {
        let dt = self.last_now.map_or(0.0, |last| (now - last).clamp(0.0, MAX_DT));
        self.last_now = Some(now);
        dt
    }
}

/// Rasterise the glyphs of the card texts at their final sizes while the screen is still static (wait phase), so
/// their first appearance does not grow the font atlas mid-animation.
fn prewarm_text(ctx: &egui::Context, assets: &Assets) {
    let cv = Canvas::new(ctx, ctx.content_rect());
    rebirth::prewarm_text(&cv, assets);
}

/// Frame build timing for ATM_REBIRTH_PERF=1 (render + finish, printed to stderr every 120 frames).
#[derive(Default)]
struct Perf { frames: u32, total: f64, max: f64, shapes: usize }

impl Perf {
    fn add(&mut self, ms: f64, shapes: usize, atlas: [usize; 2]) {
        self.frames += 1;
        self.total += ms;
        self.max = self.max.max(ms);
        self.shapes = self.shapes.max(shapes);
        if self.frames >= 120 {
            eprintln!(
                "rebirth perf: {} frames, avg {:.2} ms, max {:.2} ms, up to {} shapes, font atlas {}x{}",
                self.frames, self.total / self.frames as f64, self.max, self.shapes, atlas[0], atlas[1]
            );
            *self = Perf::default();
        }
    }
}

/// JS `hitAt`: the last pushed hit wins.
fn hit_at(hits: &[Hit], x: f32, y: f32) -> Option<HitId> {
    hits.iter().rev().find(|h| x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h).map(|h| h.id)
}

/// Dev only: ATM_REBIRTH_FREEZE=<seconds> renders that fixed timeline time (deterministic screenshots).
fn freeze_time() -> Option<f32> {
    static FREEZE: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *FREEZE.get_or_init(|| std::env::var("ATM_REBIRTH_FREEZE").ok().and_then(|v| v.trim().parse::<f32>().ok()).filter(|t| t.is_finite()))
}

fn perf_enabled() -> bool {
    static PERF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PERF.get_or_init(|| std::env::var("ATM_REBIRTH_PERF").is_ok_and(|v| v == "1"))
}
